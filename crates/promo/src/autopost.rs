//! F52: offline proposals for the TOR-owned posting ledger.
//! No scheduler, persistence, dispatch or retry implementation lives here.

use crate::{
    book_card::{CardMode, CardPreview, CAPTION_LIMIT, TEXT_LIMIT},
    community::{ChatKind, Scope},
    community_settings::{Selection, Snapshot},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    FirstPublicBook(u64),
    FirstChapterRelease(u64),
    Slot {
        schedule_id: u64,
        occurrence_id: u64,
    },
    ManualDraft(u64),
    WeekSlot(u64),
    Partnership {
        campaign_id: u64,
        placement_id: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    NewBook,
    ChapterUpdate,
    Recommendation,
    Collection,
    Ranking,
    WeekBook,
    Partnership,
}

/// Stable logical identity. Neither trigger nor revisions belong in this key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostKey {
    pub scope: Scope,
    pub source: Source,
    pub purpose: Purpose,
    /// Separate, explicitly authorized repost request; not a retry counter.
    pub repost_id: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    Automatic,
}

/// Already resolved by TOR using its IANA timezone and occurrence policy.
/// The UTC window is half-open. No wall-clock arithmetic occurs in Panda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub source_at: u64,
    pub due_at: u64,
    pub expires_at: u64,
}

/// First supported template layouts. No arbitrary HTML or URL substitution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Card,
    Announcement,
    Recommendation,
}

impl Template {
    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Card => "",
            Self::Announcement => "Анонс\n\n",
            Self::Recommendation => "Рекомендуем\n\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub community: Snapshot,
    pub template: Template,
    pub template_revision: u64,
    pub schedule_revision: u64,
    pub paused: bool,
    /// Last explicit activation/resume boundary for automatic selection.
    pub auto_enabled_since: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub key: PostKey,
    pub trigger: Trigger,
    pub window: Window,
    pub community_revision: u64,
    pub template_revision: u64,
    pub schedule_revision: u64,
    pub book_id: u64,
    pub book_revision: u64,
}

/// Shared revision and logical identity fence for book and digest proposals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostContext {
    pub key: PostKey,
    pub trigger: Trigger,
    pub window: Window,
    pub community_revision: u64,
    pub template_revision: u64,
    pub schedule_revision: u64,
}

impl From<Request> for PostContext {
    fn from(request: Request) -> Self {
        Self {
            key: request.key,
            trigger: request.trigger,
            window: request.window,
            community_revision: request.community_revision,
            template_revision: request.template_revision,
            schedule_revision: request.schedule_revision,
        }
    }
}

/// Immutable canonical first-public-activation fact, not a catalog row,
/// registration approval alone, or first chapter release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstPublicFact {
    pub event_id: u64,
    pub book_id: u64,
    pub activated_at: u64,
}

/// Full preview for exact TOR approval, never a dispatch permit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    request: Request,
    controller_id: i64,
    template: Template,
    card: CardPreview,
    html: String,
}

impl Preview {
    pub fn request(&self) -> Request {
        self.request
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn card(&self) -> &CardPreview {
        &self.card
    }
}

/// Trusted TOR projection, bound to the exact request. For manual posts
/// manual_confirmed must attest approval of the exact preview, not merely
/// a click or an active session. Automatic posts need current controller
/// authority and explicit opt-in, not a browser session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authority<R = Request> {
    pub request: R,
    pub controller_id: i64,
    pub controller_authorized: bool,
    pub bot_can_post: bool,
    pub public_content_in_scope: bool,
    pub channel_kind: ChatKind,
    pub official_destination: bool,
    pub first_public: Option<FirstPublicFact>,
    pub source_current: bool,
    pub official_admin: bool,
    pub manual_confirmed: bool,
    pub original_confirmed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerState {
    Queued,
    InFlight,
    Confirmed,
    Deferred,
    Rejected,
    Unknown,
    Suppressed,
    Dead,
}

/// A lookup by the exact stable logical key, performed by TOR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExistingIntent {
    pub key: PostKey,
    pub state: LedgerState,
}

