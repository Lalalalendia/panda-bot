//! Explainable offline spam aggregation. Never authorizes an external action.
mod obfuscation;
mod rules;

pub use rules::*;

use super::policy::{Community, ListResult};
use super::{
    decide, ActorStatus, AuthoritySnapshot, Coverage, Decision, Disposition, Evidence, Finding,
    MessageKind, Mode, Observation, ObservationKey, Policy, Reason, Sender, Signal, MAX_SIGNALS,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Original,
    QuotedOrForwarded,
    Unknown,
}

/// Borrowed content from the trusted parser; deliberately not Debug or stored.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub text: &'a str,
    /// Number of validated link entities; hidden targets are counted too.
    pub link_entities: usize,
    pub origin: Origin,
    /// Result specifically for the Spam check, not a global permission.
    pub list: ListResult,
    pub approved_publication: bool,
    pub complete: bool,
}

#[derive(Clone, Copy)]
pub struct Feed<'a> {
    pub signals: &'a [Signal],
    /// False if a relevant enabled detector failed or has missing coverage.
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Indicator {
    SolicitationPhrase,
    LinkDensity,
    HiddenWordSplitter,
    RateExceeded,
    RepeatedContent,
    ScamIndicator,
    ProhibitedLink,
    ProhibitedWord,
    RaidPattern,
}

impl Indicator {
    fn family(self) -> u8 {
        match self {
            Self::SolicitationPhrase | Self::ScamIndicator | Self::ProhibitedWord => 1,
            Self::LinkDensity | Self::HiddenWordSplitter | Self::ProhibitedLink => 2,
            Self::RateExceeded | Self::RepeatedContent | Self::RaidPattern => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Disabled,
    Exempt,
    Unavailable,
    NoCombination,
    Suspicious,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assessment {
    pub status: Status,
    pub indicators: Vec<Indicator>,
    pub phrase_ids: Vec<u64>,
    pub decision: Decision,
}

impl Assessment {
    fn new(status: Status, decision: Decision) -> Self {
        Self {
            status,
            indicators: Vec::new(),
            phrase_ids: Vec::new(),
            decision,
        }
    }
}

fn unavailable(mode: Mode, mut decision: Decision) -> Assessment {
    match decision.disposition {
        Disposition::NoSignal => decision.disposition = Disposition::Deferred,
        Disposition::DeleteCandidate if mode != Mode::Observe => {
            decision.disposition = Disposition::Review;
        }
        _ => {}
    }
    Assessment::new(Status::Unavailable, decision)
}

fn external_indicator(signal: Signal, policy: Policy) -> Option<Indicator> {
    let reason = signal.finding.reason;
    // An observe-only detector must not silently escalate another detector.
    if !matches!(reason.mode(policy.modes), Mode::Review | Mode::Automatic) {
        return None;
    }
    match reason {
        Reason::SpamPattern => None,
        Reason::RateExceeded => Some(Indicator::RateExceeded),
        Reason::RepeatedContent => Some(Indicator::RepeatedContent),
        Reason::ScamIndicator => Some(Indicator::ScamIndicator),
        Reason::ProhibitedLink => Some(Indicator::ProhibitedLink),
        Reason::ProhibitedWord => Some(Indicator::ProhibitedWord),
        Reason::RaidPattern => Some(Indicator::RaidPattern),
    }
}

/// All snapshots must originate from authoritative adapters. This composes
/// the enabled filters into exactly one logical decision; the TOR ledger
/// owns deduplication and revalidation across delivery attempts.
pub fn assess(
    rules: &Rules,
    observation: Observation,
    policy: Policy,
    authority: AuthoritySnapshot,
    facts: Facts<'_>,
    feed: Feed<'_>,
) -> Assessment {
    let mode = policy.modes.spam;
    let base = decide(observation, policy, authority, feed.signals);
    if base.disposition == Disposition::Deferred {
        return Assessment::new(Status::Unavailable, base);
    }
    if !policy.enabled || mode == Mode::Off {
        return Assessment::new(Status::Disabled, base);
    }
    if base.disposition == Disposition::Ignored {
        return Assessment::new(Status::Exempt, base);
    }
    let community = Community {
        scope: policy.scope,
        chat_id: policy.chat_id,
    };
    if rules.settings.community != community
        || rules.settings.policy_revision != policy.revision
        || facts.observation != observation.key
        || facts.policy_revision != policy.revision
        || feed
            .signals
            .iter()
            .any(|signal| signal.finding.reason == Reason::SpamPattern)
    {
        return unavailable(mode, base);
    }
    if facts.approved_publication || facts.list == ListResult::Exempt {
        return Assessment::new(Status::Exempt, base);
    }
    if authority.actor_status != ActorStatus::VerifiedRegularUser
        || !matches!(observation.sender, Sender::User(id) if id > 0)
        || observation.coverage != Coverage::Complete
        || matches!(
            observation.kind,
            MessageKind::Unsupported | MessageKind::Album
        )
        || !facts.complete
        || !feed.complete
        || facts.origin == Origin::Unknown
        || facts.link_entities > MAX_LINKS
        || facts.text.len() > MAX_TEXT_BYTES
        || matches!(facts.list, ListResult::Conflict | ListResult::Unavailable)
    {
        return unavailable(mode, base);
    }
    let mut indicators = Vec::new();
    let mut phrase_ids = Vec::new();
    if facts.origin == Origin::Original && observation.kind != MessageKind::Forwarded {
        let Some(normalized) = rules::normalize(facts.text) else {
            return unavailable(mode, base);
        };
        phrase_ids = rules.matched_ids(&normalized);
        if !phrase_ids.is_empty() {
            indicators.push(Indicator::SolicitationPhrase);
        }
        if rules
            .settings
            .link_threshold
            .is_some_and(|threshold| facts.link_entities >= threshold)
        {
            indicators.push(Indicator::LinkDensity);
        }
        if rules.settings.word_splitter && obfuscation::hides_characters_in_words(facts.text) {
            indicators.push(Indicator::HiddenWordSplitter);
        }
    }
    indicators.extend(
        feed.signals
            .iter()
            .filter_map(|signal| external_indicator(*signal, policy)),
    );
    indicators.sort_unstable();
    indicators.dedup();

    let families = indicators
        .iter()
        .fold(0u8, |mask, item| mask | item.family());
    if families.count_ones() < u32::from(rules.settings.min_families) {
        return Assessment {
            status: Status::NoCombination,
            indicators,
            phrase_ids,
            decision: base,
        };
    }
    if feed.signals.len() >= MAX_SIGNALS {
        return unavailable(mode, base);
    }
    let mut signals = feed.signals.to_vec();
    signals.push(Signal {
        observation: observation.key,
        policy_revision: policy.revision,
        finding: Finding {
            reason: Reason::SpamPattern,
            evidence: Evidence::Heuristic,
        },
    });
    Assessment {
        status: Status::Suspicious,
        indicators,
        phrase_ids,
        decision: decide(observation, policy, authority, &signals),
    }
}

#[cfg(test)]
mod tests;
