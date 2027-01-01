//! Local literal and link rules. No network or execution of sanctions.
mod entities;
mod rules;

pub use entities::*;
pub use rules::*;

use std::collections::BTreeSet;

use super::policy::{Community, ListResult};
use super::scam::address::Address;
use super::{
    ActorStatus, AuthoritySnapshot, Coverage, Evidence, Finding, MessageKind, Mode, Observation,
    ObservationKey, Policy, Reason, Sender, Signal,
};
use rules::{matches_at, supported, Compiled};

#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub text: &'a str,
    pub entities: &'a [Entity<'a>],
    pub list: ListResult,
    pub complete: bool,
    /// Trusted provenance: quoted or forwarded text is review-only.
    pub original: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Disabled,
    Exempt,
    Unavailable,
    NoSignal,
    Matched,
    Partial,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assessment {
    pub status: Status,
    pub signals: Vec<Signal>,
}

impl Assessment {
    fn empty(status: Status) -> Self {
        Self {
            status,
            signals: Vec::new(),
        }
    }

    pub fn complete(&self) -> bool {
        !matches!(self.status, Status::Unavailable | Status::Partial)
    }
}

/// Reuse entity and address validation for contextual newcomer link rules.
/// An unsupported target means incomplete coverage, not absence of links.
pub(super) fn validated_link_count(text: &str, entities: &[Entity<'_>]) -> Result<usize, ()> {
    let targets = entities::targets(text, entities)?;
    if targets
        .iter()
        .any(|target| Address::parse(target).filter(supported).is_none())
    {
        return Err(());
    }
    Ok(targets.len())
}

/// Bounded, overlapping occurrences, so an exception cannot hide a second hit.
fn ranges(text: &str, pattern: &str, mode: WordMode) -> Result<Vec<(usize, usize)>, ()> {
    let mut result = Vec::new();
    for (start, _) in text.char_indices() {
        if matches_at(text, start, pattern, mode) {
            result.push((start, start + pattern.len()));
            if result.len() > MAX_MATCHES {
                return Err(());
            }
        }
    }
    Ok(result)
}

fn word_findings(
    rules: &Rules,
    text: &str,
    findings: &mut BTreeSet<Finding>,
    explicit: bool,
) -> Result<(), ()> {
    let folded = text.to_lowercase();
    if folded.len() > 2 * MAX_TEXT_BYTES {
        return Err(());
    }
    // Compute each literal's occurrences once. Exceptions use the same
    // coordinate system as their referenced deny, checked at compilation.
    let mut hits = Vec::with_capacity(rules.entries.len());
    for rule in &rules.entries {
        if let Compiled::Word {
            text: pattern,
            mode,
        } = &rule.pattern
        {
            let input = if *mode == WordMode::FoldedWord {
                &folded
            } else {
                text
            };
            hits.push((rule, ranges(input, pattern, *mode)?));
        }
    }
    for (rule, positions) in &hits {
        if rule.effect != Effect::Deny {
            continue;
        }
        let Compiled::Word { mode, .. } = &rule.pattern else {
            continue;
        };
        if positions.iter().any(|&(start, end)| {
            !hits.iter().any(|(exception, spans)| {
                exception.effect == Effect::Except(rule.id)
                    && spans.iter().any(|&(a, b)| a <= start && end <= b)
            })
        }) {
            findings.insert(Finding {
                reason: Reason::ProhibitedWord,
                evidence: if explicit && *mode != WordMode::FoldedWord {
                    Evidence::ExplicitRule(rule.id)
                } else {
                    Evidence::Heuristic
                },
            });
        }
    }
    Ok(())
}

pub fn assess(
    rules: &Rules,
    observation: Observation,
    policy: Policy,
    authority: AuthoritySnapshot,
    facts: Facts<'_>,
) -> Assessment {
    let message = observation.key.message;
    let community = Community {
        scope: message.scope,
        chat_id: message.chat_id,
    };
    if !community.valid()
        || community != rules.community
        || policy.scope != message.scope
        || policy.chat_id != message.chat_id
        || message.message_id <= 0
        || observation.key.revision == 0
        || policy.revision != rules.revision
        || facts.policy_revision != policy.revision
        || authority.policy_revision != policy.revision
        || facts.observation != observation.key
        || authority.observation != observation.key
        || !authority.community_verified
    {
        return Assessment::empty(Status::Unavailable);
    }
    if !policy.enabled || policy.modes.link_word == Mode::Off {
        return Assessment::empty(Status::Disabled);
    }
    if authority.actor_status == ActorStatus::Exempt
        || facts.list == ListResult::Exempt
        || observation.kind == MessageKind::Service
        || matches!(observation.sender, Sender::Bot(_))
    {
        return Assessment::empty(Status::Exempt);
    }
    if authority.actor_status != ActorStatus::VerifiedRegularUser
        || !matches!(observation.sender, Sender::User(id) if id > 0)
        || observation.coverage != Coverage::Complete
        || matches!(
            observation.kind,
            MessageKind::Unsupported | MessageKind::Album
        )
        || !facts.complete
        || matches!(facts.list, ListResult::Conflict | ListResult::Unavailable)
    {
        return Assessment::empty(Status::Unavailable);
    }
    let Ok(targets) = entities::targets(facts.text, facts.entities) else {
        return Assessment::empty(Status::Unavailable);
    };
    let original = facts.original && observation.kind != MessageKind::Forwarded;
    let mut findings = BTreeSet::new();
    let mut partial = false;
    for target in targets {
        let Some(address) = Address::parse(target).filter(supported) else {
            partial = true;
            continue;
        };
        for rule in &rules.entries {
            if rule.effect != Effect::Deny || !rule.pattern.matches_link(&address) {
                continue;
            }
            let exempt = rules.entries.iter().any(|exception| {
                exception.effect == Effect::Except(rule.id)
                    && exception.pattern.matches_link(&address)
            });
            if !exempt {
                findings.insert(Finding {
                    reason: Reason::ProhibitedLink,
                    evidence: if original {
                        Evidence::ExplicitRule(rule.id)
                    } else {
                        Evidence::Heuristic
                    },
                });
            }
        }
    }
    if word_findings(rules, facts.text, &mut findings, original).is_err() {
        partial = true;
    }
    if partial {
        findings = findings
            .into_iter()
            .map(|finding| Finding {
                reason: finding.reason,
                evidence: Evidence::Heuristic,
            })
            .collect();
    }
    Assessment {
        status: if partial {
            Status::Partial
        } else if findings.is_empty() {
            Status::NoSignal
        } else {
            Status::Matched
        },
        signals: findings
            .into_iter()
            .map(|finding| Signal {
                observation: observation.key,
                policy_revision: policy.revision,
                finding,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests;