/// Reference-only proposal. TOR must transactionally check uniqueness,
/// approval, current source/revisions and insert the actual CORE-003 intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntentPlan {
    pub request: Request,
    pub controller_id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    StaleRevision,
    Paused,
    AutoDisabled,
    Historical,
    Expired,
    NotDue,
    Unauthorized,
    StaleAuthority,
    PreviewChanged,
    OverLimit,
    Duplicate,
    LedgerMismatch,
    RepostNotAllowed,
    ActivationMissing,
}

fn valid_source(request: Request) -> bool {
    match (request.key.source, request.key.purpose) {
        (Source::FirstPublicBook(id), Purpose::NewBook) => id == request.book_id,
        (Source::FirstChapterRelease(id), Purpose::ChapterUpdate) => id > 0,
        (
            Source::Slot {
                schedule_id,
                occurrence_id,
            },
            Purpose::Recommendation,
        ) => schedule_id > 0 && occurrence_id > 0,
        (Source::WeekSlot(id), Purpose::WeekBook) => id > 0 && request.key.repost_id.is_none(),
        (Source::ManualDraft(id), Purpose::Recommendation) => {
            id > 0 && request.trigger == Trigger::Manual
        }
        _ => false,
    }
}

pub(crate) fn check_common_policy(
    policy: &Policy,
    request: PostContext,
    now: u64,
) -> Result<(), Denial> {
    let scope = request.key.scope;
    let window = request.window;
    if scope.environment == 0
        || scope.bot_id <= 0
        || scope.chat_id >= 0
        || request.community_revision == 0
        || matches!(
            policy.community.selection,
            Selection::Translator(id) | Selection::Team(id) | Selection::Book(id) if id <= 0
        )
        || policy.community.controller_id <= 0
        || request.template_revision == 0
        || request.schedule_revision == 0
        || window.source_at > window.due_at
        || window.due_at >= window.expires_at
        || request.key.repost_id == Some(0)
    {
        return Err(Denial::Invalid);
    }
    if scope != policy.community.scope {
        return Err(Denial::WrongScope);
    }
    if request.community_revision != policy.community.revision
        || request.template_revision != policy.template_revision
        || request.schedule_revision != policy.schedule_revision
    {
        return Err(Denial::StaleRevision);
    }
    if policy.paused || !policy.community.connected {
        return Err(Denial::Paused);
    }
    if now >= window.expires_at {
        return Err(Denial::Expired);
    }
    if request.trigger == Trigger::Automatic {
        if request.key.repost_id.is_some() {
            return Err(Denial::RepostNotAllowed);
        }
        if !policy.community.settings.autopost {
            return Err(Denial::AutoDisabled);
        }
        if window.source_at < policy.auto_enabled_since {
            return Err(Denial::Historical);
        }
    }
    Ok(())
}

fn check_policy(policy: &Policy, request: Request, now: u64) -> Result<(), Denial> {
    check_common_policy(policy, request.into(), now)?;
    if request.book_id == 0 || request.book_revision == 0 || !valid_source(request) {
        return Err(Denial::Invalid);
    }
    if matches!(policy.community.selection, Selection::Book(id) if u64::try_from(id).ok() != Some(request.book_id))
    {
        return Err(Denial::Unauthorized);
    }
    Ok(())
}

pub fn prepare_preview(
    policy: &Policy,
    request: Request,
    card: &CardPreview,
    now: u64,
) -> Result<Preview, Denial> {
    if request.key.purpose == Purpose::WeekBook {
        return Err(Denial::Invalid);
    }
    prepare_preview_inner(policy, request, card, now)
}

