use crate::guard::policy::{Community, Current, Subject};
use panda_core::{Profile, Scope};

pub const MAX_RETENTION: u64 = 365 * 86400;
pub const MAX_RECORDS: usize = 64;
pub const MAX_FRESHNESS: u64 = 60;

/// TOR's authoritative, separately approved sharing policy. The global
/// epoch must advance on any correction, opt-out, erasure or backup restore.
/// The live watermark is external to the restored snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Governance {
    pub scope: Scope,
    pub revision: u64,
    pub grant_revision: u64,
    pub epoch: u64,
    pub minimum_epoch: u64,
    pub now: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub approved: bool,
    pub privacy_approved: bool,
    pub retention_approved: bool,
    pub strict_approved: bool,
    pub retention: u64,
}

pub(super) fn fresh(now: u64, observed_at: u64, valid_until: u64) -> bool {
    observed_at <= now && now < valid_until && valid_until - observed_at <= MAX_FRESHNESS
}

impl Governance {
    pub(super) fn valid(self) -> bool {
        self.scope.profile == Profile::Promo
            && self.revision > 0
            && self.grant_revision > 0
            && self.minimum_epoch > 0
            && self.epoch >= self.minimum_epoch
            && fresh(self.now, self.observed_at, self.valid_until)
    }

    pub(super) fn active(self) -> bool {
        self.valid()
            && self.approved
            && self.privacy_approved
            && self.retention_approved
            && (1..=MAX_RETENTION).contains(&self.retention)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    Inform,
    Enhanced,
    Strict,
}

/// Local owner-controlled opt-in snapshot; publishing and consuming are
/// independent. A local moderator grant alone is not sharing consent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Consent {
    pub current: Current,
    pub governance_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub verified: bool,
    pub owner_approved: bool,
    pub privacy_notice: bool,
    pub publish: bool,
    pub mode: Mode,
}

impl Consent {
    pub(super) fn valid(self, governance: Governance) -> bool {
        self.current.community.valid()
            && self.current.community.scope == governance.scope
            && self.current.policy_revision > 0
            && self.current.connected
            && self.current.enabled
            && self.current.now == governance.now
            && self.governance_revision == governance.revision
            && self.verified
            && self.owner_approved
            && self.privacy_notice
            && fresh(governance.now, self.observed_at, self.valid_until)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Privilege {
    Review,
    Revoke,
    Erase,
}

/// Central delegation, never derived from a local ReviewShared grant.
/// Supplied by trusted TOR authorization, not a participant message.
#[derive(Clone, Copy)]
pub struct CentralGrant<'a> {
    pub scope: Scope,
    pub actor: Subject,
    pub revision: u64,
    pub grant_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub verified: bool,
    pub privileges: &'a [Privilege],
}

impl CentralGrant<'_> {
    pub(super) fn permits(self, governance: Governance, privilege: Privilege) -> bool {
        governance.valid()
            && self.scope == governance.scope
            && matches!(self.actor, Subject::User(id) if id > 0)
            && self.revision == governance.revision
            && self.grant_revision == governance.grant_revision
            && self.verified
            && fresh(governance.now, self.observed_at, self.valid_until)
            && self.privileges.len() <= 3
            && self.privileges.contains(&privilege)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Spam,
    Scam,
    Raid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Disabled,
    Authority,
    Scope,
    Coverage,
    Conflict,
    Stale,
    Capacity,
    RateLimit,
}

/// Internal provenance. Never included in a consumer-facing result.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::guard) struct Proof {
    pub community: Community,
    pub case_id: u64,
    pub message_id: i64,
    pub object_revision: u64,
    pub decision_id: u64,
    pub subject: Subject,
    pub reviewer: Subject,
    pub confirmed_at: u64,
    pub policy_revision: u64,
    pub kind: Kind,
}
