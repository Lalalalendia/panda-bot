//! One message-level coordination boundary, before any durable effect.
use super::{
    decide, filters, flood, newcomer, repeat, scam, spam, ActorStatus, AuthoritySnapshot, Decision,
    Disposition, Evidence, Finding, MessageKind, Mode, Observation, ObservationKey, Policy, Reason,
    Sender, Signal, MAX_SIGNALS,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    Authority,
    Flood,
    Repetition,
    Scam,
    LinksAndWords,
    NewcomerLinks,
    Spam,
}

/// The trusted adapter binds each detector result to the observation on
/// which it was actually computed; never relabel a cached result.
#[derive(Clone, Copy)]
pub struct Bound<T> {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub value: T,
}

impl<T> Bound<T> {
    fn matches(&self, observation: Observation, policy: Policy) -> bool {
        self.observation == observation.key && self.policy_revision == policy.revision
    }
}

#[derive(Clone, Copy)]
pub struct SpamInput<'a> {
    pub rules: &'a spam::Rules,
    pub facts: spam::Facts<'a>,
}

#[derive(Default)]
pub struct Inputs<'a> {
    pub flood: Option<Bound<flood::Outcome>>,
    pub repetition: Option<Bound<repeat::Outcome>>,
    pub scam: Option<Bound<&'a scam::Assessment>>,
    pub links: Option<Bound<&'a filters::Assessment>>,
    /// Authoritative current configuration; absence of the newcomer state
    /// when this is true must not be interpreted as a disabled window.
    pub newcomer_links_required: bool,
    pub newcomer_links: Option<Bound<newcomer::LinkOutcome>>,
    pub spam: Option<SpamInput<'a>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coordinated {
    pub decision: Decision,
    pub incomplete: Vec<Check>,
}

struct Feed {
    observation: Observation,
    policy: Policy,
    signals: Vec<Signal>,
    incomplete: Vec<Check>,
}

impl Feed {
    fn missing(&mut self, check: Check) {
        self.incomplete.push(check);
    }

    fn accept(
        &mut self,
        check: Check,
        signals: &[Signal],
        allowed: impl Fn(Reason) -> bool,
        complete: bool,
    ) {
        if !complete {
            self.missing(check);
        }
        if signals.len() > MAX_SIGNALS - self.signals.len()
            || signals.iter().any(|signal| {
                signal.observation != self.observation.key
                    || signal.policy_revision != self.policy.revision
                    || signal.finding.evidence == Evidence::ExplicitRule(0)
                    || !allowed(signal.finding.reason)
            })
        {
            if complete {
                self.missing(check);
            }
            return;
        }
        self.signals.extend_from_slice(signals);
    }

    fn finding(&mut self, finding: Option<Finding>) {
        if let Some(finding) = finding {
            // At most two stateful findings, inserted before slice feeds.
            self.signals.push(Signal {
                observation: self.observation.key,
                policy_revision: self.policy.revision,
                finding,
            });
        }
    }

    fn stateful(&mut self, inputs: &Inputs<'_>) {
        if self.policy.modes.flood != Mode::Off {
            match inputs
                .flood
                .filter(|r| r.matches(self.observation, self.policy))
            {
                Some(r) => match r.value {
                    flood::Outcome::Counted(counts)
                        if flood_category_matches(self.observation.kind, counts.category) =>
                    {
                        self.finding(r.value.finding())
                    }
                    flood::Outcome::Ignored => {}
                    _ => self.missing(Check::Flood),
                },
                None => self.missing(Check::Flood),
            }
        }
        if self.policy.modes.repetition != Mode::Off {
            match inputs
                .repetition
                .filter(|r| r.matches(self.observation, self.policy))
            {
                Some(r) => match r.value {
                    repeat::Outcome::Counted(_) | repeat::Outcome::Ignored => {
                        self.finding(r.value.finding())
                    }
                    _ => self.missing(Check::Repetition),
                },
                None => self.missing(Check::Repetition),
            }
        }
    }

