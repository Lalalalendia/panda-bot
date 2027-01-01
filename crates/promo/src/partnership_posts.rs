//! PART-002/004: independently approved directional F52 post proposals.
//! A campaign is not a second scheduler or delivery ledger.

use crate::{
    attribution::CampaignId,
    audience::fresh,
    autopost::{
        self, Authority, ExistingIntent, PostContext, PostKey, Purpose, Source, Trigger, Window,
    },
    book_card::{CardMode, CardPreview, CAPTION_LIMIT, TEXT_LIMIT},
    community::{ChatKind, Scope},
    partnerships::{
        authorize_pair, Denial as PairDenial, Manager, Offer, PairProof, Party,
        Purpose as PairPurpose,
    },
};
use std::collections::BTreeSet;

pub const MAX_PLACEMENTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub campaign_id: u64,
    pub campaign_revision: u64,
    pub id: u64,
    pub offer: Offer,
    pub source: Party,
    pub destination: Party,
    pub thread_id: Option<u64>,
    pub book_id: u64,
    pub book_revision: u64,
    pub context: PostContext,
    /// Optional F51 identifier allocated by TOR for this exact placement.
    pub tracking: Option<CampaignId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    Stale,
    Changed,
    OverLimit,
    Duplicate,
    Pair(PairDenial),
    Posting(autopost::Denial),
}

impl From<PairDenial> for Denial {
    fn from(value: PairDenial) -> Self {
        Self::Pair(value)
    }
}

impl From<autopost::Denial> for Denial {
    fn from(value: autopost::Denial) -> Self {
        Self::Posting(value)
    }
}