pub(crate) fn prepare_preview_inner(
    policy: &Policy,
    request: Request,
    card: &CardPreview,
    now: u64,
) -> Result<Preview, Denial> {
    check_policy(policy, request, now)?;
    if card.bot_id() != request.key.scope.bot_id
        || card.book_id() != request.book_id
        || card.revision() != request.book_revision
    {
        return Err(Denial::PreviewChanged);
    }
    let heading = if request.key.purpose == Purpose::WeekBook {
        "Книга недели\n\n"
    } else {
        policy.template.heading()
    };
    let limit = match card.mode() {
        CardMode::Text => TEXT_LIMIT,
        CardMode::Photo(_) => CAPTION_LIMIT,
    };
    if heading.encode_utf16().count() + card.visible_units() > limit {
        return Err(Denial::OverLimit);
    }
    Ok(Preview {
        request,
        controller_id: policy.community.controller_id,
        template: policy.template,
        card: card.clone(),
        html: format!("{heading}{}", card.html()),
    })
}

/// No queue write occurs here. The caller must supply a freshly rendered
/// F53 preview and use a durable unique key with a transactional CAS.
/// A deferred/rejected/unknown attempt is never replaced with a new intent.
pub fn plan_enqueue(
    policy: &Policy,
    approved: &Preview,
    fresh: &Preview,
    authority: &Authority,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<IntentPlan, Denial> {
    if fresh.request.key.purpose == Purpose::WeekBook {
        return Err(Denial::Invalid);
    }
    plan_enqueue_inner(policy, approved, fresh, authority, existing, now)
}

pub(crate) fn plan_enqueue_inner(
    policy: &Policy,
    approved: &Preview,
    fresh: &Preview,
    authority: &Authority,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<IntentPlan, Denial> {
    let request = fresh.request;
    check_policy(policy, request, now)?;
    if approved != fresh
        || fresh.controller_id != policy.community.controller_id
        || fresh.template != policy.template
    {
        return Err(Denial::PreviewChanged);
    }
    check_authority(policy, request, request.into(), authority, now)?;
    if matches!(request.key.source, Source::FirstPublicBook(_)) {
        let fact = authority.first_public.ok_or(Denial::ActivationMissing)?;
        if fact.event_id == 0
            || fact.book_id != request.book_id
            || fact.activated_at != request.window.source_at
            || fact.activated_at > now
        {
            return Err(Denial::ActivationMissing);
        }
    }
    check_enqueue_fence(request.into(), existing, now)?;
    Ok(IntentPlan {
        request,
        controller_id: authority.controller_id,
    })
}

pub(crate) fn check_authority<R: PartialEq>(
    policy: &Policy,
    request: R,
    context: PostContext,
    authority: &Authority<R>,
    now: u64,
) -> Result<(), Denial> {
    if authority.request != request {
        return Err(Denial::WrongScope);
    }
    if authority.observed_at > now || now >= authority.valid_until {
        return Err(Denial::StaleAuthority);
    }
    let official = policy.community.selection == Selection::Official;
    if authority.controller_id != policy.community.controller_id
        || !authority.controller_authorized
        || !authority.bot_can_post
        || !authority.public_content_in_scope
        || !authority.source_current
        || (authority.channel_kind != ChatKind::Channel
            && (official
                || !matches!(
                    context.key.purpose,
                    Purpose::WeekBook | Purpose::Partnership
                )))
        || authority.official_destination != official
        || (official && !authority.official_admin)
        || (context.trigger == Trigger::Manual && !authority.manual_confirmed)
    {
        return Err(Denial::Unauthorized);
    }
    if context.key.repost_id.is_some() && !authority.original_confirmed {
        return Err(Denial::RepostNotAllowed);
    }
    Ok(())
}

pub(crate) fn check_enqueue_fence(
    context: PostContext,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<(), Denial> {
    if context.trigger == Trigger::Automatic && now < context.window.due_at {
        return Err(Denial::NotDue);
    }
    if let Some(intent) = existing {
        return Err(if intent.key == context.key {
            Denial::Duplicate
        } else {
            Denial::LedgerMismatch
        });
    }
    Ok(())
}
