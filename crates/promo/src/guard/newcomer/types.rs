use crate::guard::policy::{Community, MemberState};

pub const MAX_WINDOW: u64 = 86400;
pub const MAX_LEASES: usize = 32;

/// Internal schema v1: explicit independent permission bits, not Bot API
/// wire fields. The adapter must reject unknown/missing permission fields.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Permissions(u16);

impl Permissions {
    pub const NONE: Self = Self(0);
    pub const SEND_MESSAGES: Self = Self(1);
    // Audios, documents, photos, videos, video notes, voice notes, other messages.
    // Polls and web previews are separate; the latter is not a link ban.
    pub const MEDIA: Self = Self(0x017e);
    pub const CONTENT: Self = Self(0x03ff);
    pub const ALL: Self = Self(0x3fff);

    pub fn from_bits(bits: u16) -> Option<Self> {
        (bits & !Self::ALL.0 == 0).then_some(Self(bits))
    }

    pub fn bits(self) -> u16 {
        self.0
    }

    pub fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn contains(self, other: Self) -> bool {
        self.intersect(other) == other
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key {
    pub community: Community,
    pub user: u64,
    pub episode: u64,
}

impl Key {
    pub(super) fn valid(self) -> bool {
        self.community.valid() && self.user > 0 && self.episode > 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expiry {
    Until(u64),
    Indefinite,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Individual {
    pub allowed: Permissions,
    pub expiry: Expiry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub defaults: Permissions,
    pub individual: Option<Individual>,
    pub effective: Permissions,
}

impl Snapshot {
    pub(super) fn valid(self) -> bool {
        self.effective
            == self
                .defaults
                .intersect(self.individual.map_or(Permissions::ALL, |i| i.allowed))
            && !matches!(
                self.individual,
                Some(Individual {
                    expiry: Expiry::Until(0),
                    ..
                })
            )
    }
}

/// Fresh, complete observation from the trusted TOR/Telegram adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Live {
    pub key: Key,
    pub policy_revision: u64,
    pub now: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub connected: bool,
    pub enabled: bool,
    pub verified: bool,
    pub continuous: bool,
    pub supergroup: bool,
    pub can_restrict: bool,
    pub membership: MemberState,
    pub permissions: Snapshot,
    /// Exact current owned ledger version, not inferred from equal rights.
    pub owned_version: Option<u64>,
    pub external_conflict: bool,
}

impl Live {
    pub(super) fn current(self) -> bool {
        self.key.valid()
            && self.policy_revision > 0
            && self.connected
            && self.verified
            && self.continuous
            && !self.external_conflict
            && self.observed_at <= self.now
            && self.now < self.valid_until
            && self.permissions.valid()
            && match self.membership {
                MemberState::Regular => {
                    self.permissions.individual.is_none() && self.owned_version.is_none()
                }
                MemberState::Restricted => self.permissions.individual.is_some(),
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Scope,
    Config,
    Authority,
    Clock,
    Conflict,
    Capacity,
    UnsafeDuration,
    Manual,
}

pub(super) fn valid_window(seconds: u64) -> bool {
    (1..=MAX_WINDOW).contains(&seconds)
}
