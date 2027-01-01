use super::{
    authorize, AccessError, AccessRequest, Capability, Community, Current, Grant, Rights, Subject,
};

const MIN_REMAINING_SECONDS: u64 = 30;
const MAX_REMAINING_SECONDS: u64 = 366 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SanctionKind {
    Mute,
    Ban,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BanDuration {
    Until(u64),
    Permanent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Warn,
    Delete {
        message_id: i64,
        revision: u64,
    },
    Mute {
        until: u64,
    },
    Kick,
    Ban {
        duration: BanDuration,
        revoke_history: bool,
    },
    Restore {
        sanction_id: u64,
        kind: SanctionKind,
    },
}

impl Action {
    pub fn capability(self) -> Capability {
        match self {
            Self::Warn => Capability::Warn,
            Self::Delete { .. } => Capability::Delete,
            Self::Mute { .. } => Capability::Mute,
            Self::Kick => Capability::Kick,
            Self::Ban {
                duration: BanDuration::Until(_),
                ..
            } => Capability::TemporaryBan,
            Self::Ban {
                duration: BanDuration::Permanent,
                ..
            } => Capability::PermanentBan,
            Self::Restore { .. } => Capability::Restore,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberState {
    Regular,
    Restricted,
    Banned,
    Left,
    Administrator,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExistingSanction {
    None,
    Local { id: u64, kind: SanctionKind },
    External,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MessageFacts {
    pub message_id: i64,
    pub revision: u64,
    pub author: Subject,
    pub within_delete_window: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetFacts {
    pub community: Community,
    pub subject: Subject,
    pub revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub state: MemberState,
    pub existing: ExistingSanction,
    pub message: Option<MessageFacts>,
    pub bot_rights: Rights,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Intent {
    pub access: AccessRequest,
    pub case_id: u64,
    pub intent_id: u64,
    pub reason_id: u64,
    pub target: Subject,
    pub target_revision: u64,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionError {
    Access(AccessError),
    InvalidIntent,
    StaleTarget,
    UnsafeTarget,
    MissingBotRights,
    UnsafeDuration,
    ManualOnly,
}

/// Only a local eligibility decision, never permission to dispatch.
/// TOR must persist and fence intent/attempt and recheck all facts at handoff.
pub fn validate_intent(
    intent: Intent,
    grant: Grant<'_>,
    current: Current,
    target: TargetFacts,
) -> Result<(), ActionError> {
    if intent.case_id == 0
        || intent.intent_id == 0
        || intent.reason_id == 0
        || intent.access.capability != intent.action.capability()
        || !matches!(intent.target, Subject::User(id) if id > 0)
        || intent.target == intent.access.actor
    {
        return Err(ActionError::InvalidIntent);
    }
    authorize(intent.access, grant, current).map_err(ActionError::Access)?;
    if target.community != current.community
        || target.subject != intent.target
        || target.revision == 0
        || target.revision != intent.target_revision
        || target.observed_at > current.now
        || current.now >= target.valid_until
    {
        return Err(ActionError::StaleTarget);
    }
    if !intent.action.capability().allowed_by(target.bot_rights) {
        return Err(ActionError::MissingBotRights);
    }
    if matches!(
        target.state,
        MemberState::Administrator | MemberState::Unknown | MemberState::Left
    ) {
        return Err(ActionError::UnsafeTarget);
    }
    if let Action::Restore { sanction_id, kind } = intent.action {
        let expected_state = match kind {
            SanctionKind::Mute => MemberState::Restricted,
            SanctionKind::Ban => MemberState::Banned,
        };
        if sanction_id == 0
            || target.state != expected_state
            || target.existing
                != (ExistingSanction::Local {
                    id: sanction_id,
                    kind,
                })
        {
            return Err(ActionError::UnsafeTarget);
        }
        // Restoration needs a verified previous permission set and live tests.
        return Err(ActionError::ManualOnly);
    }
    if target.state != MemberState::Regular || target.existing != ExistingSanction::None {
        return Err(ActionError::UnsafeTarget);
    }
    match intent.action {
        Action::Warn => Ok(()),
        Action::Delete {
            message_id,
            revision,
        } => {
            if message_id <= 0
                || revision == 0
                || !target.message.is_some_and(|message| {
                    message.message_id == message_id
                        && message.revision == revision
                        && message.author == intent.target
                        && message.within_delete_window
                })
            {
                return Err(ActionError::StaleTarget);
            }
            Ok(())
        }
        Action::Mute { until } => validate_duration(until, current.now),
        Action::Kick | Action::Restore { .. } => Err(ActionError::ManualOnly),
        Action::Ban {
            duration,
            revoke_history,
        } => {
            if revoke_history {
                let history = AccessRequest {
                    capability: Capability::BanWithHistory,
                    ..intent.access
                };
                authorize(history, grant, current).map_err(ActionError::Access)?;
                if !Capability::BanWithHistory.allowed_by(target.bot_rights) {
                    return Err(ActionError::MissingBotRights);
                }
            }
            if let BanDuration::Until(until) = duration {
                validate_duration(until, current.now)?;
            }
            if revoke_history || duration == BanDuration::Permanent {
                return Err(ActionError::ManualOnly);
            }
            Ok(())
        }
    }
}

fn validate_duration(until: u64, now: u64) -> Result<(), ActionError> {
    // Reject the 30-second boundary too: transport delay could make it indefinite.
    let remaining = until.saturating_sub(now);
    if remaining <= MIN_REMAINING_SECONDS || remaining > MAX_REMAINING_SECONDS {
        return Err(ActionError::UnsafeDuration);
    }
    Ok(())
}
