//! Offline moderation decisions. This module never executes external actions.
use panda_core::{Profile, Scope};

pub mod appeals;
pub mod captcha;
pub mod complaints;
pub mod coordinator;
pub mod filters;
pub mod flood;
pub mod ingress;
pub mod memory;
pub mod newcomer;
pub mod policy;
pub mod raid;
pub mod repeat;
pub mod scam;
pub mod spam;

pub const MAX_SIGNALS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MessageKey {
    pub scope: Scope,
    pub chat_id: i64,
    pub message_id: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationKey {
    pub message: MessageKey,
    pub update_id: u64,
    /// Monotonic revision supplied by the authoritative inbox adapter.
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecisionKey {
    pub message: MessageKey,
    pub revision: u64,
    pub policy_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sender {
    User(u64),
    Bot(u64),
    Chat(i64),
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessageKind {
    Text,
    Caption,
    EditedText,
    EditedCaption,
    Forwarded,
    Album,
    Service,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    Complete,
    Partial,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    pub key: ObservationKey,
    pub sender: Sender,
    pub kind: MessageKind,
    pub coverage: Coverage,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    Observe,
    Review,
    Automatic,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modes {
    pub spam: Mode,
    pub flood: Mode,
    pub scam: Mode,
    pub repetition: Mode,
    pub link_word: Mode,
    pub raid: Mode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Policy {
    pub scope: Scope,
    pub chat_id: i64,
    pub revision: u64,
    pub enabled: bool,
    pub modes: Modes,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Reason {
    SpamPattern,
    RateExceeded,
    ScamIndicator,
    RepeatedContent,
    ProhibitedLink,
    ProhibitedWord,
    RaidPattern,
}

impl Reason {
    fn mode(self, modes: Modes) -> Mode {
        match self {
            Self::SpamPattern => modes.spam,
            Self::RateExceeded => modes.flood,
            Self::ScamIndicator => modes.scam,
            Self::RepeatedContent => modes.repetition,
            Self::ProhibitedLink | Self::ProhibitedWord => modes.link_word,
            Self::RaidPattern => modes.raid,
        }
    }

    fn supports_delete(self) -> bool {
        matches!(self, Self::ProhibitedLink | Self::ProhibitedWord)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Evidence {
    Heuristic,
    /// A concrete configured rule, not a probability or reputation score.
    ExplicitRule(u64),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Finding {
    pub reason: Reason,
    pub evidence: Evidence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Signal {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub finding: Finding,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActorStatus {
    VerifiedRegularUser,
    Exempt,
    Uncertain,
}

/// Must originate from a trusted adapter, not an incoming Telegram message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuthoritySnapshot {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub community_verified: bool,
    pub actor_status: ActorStatus,
    pub can_delete: bool,
    pub within_delete_window: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Ignored,
    Deferred,
    NoSignal,
    Observe,
    Review,
    /// Proposal only. Must be revalidated and durably recorded before dispatch.
    DeleteCandidate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decision {
    pub key: DecisionKey,
    pub disposition: Disposition,
    pub findings: Vec<Finding>,
}

/// A deterministic, bounded reducer of detector findings. Persistence and
/// execution belong to the authoritative adapter. A replay yields the same
/// logical decision key, not another permission to execute a sanction.
pub fn decide(
    observation: Observation,
    policy: Policy,
    authority: AuthoritySnapshot,
    signals: &[Signal],
) -> Decision {
    let message = observation.key.message;
    let key = DecisionKey {
        message,
        revision: observation.key.revision,
        policy_revision: policy.revision,
    };
    let mut decision = Decision {
        key,
        disposition: Disposition::Deferred,
        findings: Vec::new(),
    };
    if message.scope.profile != Profile::Promo
        || message.chat_id >= 0
        || message.message_id <= 0
        || observation.key.revision == 0
        || policy.revision == 0
        || policy.scope != message.scope
        || policy.chat_id != message.chat_id
        || authority.observation != observation.key
        || authority.policy_revision != policy.revision
        || !authority.community_verified
    {
        return decision;
    }
    if !policy.enabled
        || authority.actor_status == ActorStatus::Exempt
        || observation.kind == MessageKind::Service
    {
        decision.disposition = Disposition::Ignored;
        return decision;
    }
    if signals.len() > MAX_SIGNALS
        || signals.iter().any(|signal| {
            signal.observation != observation.key
                || signal.policy_revision != policy.revision
                || signal.finding.evidence == Evidence::ExplicitRule(0)
        })
    {
        return decision;
    }

    let eligible_for_delete = authority.actor_status == ActorStatus::VerifiedRegularUser
        && matches!(observation.sender, Sender::User(id) if id > 0)
        && authority.can_delete
        && authority.within_delete_window
        && observation.coverage == Coverage::Complete
        && matches!(
            observation.kind,
            MessageKind::Text
                | MessageKind::Caption
                | MessageKind::EditedText
                | MessageKind::EditedCaption
        );

    let mut review = false;
    let mut delete = false;
    for signal in signals {
        let finding = signal.finding;
        match finding.reason.mode(policy.modes) {
            Mode::Off => continue,
            Mode::Observe => {}
            Mode::Review => review = true,
            Mode::Automatic => {
                if eligible_for_delete
                    && finding.reason.supports_delete()
                    && matches!(finding.evidence, Evidence::ExplicitRule(_))
                {
                    delete = true;
                } else {
                    review = true;
                }
            }
        }
        decision.findings.push(finding);
    }
    decision.findings.sort_unstable();
    decision.findings.dedup();

    decision.disposition = if review {
        // A conflicting or uncertain active finding gets manual review.
        Disposition::Review
    } else if delete {
        Disposition::DeleteCandidate
    } else if !decision.findings.is_empty() {
        Disposition::Observe
    } else if observation.coverage == Coverage::Partial
        || matches!(
            observation.kind,
            MessageKind::Unsupported | MessageKind::Album
        )
    {
        Disposition::Deferred
    } else {
        Disposition::NoSignal
    };
    decision
}

#[cfg(test)]
mod tests;
