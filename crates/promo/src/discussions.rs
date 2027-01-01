//! F55: verified logical discussion associations and native forward receipts.
//! No Telegram link mutation, invite creation, mirroring or direct delivery.

use crate::{
    attribution::PublicUsername,
    community::{ChatKind, Scope},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Book(u64),
    Team(u64),
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Independent,
    NativeLinked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeLink {
    Unknown,
    Unlinked,
    Linked(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    pub id: u64,
    pub revision: u64,
    pub subject: Subject,
    pub group: Scope,
    pub channel: Option<Scope>,
    pub group_revision: u64,
    pub channel_revision: Option<u64>,
    pub topic_id: Option<u64>,
    pub mode: Mode,
    pub public_link_opt_in: bool,
    pub active: bool,
}

/// Fresh verified facts for one connected chat. Authorization attests
/// explicit current association consent and the relevant TOR permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    pub scope: Scope,
    pub revision: u64,
    pub kind: ChatKind,
    pub connected: bool,
    pub authorized: bool,
    pub native_link: NativeLink,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proof {
    pub relation: Relation,
    pub current_relation: bool,
    pub subject_public: bool,
    pub subject_authorized: bool,
    pub group: Side,
    pub channel: Option<Side>,
    pub topic_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    Stale,
    NativeMismatch,
    Private,
    WrongMode,
    Duplicate,
    Conflict,
}

fn valid_scope(scope: Scope) -> bool {
    scope.environment > 0 && scope.bot_id > 0 && scope.chat_id < 0
}

fn fresh(observed_at: u64, valid_until: u64, now: u64) -> bool {
    observed_at <= now && now < valid_until
}

fn check_side(
    scope: Scope,
    revision: u64,
    side: Side,
    now: u64,
) -> Result<(), Denial> {
    if scope != side.scope {
        return Err(Denial::WrongScope);
    }
    if revision == 0 || revision != side.revision || !fresh(side.observed_at, side.valid_until, now)
    {
        return Err(Denial::Stale);
    }
    if !side.connected || !side.authorized {
        return Err(Denial::Unauthorized);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verified {
    relation: Relation,
    valid_until: u64,
}

impl Verified {
    pub fn relation(&self) -> Relation {
        self.relation
    }

    fn current(&self, now: u64) -> Result<(), Denial> {
        if now >= self.valid_until {
            Err(Denial::Stale)
        } else {
            Ok(())
        }
    }
}

/// A logical association is never established by a native link alone.
/// TOR supplies current independent approvals and enforces durable CAS.
pub fn verify(
    relation: Relation,
    proof: Proof,
    now: u64,
) -> Result<Verified, Denial> {
    if relation != proof.relation {
        return Err(Denial::WrongScope);
    }
    if relation.id == 0
        || relation.revision == 0
        || !valid_scope(relation.group)
        || matches!(relation.subject, Subject::Book(0) | Subject::Team(0))
        || relation.topic_id == Some(0)
        || (relation.subject == Subject::Channel && relation.channel.is_none())
    {
        return Err(Denial::Invalid);
    }
    if !proof.current_relation {
        return Err(Denial::Stale);
    }
    if !relation.active || !proof.subject_public || !proof.subject_authorized {
        return Err(Denial::Unauthorized);
    }
    check_side(relation.group, relation.group_revision, proof.group, now)?;
    if !matches!(proof.group.kind, ChatKind::Group | ChatKind::Supergroup)
        || (relation.topic_id.is_some()
            && (proof.group.kind != ChatKind::Supergroup || !proof.topic_open))
    {
        return Err(Denial::Invalid);
    }
    let valid_until = match (relation.channel, relation.channel_revision, proof.channel) {
        (None, None, None) if relation.mode == Mode::Independent => proof.group.valid_until,
        (Some(channel), Some(revision), Some(side)) => {
            if !valid_scope(channel)
                || channel.environment != relation.group.environment
                || channel.bot_id != relation.group.bot_id
                || channel.chat_id == relation.group.chat_id
                || side.kind != ChatKind::Channel
            {
                return Err(Denial::Invalid);
            }
            check_side(channel, revision, side, now)?;
            let group_link = proof.group.native_link;
            let channel_link = side.native_link;
            let mutual = group_link == NativeLink::Linked(channel.chat_id)
                && channel_link == NativeLink::Linked(relation.group.chat_id);
            match relation.mode {
                Mode::NativeLinked if !mutual => return Err(Denial::NativeMismatch),
                Mode::Independent
                    if matches!(group_link, NativeLink::Unknown)
                        || matches!(channel_link, NativeLink::Unknown)
                        || group_link == NativeLink::Linked(channel.chat_id)
                        || channel_link == NativeLink::Linked(relation.group.chat_id) =>
                {
                    return Err(Denial::NativeMismatch);
                }
                _ => {}
            }
            proof.group.valid_until.min(side.valid_until)
        }
        _ => return Err(Denial::Invalid),
    };
    Ok(Verified {
        relation,
        valid_until,
    })
}

pub struct UsernameProof<'a> {
    pub scope: Scope,
    pub relation_id: u64,
    pub relation_revision: u64,
    pub username: &'a PublicUsername,
    pub resolves_to_exact_chat: bool,
    pub approved_public: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Public DTO contains only a verified canonical URL, never an invite hash.
pub fn public_link(
    verified: &Verified,
    proof: &UsernameProof<'_>,
    now: u64,
) -> Result<String, Denial> {
    verified.current(now)?;
    let relation = verified.relation;
    if proof.scope != relation.group
        || proof.relation_id != relation.id
        || proof.relation_revision != relation.revision
    {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !relation.public_link_opt_in || !proof.approved_public || !proof.resolves_to_exact_chat {
        return Err(Denial::Private);
    }
    Ok(proof.username.url())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcePost {
    pub scope: Scope,
    pub message_id: u64,
    pub confirmed_own_publication: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForwardEvent {
    pub group: Scope,
    pub origin: Scope,
    pub source_message_id: u64,
    pub group_message_id: u64,
    pub automatic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostKey {
    pub channel: Scope,
    pub channel_message_id: u64,
    pub group: Scope,
}

fn post_key(verified: &Verified, source: SourcePost) -> Result<PostKey, Denial> {
    if verified.relation.channel != Some(source.scope) {
        return Err(Denial::WrongScope);
    }
    if source.message_id == 0 || !source.confirmed_own_publication {
        return Err(Denial::Unauthorized);
    }
    Ok(PostKey {
        channel: source.scope,
        channel_message_id: source.message_id,
        group: verified.relation.group,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Correlation {
    pub key: PostKey,
    pub group_message_id: u64,
}

/// An automatic forward is a receipt, not a request to send a new message.
pub fn correlate_native(
    verified: &Verified,
    source: SourcePost,
    event: ForwardEvent,
    existing: Option<Correlation>,
    now: u64,
) -> Result<Correlation, Denial> {
    verified.current(now)?;
    if verified.relation.mode != Mode::NativeLinked {
        return Err(Denial::WrongMode);
    }
    let key = post_key(verified, source)?;
    if event.group != key.group
        || event.origin != key.channel
        || event.source_message_id != key.channel_message_id
    {
        return Err(Denial::WrongScope);
    }
    if !event.automatic || event.group_message_id == 0 {
        return Err(Denial::Invalid);
    }
    let correlation = Correlation {
        key,
        group_message_id: event.group_message_id,
    };
    if let Some(old) = existing {
        return Err(if old == correlation {
            Denial::Duplicate
        } else {
            Denial::Conflict
        });
    }
    Ok(correlation)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrosspostProof {
    pub relation: Relation,
    pub key: PostKey,
    pub content_revision: u64,
    pub exact_preview_approved: bool,
    pub group_can_post: bool,
    pub source_current: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// The ledger uses the stable source post and destination, not relation
/// revision. All known prior intents (including unknown) prevent a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrosspostPlan {
    pub key: PostKey,
    pub relation_revision: u64,
    pub topic_id: Option<u64>,
    pub content_revision: u64,
}

pub fn plan_crosspost(
    verified: &Verified,
    source: SourcePost,
    proof: CrosspostProof,
    existing: Option<PostKey>,
    now: u64,
) -> Result<CrosspostPlan, Denial> {
    verified.current(now)?;
    if verified.relation.mode != Mode::Independent {
        return Err(Denial::WrongMode);
    }
    let key = post_key(verified, source)?;
    if proof.relation != verified.relation || proof.key != key {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if proof.content_revision == 0
        || !proof.exact_preview_approved
        || !proof.group_can_post
        || !proof.source_current
    {
        return Err(Denial::Unauthorized);
    }
    if let Some(old) = existing {
        return Err(if old == key {
            Denial::Duplicate
        } else {
            Denial::Conflict
        });
    }
    Ok(CrosspostPlan {
        key,
        relation_revision: verified.relation.revision,
        topic_id: verified.relation.topic_id,
        content_revision: proof.content_revision,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnlinkProof {
    pub expected: Relation,
    pub withdrawing_side: Scope,
    pub actor_id: i64,
    pub authorized_withdrawal: bool,
    pub confirmed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Either authorized side can withdraw its consent even if native linkage
/// or public visibility has changed. Only the logical TOR relation changes.
pub fn plan_unlink(
    relation: Relation,
    proof: UnlinkProof,
    now: u64,
) -> Result<Relation, Denial> {
    if proof.expected != relation {
        return Err(Denial::Stale);
    }
    if proof.withdrawing_side != relation.group && Some(proof.withdrawing_side) != relation.channel {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if relation.id == 0 || relation.revision == 0 {
        return Err(Denial::Invalid);
    }
    if !relation.active {
        return Err(Denial::Duplicate);
    }
    if proof.actor_id <= 0 || !proof.authorized_withdrawal || !proof.confirmed {
        return Err(Denial::Unauthorized);
    }
    Ok(Relation {
        revision: relation.revision.checked_add(1).ok_or(Denial::Invalid)?,
        active: false,
        public_link_opt_in: false,
        ..relation
    })
}
