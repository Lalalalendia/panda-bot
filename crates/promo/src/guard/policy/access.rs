use panda_core::{Profile, Scope};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Community {
    pub scope: Scope,
    pub chat_id: i64,
}

impl Community {
    pub fn valid(self) -> bool {
        self.scope.profile == Profile::Promo && self.chat_id < 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Subject {
    User(u64),
    SenderChat(i64),
    Unknown,
}

impl Subject {
    pub fn valid(self) -> bool {
        match self {
            Self::User(id) => id > 0,
            Self::SenderChat(id) => id < 0,
            Self::Unknown => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Owner,
    Configurator,
    Moderator,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    View,
    Configure,
    ManageLists,
    ReviewShared,
    ReviewReports,
    ReviewAppeals,
    Warn,
    Delete,
    Mute,
    Kick,
    TemporaryBan,
    PermanentBan,
    BanWithHistory,
    Restore,
}

impl Capability {
    fn permitted_role(self, role: Role) -> bool {
        match role {
            Role::Owner => true,
            Role::Configurator => {
                matches!(self, Self::View | Self::Configure | Self::ManageLists)
            }
            Role::Moderator => self != Self::Configure,
            Role::ReadOnly => self == Self::View,
        }
    }

    fn sanction(self) -> bool {
        matches!(
            self,
            Self::Warn
                | Self::Delete
                | Self::Mute
                | Self::Kick
                | Self::TemporaryBan
                | Self::PermanentBan
                | Self::BanWithHistory
                | Self::Restore
        )
    }

    pub(crate) fn allowed_by(self, rights: Rights) -> bool {
        match self {
            Self::Warn => rights.send,
            Self::Delete => rights.delete,
            Self::Mute | Self::Kick | Self::TemporaryBan | Self::PermanentBan | Self::Restore => {
                rights.restrict
            }
            Self::BanWithHistory => rights.restrict && rights.delete,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rights {
    pub send: bool,
    pub delete: bool,
    pub restrict: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelegramStatus {
    Administrator,
    Member,
    Unknown,
}

/// All versions and times are supplied by the authoritative adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Current {
    pub community: Community,
    pub policy_revision: u64,
    pub grant_revision: u64,
    pub now: u64,
    pub connected: bool,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccessRequest {
    pub community: Community,
    pub actor: Subject,
    pub policy_revision: u64,
    pub grant_revision: u64,
    pub capability: Capability,
}

/// A trusted TOR delegation combined with a fresh Telegram rights observation.
/// Never construct this from an unverified command or callback.
#[derive(Clone, Copy, Debug)]
pub struct Grant<'a> {
    pub community: Community,
    pub actor: Subject,
    pub policy_revision: u64,
    pub grant_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub role: Role,
    pub capabilities: &'a [Capability],
    pub telegram_status: TelegramStatus,
    pub rights: Rights,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessError {
    WrongScope,
    UnverifiedActor,
    Disconnected,
    Stale,
    Paused,
    MissingCapability,
    MissingTelegramRights,
}

pub fn authorize(
    request: AccessRequest,
    grant: Grant<'_>,
    current: Current,
) -> Result<(), AccessError> {
    if !current.community.valid()
        || request.community != current.community
        || grant.community != current.community
    {
        return Err(AccessError::WrongScope);
    }
    if !matches!(request.actor, Subject::User(id) if id > 0) || request.actor != grant.actor {
        return Err(AccessError::UnverifiedActor);
    }
    if !current.connected {
        return Err(AccessError::Disconnected);
    }
    if current.policy_revision == 0
        || current.grant_revision == 0
        || request.policy_revision != current.policy_revision
        || request.grant_revision != current.grant_revision
        || grant.policy_revision != current.policy_revision
        || grant.grant_revision != current.grant_revision
        || grant.observed_at > current.now
        || current.now >= grant.valid_until
    {
        return Err(AccessError::Stale);
    }
    let capability = request.capability;
    if capability.sanction() && !current.enabled {
        return Err(AccessError::Paused);
    }
    if grant.capabilities.len() > 16
        || !capability.permitted_role(grant.role)
        || !grant.capabilities.contains(&capability)
    {
        return Err(AccessError::MissingCapability);
    }
    if grant.telegram_status == TelegramStatus::Unknown
        || (capability != Capability::View
            && grant.telegram_status != TelegramStatus::Administrator)
        || !capability.allowed_by(grant.rights)
    {
        return Err(AccessError::MissingTelegramRights);
    }
    Ok(())
}