    fn content(&mut self, inputs: &Inputs<'_>) {
        if self.policy.modes.scam != Mode::Off {
            match inputs
                .scam
                .filter(|r| r.matches(self.observation, self.policy))
            {
                Some(r) => self.accept(
                    Check::Scam,
                    &r.value.signals,
                    |reason| reason == Reason::ScamIndicator,
                    r.value.complete() && r.value.status != scam::Status::Disabled,
                ),
                None => self.missing(Check::Scam),
            }
        }
        if self.policy.modes.link_word != Mode::Off {
            match inputs
                .links
                .filter(|r| r.matches(self.observation, self.policy))
            {
                Some(r) => self.accept(
                    Check::LinksAndWords,
                    &r.value.signals,
                    |reason| matches!(reason, Reason::ProhibitedLink | Reason::ProhibitedWord),
                    r.value.complete() && r.value.status != filters::Status::Disabled,
                ),
                None => self.missing(Check::LinksAndWords),
            }
            if inputs.newcomer_links_required {
                match inputs
                    .newcomer_links
                    .filter(|r| r.matches(self.observation, self.policy))
                {
                    Some(r) => match r.value {
                        newcomer::LinkOutcome::Signal(signal) => self.accept(
                            Check::NewcomerLinks,
                            &[signal],
                            |reason| reason == Reason::ProhibitedLink,
                            true,
                        ),
                        newcomer::LinkOutcome::Off
                        | newcomer::LinkOutcome::Exempt
                        | newcomer::LinkOutcome::NoSignal => {}
                        newcomer::LinkOutcome::Unavailable => self.missing(Check::NewcomerLinks),
                    },
                    None => self.missing(Check::NewcomerLinks),
                }
            }
        }
    }
}

fn flood_category_matches(kind: MessageKind, category: flood::Category) -> bool {
    match kind {
        MessageKind::EditedText | MessageKind::EditedCaption => category == flood::Category::Edit,
        MessageKind::Text => matches!(
            category,
            flood::Category::Publication | flood::Category::Command
        ),
        MessageKind::Forwarded => matches!(
            category,
            flood::Category::Publication | flood::Category::Edit
        ),
        MessageKind::Caption | MessageKind::Album => category == flood::Category::Publication,
        MessageKind::Unsupported | MessageKind::Service => false,
    }
}

/// Compose the message-level detectors exactly once. Raid is a community
/// incident machine and must not be turned into individual message evidence.
/// This result is an advisory proposal, not authority to dispatch. The
/// durable adapter owns replay lookup, versions and actual handoff.
pub fn coordinate(
    observation: Observation,
    policy: Policy,
    authority: AuthoritySnapshot,
    inputs: Inputs<'_>,
) -> Coordinated {
    let base = decide(observation, policy, authority, &[]);
    if base.disposition == Disposition::Ignored {
        return Coordinated {
            decision: base,
            incomplete: Vec::new(),
        };
    }
    let mut feed = Feed {
        observation,
        policy,
        signals: Vec::new(),
        incomplete: Vec::new(),
    };
    if authority.actor_status == ActorStatus::Uncertain
        || !matches!(observation.sender, Sender::User(id) if id > 0)
    {
        feed.missing(Check::Authority);
    }
    feed.stateful(&inputs);
    feed.content(&inputs);
    let mut decision = decide(observation, policy, authority, &feed.signals);
    if policy.modes.spam != Mode::Off {
        if let Some(input) = inputs.spam {
            let assessment = spam::assess(
                input.rules,
                observation,
                policy,
                authority,
                input.facts,
                spam::Feed {
                    signals: &feed.signals,
                    complete: feed.incomplete.is_empty(),
                },
            );
            if matches!(
                assessment.status,
                spam::Status::Unavailable | spam::Status::Disabled
            ) {
                feed.missing(Check::Spam);
            }
            decision = assessment.decision;
        } else {
            feed.missing(Check::Spam);
        }
    }
    // A missing active detector cannot certify a clean result or an automatic
    // action. Preserve valid positive evidence for observation/manual review.
    // Even observe-only missing coverage is conservative in this boundary;
    // an observe-only positive finding itself cannot escalate another check.
    if !feed.incomplete.is_empty() {
        decision.disposition = match decision.disposition {
            Disposition::NoSignal => Disposition::Deferred,
            Disposition::DeleteCandidate => Disposition::Review,
            other => other,
        };
    }
    Coordinated {
        decision,
        incomplete: feed.incomplete,
    }
}

#[cfg(test)]
mod tests;
