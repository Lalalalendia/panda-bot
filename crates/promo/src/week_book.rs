//! PROMO-BOOK-004: editorial book of the week, separate from rankings.
//! TOR owns timezone resolution, durable selection CAS and the F52 ledger.

use crate::{
    autopost::{
        plan_enqueue_inner, prepare_preview_inner, Authority, ExistingIntent, IntentPlan, Policy,
        PostKey, Preview, Purpose, Request, Source, Trigger, Window,
    },
    book_card::CardPreview,
    community::Scope,
    community_settings::Snapshot,
    showcase::{Access, BookRef, Feed, Showcase},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekSlot {
    pub scope: Scope,
    /// Canonical immutable TOR period identity, stable across timezone edits.
    pub id: u64,
    pub starts_at: u64,
    pub ends_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub slot: WeekSlot,
    pub revision: u64,
    pub book_id: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub community: Snapshot,
    pub enabled: bool,
    pub post_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeAuthority {
    pub expected: Placement,
    pub community_revision: u64,
    pub controller_id: i64,
    pub actor_id: i64,
    pub requested_book: Option<u64>,
    pub can_manage: bool,
    pub confirmed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Disabled,
    OutsidePeriod,
    Unauthorized,
    Stale,
    Unchanged,
    Unavailable,
    RevisionExhausted,
    PreviewChanged,
    Showcase(crate::showcase::Denial),
    Posting(crate::autopost::Denial),
}

impl From<crate::showcase::Denial> for Denial {
    fn from(value: crate::showcase::Denial) -> Self {
        Self::Showcase(value)
    }
}

impl From<crate::autopost::Denial> for Denial {
    fn from(value: crate::autopost::Denial) -> Self {
        Self::Posting(value)
    }
}

fn check_slot(config: Config, placement: Placement, now: u64) -> Result<(), Denial> {
    let slot = placement.slot;
    if slot.scope != config.community.scope {
        return Err(Denial::WrongScope);
    }
    if slot.id == 0
        || slot.scope.environment == 0
        || slot.scope.bot_id <= 0
        || slot.scope.chat_id >= 0
        || slot.starts_at >= slot.ends_at
        || placement.revision == 0
        || placement.book_id == Some(0)
    {
        return Err(Denial::Invalid);
    }
    if !config.community.connected || !config.enabled {
        return Err(Denial::Disabled);
    }
    if now < slot.starts_at || now >= slot.ends_at {
        return Err(Denial::OutsidePeriod);
    }
    Ok(())
}

fn eligible<'a>(
    config: Config,
    showcase: &'a Showcase,
    access: &Access,
    now: u64,
) -> Result<&'a [BookRef], Denial> {
    if access.key.feed != Feed::Books {
        return Err(Denial::Invalid);
    }
    Ok(showcase.eligible_books(&config.community, access, now)?)
}

/// A manual change proposes one replacement or clear, not a rank change.
/// The durable write must compare the exact old placement and config revision.
pub fn plan_change(
    config: Config,
    placement: Placement,
    authority: ChangeAuthority,
    showcase: &Showcase,
    access: &Access,
    now: u64,
) -> Result<Placement, Denial> {
    check_slot(config, placement, now)?;
    if authority.expected != placement
        || authority.community_revision != config.community.revision
        || authority.observed_at > now
        || now >= authority.valid_until
    {
        return Err(Denial::Stale);
    }
    if !authority.can_manage
        || !authority.confirmed
        || authority.controller_id != config.community.controller_id
        || authority.actor_id <= 0
        || authority.actor_id != access.key.actor_id
    {
        return Err(Denial::Unauthorized);
    }
    let books = eligible(config, showcase, access, now)?;
    if authority.requested_book == placement.book_id {
        return Err(Denial::Unchanged);
    }
    if authority
        .requested_book
        .is_some_and(|id| !books.iter().any(|book| book.book_id == id))
    {
        return Err(Denial::Unavailable);
    }
    Ok(Placement {
        revision: placement
            .revision
            .checked_add(1)
            .ok_or(Denial::RevisionExhausted)?,
        book_id: authority.requested_book,
        ..placement
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentBook {
    placement: Placement,
    book: BookRef,
    community_revision: u64,
    valid_until: u64,
}

impl CurrentBook {
    pub fn book(&self) -> BookRef {
        self.book
    }
}

/// Read-only /weekbook source; no account requirement or automatic fallback.
/// A newly hidden book returns None until the owner explicitly changes it.
pub fn current_book(
    config: Config,
    placement: Placement,
    showcase: &Showcase,
    access: &Access,
    now: u64,
) -> Result<Option<CurrentBook>, Denial> {
    check_slot(config, placement, now)?;
    let books = eligible(config, showcase, access, now)?;
    Ok(books
        .iter()
        .find(|book| Some(book.book_id) == placement.book_id)
        .map(|book| CurrentBook {
            placement,
            book: *book,
            community_revision: config.community.revision,
            valid_until: access
                .valid_until
                .min(showcase.valid_until())
                .min(placement.slot.ends_at),
        }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekPreview {
    placement: Placement,
    preview: Preview,
    valid_until: u64,
}

impl WeekPreview {
    pub fn request(&self) -> Request {
        self.preview.request()
    }

    pub fn html(&self) -> &str {
        self.preview.html()
    }
}

/// Use an independently re-rendered F53 card for the current placement.
/// Manual and automatic posts share a single stable logical week identity.
pub fn prepare_post(
    config: Config,
    current: CurrentBook,
    policy: &Policy,
    card: &CardPreview,
    due_at: u64,
    trigger: Trigger,
    now: u64,
) -> Result<WeekPreview, Denial> {
    let placement = current.placement;
    check_slot(config, placement, now)?;
    if !config.post_enabled {
        return Err(Denial::Disabled);
    }
    if config.community != policy.community
        || current.community_revision != config.community.revision
        || now >= current.valid_until
    {
        return Err(Denial::Stale);
    }
    let request = Request {
        key: PostKey {
            scope: placement.slot.scope,
            source: Source::WeekSlot(placement.slot.id),
            purpose: Purpose::WeekBook,
            repost_id: None,
        },
        trigger,
        window: Window {
            source_at: placement.slot.starts_at,
            due_at,
            expires_at: placement.slot.ends_at,
        },
        community_revision: current.community_revision,
        template_revision: policy.template_revision,
        schedule_revision: policy.schedule_revision,
        book_id: current.book.book_id,
        book_revision: current.book.revision,
    };
    Ok(WeekPreview {
        placement,
        preview: prepare_preview_inner(policy, request, card, now)?,
        valid_until: current.valid_until,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostAuthority {
    pub placement: Placement,
    pub grant: Authority,
}

/// Reuse F52; a replacement never permits a second send in the same slot.
/// Editing a confirmed existing post is a separate, not implemented action.
pub fn plan_post(
    config: Config,
    policy: &Policy,
    approved: &WeekPreview,
    fresh: &WeekPreview,
    authority: &PostAuthority,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<IntentPlan, Denial> {
    check_slot(config, fresh.placement, now)?;
    if !config.post_enabled {
        return Err(Denial::Disabled);
    }
    if config.community != policy.community || now >= fresh.valid_until {
        return Err(Denial::Stale);
    }
    if approved.placement != fresh.placement || authority.placement != fresh.placement {
        return Err(Denial::PreviewChanged);
    }
    Ok(plan_enqueue_inner(
        policy,
        &approved.preview,
        &fresh.preview,
        &authority.grant,
        existing,
        now,
    )?)
}
