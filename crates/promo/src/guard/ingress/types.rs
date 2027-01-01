use std::num::NonZeroU64;

use panda_core::{delivery::Endpoint, inbox::Update, Environment, Profile};

use crate::guard::{MessageKind, Sender};

pub const MAX_UPDATE_BYTES: usize = 256 * 1024;
pub(super) const MAX_ID: u64 = 9_007_199_254_740_991;
const MAX_FRESHNESS: u64 = 60;

/// Outer scope for all Guard state. Never derive it from a Telegram payload.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Partition {
    pub endpoint: Endpoint,
    pub chat_id: i64,
    pub binding_revision: NonZeroU64,
}

impl Partition {
    pub(super) fn valid(self) -> bool {
        self.endpoint.scope.profile == Profile::Promo
            && self.endpoint.bot_id.get() <= MAX_ID
            && self.chat_id < 0
            && self.chat_id.unsigned_abs() <= MAX_ID
            && self.binding_revision.get() <= i64::MAX as u64
    }
}

#[derive(Clone, Copy)]
pub struct Binding {
    pub partition: Partition,
    pub now: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub verified: bool,
    pub connected: bool,
    /// Independently configured test group, not a value from the update.
    pub only_test_chat: Option<i64>,
}

impl Binding {
    pub(super) fn check(self) -> Result<(), Problem> {
        if !self.partition.valid() || !self.verified || !self.connected {
            return Err(Problem::Binding);
        }
        let expected = match self.partition.endpoint.scope.environment {
            Environment::Test => Some(self.partition.chat_id),
            Environment::Production => None,
        };
        if self.only_test_chat != expected {
            return Err(Problem::Binding);
        }
        if self.observed_at > self.now
            || self.now >= self.valid_until
            || self.valid_until - self.observed_at > MAX_FRESHNESS
        {
            return Err(Problem::Stale);
        }
        Ok(())
    }
}

/// Server-side unique committed row and current consumer lease, not poll offset.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct RowKey {
    pub partition: Partition,
    pub inbox_id: NonZeroU64,
    pub claim_generation: NonZeroU64,
    pub update_id: u64,
}

/// Only the authenticated TOR consumer may construct this envelope after
/// the inbox transaction commits. The adapter verifies its lease in TOR.
/// No public JSON constructor or implied commit from a polled Update.
pub struct Committed<'a> {
    pub key: RowKey,
    pub update: &'a Update,
    pub lease_observed_at: u64,
    pub lease_valid_until: u64,
    pub committed_and_claimed: bool,
}

impl Committed<'_> {
    pub(super) fn check(&self, binding: Binding) -> Result<(), Problem> {
        binding.check()?;
        if self.key.partition != binding.partition {
            return Err(Problem::Binding);
        }
        if !self.committed_and_claimed
            || self.key.update_id != self.update.id
            || self.update.id >= MAX_ID
            || self.key.inbox_id.get() > i64::MAX as u64
            || self.key.claim_generation.get() > i64::MAX as u64
        {
            return Err(Problem::Uncommitted);
        }
        if self.lease_observed_at > binding.now
            || binding.now >= self.lease_valid_until
            || self.lease_valid_until - self.lease_observed_at > MAX_FRESHNESS
        {
            return Err(Problem::Stale);
        }
        if self.update.payload.is_empty() || self.update.payload.len() > MAX_UPDATE_BYTES {
            return Err(Problem::Size);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Binding,
    Uncommitted,
    Stale,
    Size,
    Malformed,
    ForeignChat,
    Revision,
    Replay,
    Superseded,
    Coverage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Message,
    JoinRequest,
    Membership,
    BotMembership,
    CallbackResolver,
    OtherProfileFeature,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Membership {
    Administrator,
    Member,
    RestrictedMember,
    RestrictedNonMember,
    Left,
    Banned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JoinRequest {
    pub user: u64,
    pub at: u64,
    /// Temporary contact reported by Telegram, not a dispatch permit.
    pub user_chat_id: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MembershipChange {
    pub actor: Sender,
    pub subject: Sender,
    pub at: u64,
    pub before: Membership,
    pub after: Membership,
    pub bot_membership: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provenance {
    Original,
    QuotedOrForwarded,
    Unknown,
}

/// Borrowed decoded text is only used during evaluation. Never Debug/log it.
pub(super) enum OwnedKind {
    Url,
    TextLink(String),
    Other,
    Unsupported,
}

pub(super) struct OwnedEntity {
    pub offset: usize,
    pub length: usize,
    pub kind: OwnedKind,
}

pub struct Message {
    pub(super) id: i64,
    pub(super) sender: Sender,
    pub(super) kind: MessageKind,
    pub(super) provenance: Provenance,
    pub(super) published_at: u64,
    pub(super) revision_at: u64,
    pub(super) is_edit: bool,
    pub(super) is_command: bool,
    pub(super) complete: bool,
    pub(super) text: String,
    pub(super) entities: Vec<OwnedEntity>,
}

impl Message {
    pub fn id(&self) -> i64 {
        self.id
    }
    pub fn sender(&self) -> Sender {
        self.sender
    }
    pub fn kind(&self) -> MessageKind {
        self.kind
    }
    pub fn complete(&self) -> bool {
        self.complete
    }
    pub fn provenance(&self) -> Provenance {
        self.provenance
    }
    pub fn published_at(&self) -> u64 {
        self.published_at
    }
    pub fn revision_at(&self) -> u64 {
        self.revision_at
    }
    pub fn is_edit(&self) -> bool {
        self.is_edit
    }

    pub(super) fn entities(&self) -> Vec<crate::guard::filters::Entity<'_>> {
        use crate::guard::filters::{Entity, EntityKind};
        self.entities
            .iter()
            .map(|entity| Entity {
                offset: entity.offset,
                length: entity.length,
                kind: match &entity.kind {
                    OwnedKind::Url => EntityKind::Url,
                    OwnedKind::TextLink(target) => EntityKind::TextLink(target),
                    OwnedKind::Other => EntityKind::Other,
                    OwnedKind::Unsupported => EntityKind::Unsupported,
                },
            })
            .collect()
    }
}

pub enum Event {
    Message(Message),
    JoinRequest(JoinRequest),
    Membership(MembershipChange),
    Routed(Route),
}

/// No public fields: bind parsed event to the exact committed row.
pub struct Decoded {
    pub(super) key: RowKey,
    pub(super) event: Event,
    pub(super) valid_until: u64,
}

impl Decoded {
    pub fn key(&self) -> RowKey {
        self.key
    }
    pub fn event(&self) -> &Event {
        &self.event
    }
    pub fn route(&self) -> Route {
        match &self.event {
            Event::Message(_) => Route::Message,
            Event::JoinRequest(_) => Route::JoinRequest,
            Event::Membership(m) if m.bot_membership => Route::BotMembership,
            Event::Membership(_) => Route::Membership,
            Event::Routed(route) => *route,
        }
    }
}
