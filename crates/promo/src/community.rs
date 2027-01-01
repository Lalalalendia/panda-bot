//! Advisory policy for community enrollment and per-feature rights.
//! Only a trusted TOR/Telegram adapter may construct these inputs.
//! Success is not a persisted enrollment or permission to send a request.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub environment: u64,
    pub bot_id: i64,
    pub chat_id: i64,
}

impl Scope {
    fn valid(self) -> bool {
        self.environment != 0 && self.bot_id > 0 && self.chat_id < 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Group,
    Supergroup,
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorRole {
    Creator,
    Administrator,
    Member,
    Restricted,
    Left,
    Banned,
    Unknown,
}

impl ActorRole {
    fn manages_chat(self) -> bool {
        matches!(self, Self::Administrator | Self::Creator)
    }
}

/// Missing or unverified rights must be represented as false.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BotRights {
    pub administrator: bool,
    pub send_messages: bool,
    pub post_messages: bool,
    pub delete_messages: bool,
    pub restrict_members: bool,
    pub invite_users: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Posting,
    Showcase,
    DeleteMessages,
    RestrictMembers,
    JoinRequests,
}

/// A server-side enrollment request, not data accepted from a callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enrollment {
    pub scope: Scope,
    pub account_id: i64,
    pub actor_id: i64,
    pub request_id: u64,
    pub issued_at: u64,
    pub expires_at: u64,
    pub explicitly_confirmed: bool,
    pub already_consumed: bool,
}

/// Facts from independent TOR authorization and Telegram membership checks.
/// Time values are seconds on one trusted clock. Use the oldest observation
/// and earliest expiry of all constituent checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    pub scope: Scope,
    pub account_id: i64,
    pub actor_id: i64,
    pub request_id: u64,
    pub session_active: bool,
    pub binding_active: bool,
    pub actor_role: ActorRole,
    pub kind: ChatKind,
    pub rights: BotRights,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    InvalidIdentity,
    Unconfirmed,
    Replay,
    Expired,
    ContextMismatch,
    Unauthorized,
    StaleEvidence,
    ActorNotAdmin,
    BotNotAdmin,
    ExistingController,
}

/// Result for a confirmation preview. All functions remain disabled until a
/// separate, explicit, transactional TOR configuration change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    scope: Scope,
    kind: ChatKind,
    rights: BotRights,
    valid_until: u64,
}

impl Candidate {
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Advisory capability check only; never use as a live dispatch grant.
    pub fn supports(&self, capability: Capability, now: u64) -> bool {
        if now >= self.valid_until || !self.rights.administrator {
            return false;
        }
        let group = matches!(self.kind, ChatKind::Group | ChatKind::Supergroup);
        match capability {
            Capability::Posting => !group && self.rights.post_messages,
            Capability::Showcase => {
                if group {
                    self.rights.send_messages
                } else {
                    self.rights.post_messages
                }
            }
            Capability::DeleteMessages => group && self.rights.delete_messages,
            Capability::RestrictMembers => group && self.rights.restrict_members,
            Capability::JoinRequests => self.rights.invite_users,
        }
    }
}

/// The adapter must supply the existing controller for the exact scope.
/// A successful result must be followed by atomic challenge consumption and
/// a unique TOR enrollment write; this function does neither.
pub fn verify_enrollment(
    request: &Enrollment,
    evidence: &Evidence,
    existing_controller: Option<i64>,
    now: u64,
) -> Result<Candidate, Denial> {
    if !request.scope.valid()
        || request.account_id <= 0
        || request.actor_id <= 0
        || request.request_id == 0
    {
        return Err(Denial::InvalidIdentity);
    }
    if !request.explicitly_confirmed {
        return Err(Denial::Unconfirmed);
    }
    if request.already_consumed {
        return Err(Denial::Replay);
    }
    if request.issued_at > now || now >= request.expires_at {
        return Err(Denial::Expired);
    }
    if request.scope != evidence.scope
        || request.account_id != evidence.account_id
        || request.actor_id != evidence.actor_id
        || request.request_id != evidence.request_id
    {
        return Err(Denial::ContextMismatch);
    }
    if !evidence.session_active || !evidence.binding_active {
        return Err(Denial::Unauthorized);
    }
    if evidence.observed_at < request.issued_at
        || evidence.observed_at > now
        || now >= evidence.valid_until
    {
        return Err(Denial::StaleEvidence);
    }
    if !evidence.actor_role.manages_chat() {
        return Err(Denial::ActorNotAdmin);
    }
    if !evidence.rights.administrator {
        return Err(Denial::BotNotAdmin);
    }
    if existing_controller.is_some_and(|id| id != request.account_id) {
        return Err(Denial::ExistingController);
    }

    Ok(Candidate {
        scope: request.scope,
        kind: evidence.kind,
        rights: evidence.rights,
        valid_until: evidence.valid_until.min(request.expires_at),
    })
}
