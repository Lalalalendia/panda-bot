//! Local anti-scam evidence. No network, identity verdict or sanctions.
pub(super) mod address;
mod rules;

pub use rules::*;

use std::collections::BTreeSet;

use super::policy::{Community, ListResult, Subject};
use super::{
    ActorStatus, AuthoritySnapshot, Coverage, Evidence, Finding, MessageKind, Mode, Observation,
    ObservationKey, Policy, Reason, Sender, Signal,
};
use address::{resembles, Address, MAX_URL_BYTES};
use rules::Pattern;

pub const MAX_LINKS: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Origin {
    Original,
    QuotedOrForwarded,
    Unknown,
}

/// Borrowed, verified entity values, not substring guesses from raw text.
/// Only supply displayed_url when the visible label is itself an address.
#[derive(Clone, Copy)]
pub struct Link<'a> {
    pub target: &'a str,
    pub displayed_url: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub struct Incident {
    pub id: u64,
    pub community: Community,
    pub policy_revision: u64,
    pub subject: Subject,
    pub confirmed: bool,
    pub revoked: bool,
    pub expires_at: u64,
}

#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub links: &'a [Link<'a>],
    pub origin: Origin,
    pub list: ListResult,
    pub approved_publication: bool,
    pub complete: bool,
    /// Current handle from a trusted Telegram actor observation, never a
    /// mention, display name, quoted text or an unverified from field.
    pub current_handle: Option<&'a str>,
    pub incident: Option<Incident>,
    pub now: u64,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Indicator {
    DeniedAddress(u64),
    ConflictingRule,
    DisplayMismatch,
    SimilarOfficialHost(u64),
    OfficialAccountMismatch(u64),
    ConfirmedLocalIncident(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Disabled,
    Exempt,
    Unavailable,
    NoSignal,
    Review,
    Partial,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assessment {
    pub status: Status,
    pub indicators: Vec<Indicator>,
    pub signals: Vec<Signal>,
}

impl Assessment {
    fn empty(status: Status) -> Self {
        Self {
            status,
            indicators: Vec::new(),
            signals: Vec::new(),
        }
    }

    pub fn complete(&self) -> bool {
        !matches!(self.status, Status::Unavailable | Status::Partial)
    }
}

fn subject(sender: Sender) -> Option<Subject> {
    match sender {
        Sender::User(id) if id > 0 => Some(Subject::User(id)),
        Sender::Chat(id) if id < 0 => Some(Subject::SenderChat(id)),
        _ => None,
    }
}

/// Check an authoritative snapshot. Feed its signals and completeness into
/// the spam aggregator/common reducer, which owns the single logical decision.
pub fn assess(
    rules: &Rules,
    observation: Observation,
    policy: Policy,
    authority: AuthoritySnapshot,
    facts: Facts<'_>,
) -> Assessment {
    let community = Community {
        scope: observation.key.message.scope,
        chat_id: observation.key.message.chat_id,
    };
    if !community.valid()
        || observation.key.message.message_id <= 0
        || observation.key.revision == 0
        || !authority.community_verified
        || policy.scope != community.scope
        || policy.chat_id != community.chat_id
        || policy.revision == 0
        || authority.observation != observation.key
        || authority.policy_revision != policy.revision
        || facts.observation != observation.key
        || facts.policy_revision != policy.revision
        || rules.community != community
        || rules.revision != policy.revision
    {
        return Assessment::empty(Status::Unavailable);
    }
    if !policy.enabled || policy.modes.scam == Mode::Off {
        return Assessment::empty(Status::Disabled);
    }
    if authority.actor_status == ActorStatus::Exempt
        || facts.approved_publication
        || facts.list == ListResult::Exempt
        || observation.kind == MessageKind::Service
        || matches!(observation.sender, Sender::Bot(_))
    {
        return Assessment::empty(Status::Exempt);
    }
    let Some(actor) = subject(observation.sender) else {
        return Assessment::empty(Status::Unavailable);
    };
    if authority.actor_status == ActorStatus::Uncertain
        || observation.coverage != Coverage::Complete
        || matches!(
            observation.kind,
            MessageKind::Unsupported | MessageKind::Album
        )
        || !facts.complete
        || facts.origin == Origin::Unknown
        || facts.links.len() > MAX_LINKS
        || matches!(facts.list, ListResult::Conflict | ListResult::Unavailable)
    {
        return Assessment::empty(Status::Unavailable);
    }
    let original = facts.origin == Origin::Original && observation.kind != MessageKind::Forwarded;
    let mut indicators = BTreeSet::new();
    let mut partial = false;
    for link in facts.links {
        let Some(address) = Address::parse(link.target) else {
            partial = true;
            continue;
        };
        let mut allowed = false;
        let mut denied = Vec::new();
        for rule in &rules.links {
            if rule.matches(&address) {
                match rule.effect {
                    Effect::Allow | Effect::Official => allowed = true,
                    Effect::Deny => denied.push(rule.id),
                }
            }
        }
        if allowed && !denied.is_empty() {
            indicators.insert(Indicator::ConflictingRule);
            partial = true;
        } else {
            indicators.extend(denied.into_iter().map(Indicator::DeniedAddress));
        }
        if !original {
            continue;
        }
        if let Some(label) = link.displayed_url {
            if label.len() > MAX_URL_BYTES {
                partial = true;
            } else {
                match address.differs_from_label(label) {
                    Some(true) => {
                        indicators.insert(Indicator::DisplayMismatch);
                    }
                    Some(false) => {}
                    None => partial = true,
                }
            }
        }
        if !allowed {
            for rule in &rules.links {
                if rule.effect == Effect::Official {
                    if let Pattern::Host(name) = &rule.pattern {
                        if resembles(&address.host, name) {
                            indicators.insert(Indicator::SimilarOfficialHost(rule.id));
                        }
                    }
                }
            }
        }
    }
    if original {
        if let Some(handle) = facts.current_handle {
            if handle.len() > 33 {
                partial = true;
            } else if let Some(key) = account_key(handle) {
                for account in &rules.accounts {
                    if account.handle == key && account.subject != actor {
                        indicators.insert(Indicator::OfficialAccountMismatch(account.id));
                    }
                }
            } else {
                partial = true;
            }
        }
        if let Some(incident) = facts.incident {
            if incident.community != community
                || incident.policy_revision != policy.revision
                || incident.subject != actor
                || incident.id == 0
            {
                partial = true;
            } else if incident.confirmed && !incident.revoked && facts.now < incident.expires_at {
                indicators.insert(Indicator::ConfirmedLocalIncident(incident.id));
            }
        }
    }
    let mut evidence = BTreeSet::new();
    for indicator in &indicators {
        match indicator {
            Indicator::DeniedAddress(id) if original && !partial => {
                evidence.insert(Evidence::ExplicitRule(*id));
            }
            _ => {
                evidence.insert(Evidence::Heuristic);
            }
        }
    }
    // Keep at most one typed heuristic and the explicit rule IDs. The common
    // reducer still treats ScamIndicator (even explicit) as review-only.
    if evidence.len() > super::MAX_SIGNALS {
        partial = true;
        evidence.clear();
        evidence.insert(Evidence::Heuristic);
    }
    let signals = evidence
        .into_iter()
        .map(|evidence| Signal {
            observation: observation.key,
            policy_revision: policy.revision,
            finding: Finding {
                reason: Reason::ScamIndicator,
                evidence,
            },
        })
        .collect();
    Assessment {
        status: if partial {
            Status::Partial
        } else if indicators.is_empty() {
            Status::NoSignal
        } else {
            Status::Review
        },
        indicators: indicators.into_iter().collect(),
        signals,
    }
}

#[cfg(test)]
mod tests;