fn check(placement: Placement, pair: PairProof, now: u64) -> Result<(), Denial> {
    authorize_pair(placement.offer, pair, now)?;
    if !matches!(
        placement.offer.purpose,
        PairPurpose::Recommendations | PairPurpose::Announcements
    ) || placement.campaign_id == 0
        || placement.campaign_revision == 0
        || placement.id == 0
        || placement.book_id == 0
        || placement.book_revision == 0
        || placement.thread_id == Some(0)
    {
        return Err(Denial::Invalid);
    }
    let forward =
        placement.source == placement.offer.from && placement.destination == placement.offer.to;
    let reverse =
        placement.source == placement.offer.to && placement.destination == placement.offer.from;
    if !(forward || reverse) {
        return Err(Denial::WrongScope);
    }
    let expected_key = PostKey {
        scope: placement.destination.scope,
        source: Source::Partnership {
            campaign_id: placement.campaign_id,
            placement_id: placement.id,
        },
        purpose: Purpose::Partnership,
        repost_id: None,
    };
    if placement.context.key != expected_key
        || placement.context.community_revision != placement.destination.revision
    {
        return Err(Denial::WrongScope);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceProof {
    pub placement: Placement,
    pub in_approved_source_selection: bool,
    pub public_current: bool,
    pub exact_card_current: bool,
    pub tracking_current: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    placement: Placement,
    card: CardPreview,
    html: String,
    template: autopost::Template,
    valid_until: u64,
}

impl Preview {
    pub fn placement(&self) -> Placement {
        self.placement
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn card(&self) -> &CardPreview {
        &self.card
    }

    fn same_payload(&self, other: &Self) -> bool {
        self.placement == other.placement
            && self.card == other.card
            && self.html == other.html
            && self.template == other.template
    }
}

/// One explicit placement per message. Multiple books can be separate
/// placements, each with its own immutable approval and F52 identity.
pub fn prepare(
    placement: Placement,
    pair: PairProof,
    policy: &autopost::Policy,
    card: &CardPreview,
    proof: SourceProof,
    now: u64,
) -> Result<Preview, Denial> {
    check(placement, pair, now)?;
    autopost::check_common_policy(policy, placement.context, now)?;
    if proof.placement != placement
        || policy.community.controller_id != placement.destination.controller
        || card.bot_id() != placement.destination.scope.bot_id
        || card.book_id() != placement.book_id
        || card.revision() != placement.book_revision
    {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !proof.in_approved_source_selection
        || !proof.public_current
        || !proof.exact_card_current
        || (placement.tracking.is_some() && !proof.tracking_current)
    {
        return Err(Denial::Unauthorized);
    }
    let heading = match placement.offer.purpose {
        PairPurpose::Recommendations => "Книжная рекомендация\n\n",
        PairPurpose::Announcements => "Совместный анонс\n\n",
        PairPurpose::Events => return Err(Denial::Invalid),
    };
    let limit = match card.mode() {
        CardMode::Text => TEXT_LIMIT,
        CardMode::Photo(_) => CAPTION_LIMIT,
    };
    if heading.encode_utf16().count() + card.visible_units() > limit {
        return Err(Denial::OverLimit);
    }
    Ok(Preview {
        placement,
        card: card.clone(),
        html: format!("{heading}{}", card.html()),
        template: policy.template,
        valid_until: proof.valid_until,
    })
}

/// Both approvals are current, separately scoped grants to the exact
/// immutable preview; same TOR account may manage both communities.
pub struct Approval<'a> {
    pub approved: &'a Preview,
    pub manager: Manager,
    pub not_withdrawn: bool,
}

pub struct Approvals<'a> {
    pub source: Approval<'a>,
    pub destination: Approval<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub placement: Placement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    pub request: Request,
    pub destination_controller: i64,
}

/// Explicit scheduled publications still use the F52 due/expiry fences.
/// Never recreate an existing logical placement after a revision change.
pub fn plan(
    fresh_preview: &Preview,
    pair: PairProof,
    policy: &autopost::Policy,
    approvals: Approvals<'_>,
    grant: &Authority<Request>,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<Intent, Denial> {
    let Approvals {
        source,
        destination,
    } = approvals;
    let placement = fresh_preview.placement;
    check(placement, pair, now)?;
    autopost::check_common_policy(policy, placement.context, now)?;
    if now >= fresh_preview.valid_until {
        return Err(Denial::Stale);
    }
    if !source.approved.same_payload(fresh_preview)
        || !destination.approved.same_payload(fresh_preview)
        || fresh_preview.template != policy.template
    {
        return Err(Denial::Changed);
    }
    if policy.community.controller_id != placement.destination.controller
        || !source.not_withdrawn
        || !destination.not_withdrawn
        || !source.manager.permits(placement.source, now)
        || !destination.manager.permits(placement.destination, now)
        || (placement.thread_id.is_some() && grant.channel_kind != ChatKind::Supergroup)
    {
        return Err(Denial::Unauthorized);
    }
    let request = Request { placement };
    autopost::check_authority(policy, request, placement.context, grant, now)?;
    if now < placement.context.window.due_at {
        return Err(Denial::Posting(autopost::Denial::NotDue));
    }
    autopost::check_enqueue_fence(placement.context, existing, now)?;
    Ok(Intent {
        request,
        destination_controller: placement.destination.controller,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    AwaitingApproval,
    Approved,
    Queued,
    InFlight,
    Published,
    Failed,
    Unknown,
    Cancelled,
    Deferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementOutcome {
    pub id: u64,
    pub key: PostKey,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub pending: usize,
    pub published: usize,
    pub failed: usize,
    pub unknown: usize,
    pub cancelled: usize,
}

/// Trusted current campaign ledger projection, never a global atomic result.
/// Missing rows are unknown, not cancellations or successes.
pub fn summarize(
    campaign_id: u64,
    expected: &[PostKey],
    rows: &[PlacementOutcome],
) -> Result<Summary, Denial> {
    if campaign_id == 0
        || expected.is_empty()
        || expected.len() > MAX_PLACEMENTS
        || rows.len() > expected.len()
    {
        return Err(Denial::Invalid);
    }
    let mut ids = BTreeSet::new();
    for key in expected {
        match key.source {
            Source::Partnership {
                campaign_id: id,
                placement_id,
            } if id == campaign_id
                && placement_id > 0
                && key.purpose == Purpose::Partnership
                && key.repost_id.is_none()
                && ids.insert(placement_id) => {}
            _ => return Err(Denial::Invalid),
        }
    }
    let mut seen = BTreeSet::new();
    let mut result = Summary {
        unknown: expected.len() - rows.len(),
        ..Summary::default()
    };
    for row in rows {
        if row.key.source
            != (Source::Partnership {
                campaign_id,
                placement_id: row.id,
            })
            || !expected.contains(&row.key)
        {
            return Err(Denial::WrongScope);
        }
        if !seen.insert(row.id) {
            return Err(Denial::Duplicate);
        }
        match row.outcome {
            Outcome::Published => result.published += 1,
            Outcome::Failed => result.failed += 1,
            Outcome::Unknown => result.unknown += 1,
            Outcome::Cancelled => result.cancelled += 1,
            _ => result.pending += 1,
        }
    }
    Ok(result)
}

/// Stable F52 context builder; TOR assigns IDs and resolves timezone.
pub fn context(
    destination: Scope,
    campaign_id: u64,
    placement_id: u64,
    trigger: Trigger,
    window: Window,
    revisions: [u64; 3],
) -> PostContext {
    PostContext {
        key: PostKey {
            scope: destination,
            source: Source::Partnership {
                campaign_id,
                placement_id,
            },
            purpose: Purpose::Partnership,
            repost_id: None,
        },
        trigger,
        window,
        community_revision: revisions[0],
        template_revision: revisions[1],
        schedule_revision: revisions[2],
    }
}
