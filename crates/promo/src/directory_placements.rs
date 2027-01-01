//! DIR-002: contextual placements and revalidated TOR-to-Telegram destinations.
//! No private roster inference, sponsored ranking or independent conversion ledger.

use crate::{
    attribution::{resolve_campaign, CampaignId, ResolveProof, Target, TargetProof},
    audience::fresh,
    book_card::PublicOrigin,
    directory::{
        eligible, verified_batch, Batch, Card, Denial, QueryKey, Row, Taxonomy, MAX_PAGE, MAX_ROWS,
    },
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Directory,
    Community(u64),
    Book(u64),
    Translator(u64),
    Team(u64),
}

impl Subject {
    fn valid(self) -> bool {
        match self {
            Self::Directory => true,
            Self::Community(id) | Self::Book(id) | Self::Translator(id) | Self::Team(id) => id > 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageKey {
    pub directory: QueryKey,
    pub subject: Subject,
    pub subject_revision: u64,
    pub viewer_policy_revision: u64,
}

pub struct PageContext<'a> {
    pub key: PageKey,
    pub subject_public: bool,
    pub taxonomy: Taxonomy<'a>,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementKind {
    Explicit,
    Contextual,
}

/// One current, exact relation, not inferred from a selected book or roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    pub subject: Subject,
    pub subject_revision: u64,
    pub community_id: u64,
    pub community_revision: u64,
    pub relation_revision: u64,
    pub community_approved: bool,
    pub subject_editor_approved: bool,
    pub current: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Already evaluated current TOR exclusion/visibility policy for this page.
/// Unknown policy is not interpreted as eligible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub community_id: u64,
    pub viewer_eligible: bool,
    pub relation: Option<Relation>,
}

pub struct PlacementBatch<'a> {
    pub key: PageKey,
    pub candidates: &'a [Candidate],
    pub complete: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub card: Card,
    pub kind: PlacementKind,
}

fn matches_context(card: &Card, taxonomy: Taxonomy<'_>) -> usize {
    [
        (card.languages.as_slice(), taxonomy.languages),
        (card.genres.as_slice(), taxonomy.genres),
        (card.fandoms.as_slice(), taxonomy.fandoms),
        (card.themes.as_slice(), taxonomy.themes),
    ]
    .into_iter()
    .map(|(left, right)| left.iter().filter(|id| right.contains(id)).count())
    .sum()
}

fn check_page(key: PageKey, context: &PageContext<'_>, now: u64) -> Result<(), Denial> {
    if !key.directory.valid()
        || !key.subject.valid()
        || key.subject_revision == 0
        || key.viewer_policy_revision == 0
        || !context.taxonomy.valid()
    {
        return Err(Denial::Invalid);
    }
    if key != context.key {
        return Err(Denial::WrongScope);
    }
    if !context.subject_public {
        return Err(Denial::Unavailable);
    }
    if !fresh(context.observed_at, context.valid_until, now) {
        return Err(Denial::Stale);
    }
    Ok(())
}

pub fn recommendations(
    key: PageKey,
    context: &PageContext<'_>,
    directory: &Batch<'_>,
    placement: &PlacementBatch<'_>,
    limit: usize,
    now: u64,
) -> Result<Vec<Placement>, Denial> {
    check_page(key, context, now)?;
    if matches!(key.subject, Subject::Directory | Subject::Community(_)) {
        return Err(Denial::Invalid);
    }
    if placement.key != key {
        return Err(Denial::WrongScope);
    }
    if !fresh(placement.observed_at, placement.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !placement.complete || placement.candidates.len() > MAX_ROWS {
        return Err(Denial::Incomplete);
    }
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(Denial::Invalid);
    }
    let mut candidates = BTreeMap::new();
    for candidate in placement.candidates {
        if candidate.community_id == 0
            || candidates
                .insert(candidate.community_id, candidate)
                .is_some()
        {
            return Err(Denial::ConflictingFact);
        }
    }
    let mut values = Vec::new();
    for value in verified_batch(key.directory, directory, now)? {
        let Some(candidate) = candidates.get(&value.card.id) else {
            continue;
        };
        if !candidate.viewer_eligible {
            continue;
        }
        let explicit = candidate.relation.is_some_and(|relation| {
            relation.subject == key.subject
                && relation.subject_revision == key.subject_revision
                && relation.community_id == value.card.id
                && relation.community_revision == value.community_revision
                && relation.relation_revision > 0
                && relation.community_approved
                && relation.subject_editor_approved
                && relation.current
                && fresh(relation.observed_at, relation.valid_until, now)
        });
        let matches = matches_context(&value.card, context.taxonomy);
        if !explicit && matches == 0 {
            continue;
        }
        values.push((
            !explicit,
            std::cmp::Reverse(matches),
            value.card.id,
            Placement {
                card: value.card,
                kind: if explicit {
                    PlacementKind::Explicit
                } else {
                    PlacementKind::Contextual
                },
            },
        ));
    }
    values.sort_by_key(|(contextual, score, id, _)| (*contextual, *score, *id));
    Ok(values
        .into_iter()
        .take(limit)
        .map(|(_, _, _, value)| value)
        .collect())
}

/// Trusted current placement proof. The public route must resolve an opaque
/// F51 campaign ID, then obtain this proof from TOR, not from query fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    pub campaign_id: CampaignId,
    pub community_id: u64,
    pub community_revision: u64,
    pub metadata_revision: u64,
    pub placement_id: u64,
    pub page: PageKey,
    pub placement_current: bool,
    pub viewer_eligible: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// No click count is generated here. F54 consumes eligible observations in
/// TOR after current placement and destination checks. No account required
/// for a public visitor and no caller-provided arbitrary return URL.
pub fn resolve_transition(
    origin: &PublicOrigin,
    context: &PageContext<'_>,
    row: &Row<'_>,
    transition: Transition,
    campaign: ResolveProof,
    now: u64,
) -> Result<String, Denial> {
    check_page(transition.page, context, now)?;
    if !transition.placement_current || !transition.viewer_eligible {
        return Err(Denial::Unavailable);
    }
    if !fresh(transition.observed_at, transition.valid_until, now) {
        return Err(Denial::Stale);
    }
    let value = eligible(row, now)?.ok_or(Denial::Unavailable)?;
    if transition.placement_id == 0
        || matches!(transition.page.subject, Subject::Community(id) if id != value.card.id)
        || transition.community_id != value.card.id
        || transition.community_revision != value.community_revision
        || transition.metadata_revision != value.metadata_revision
        || transition.page.directory.environment != value.scope.environment
        || campaign.campaign.id != transition.campaign_id
        || campaign.campaign.source != value.scope
        || campaign.campaign.owner_id != row.entry.snapshot.controller_id
        || campaign.campaign.placement_id != transition.placement_id
        || campaign.campaign.target != Target::Telegram(value.scope)
    {
        return Err(Denial::WrongScope);
    }
    let target = TargetProof {
        target: Target::Telegram(value.scope),
        public_verified: true,
        approved: true,
        username: Some(value.username),
        observed_at: row.proof.observed_at,
        valid_until: row.proof.valid_until,
    };
    resolve_campaign(origin, transition.campaign_id, campaign, &target, now)
        .map_err(|_| Denial::Unavailable)
}
