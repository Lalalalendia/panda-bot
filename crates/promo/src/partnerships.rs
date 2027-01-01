//! PART-001: opt-in partner discovery and revision-bound invitation proposals.
//! TOR owns identity, durable state, block/rate history and atomic writes.

use crate::{
    audience::{fresh, valid_scope, Period},
    community::Scope,
    directory::{eligible, Card, Row, MAX_PAGE, MAX_ROWS},
    overlap::{self, ResultView},
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Party {
    pub id: u64,
    pub scope: Scope,
    pub controller: i64,
    pub revision: u64,
}

impl Party {
    pub(crate) fn valid(self) -> bool {
        self.id > 0 && valid_scope(self.scope) && self.controller > 0 && self.revision > 0
    }

    pub(crate) fn distinct(self, other: Self) -> bool {
        self.id != other.id
            && self.scope.chat_id != other.scope.chat_id
            && self.scope.environment == other.scope.environment
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Current {
    pub party: Party,
    pub current_registry: bool,
    pub partnerships_enabled: bool,
    pub receive_offers: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

impl Current {
    pub(crate) fn valid(self, now: u64) -> bool {
        self.party.valid()
            && self.current_registry
            && self.partnerships_enabled
            && fresh(self.observed_at, self.valid_until, now)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manager {
    pub party: Party,
    pub actor_id: i64,
    pub authorized: bool,
    pub confirmed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

impl Manager {
    pub(crate) fn permits(self, party: Party, now: u64) -> bool {
        self.party == party
            && self.actor_id > 0
            && self.authorized
            && self.confirmed
            && fresh(self.observed_at, self.valid_until, now)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    Stale,
    Blocked,
    RateLimited,
    Duplicate,
    WrongPhase,
    Expired,
    Changed,
    OverBudget,
    Directory(crate::directory::Denial),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryKey {
    pub source: Party,
    pub period: Period,
    pub definition_revision: u64,
    pub policy_revision: u64,
    pub query_id: u64,
}

pub struct Comparison<'a> {
    pub key: overlap::Key,
    pub access: overlap::Access,
    pub left: &'a overlap::Batch<'a>,
    pub right: &'a overlap::Batch<'a>,
}

pub struct Candidate<'a> {
    pub row: &'a Row<'a>,
    pub current: Current,
    pub blocked_either_way: bool,
    pub overlap: Option<Comparison<'a>>,
}

pub struct Discovery<'a> {
    pub key: DiscoveryKey,
    pub source_row: &'a Row<'a>,
    pub current: Current,
    pub manager: Manager,
    pub complete: bool,
    pub candidates: &'a [Candidate<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matches {
    pub languages: usize,
    pub genres: usize,
    pub fandoms: usize,
    pub themes: usize,
    pub books: usize,
}

impl Matches {
    fn total(self) -> usize {
        self.languages + self.genres + self.fandoms + self.themes + self.books
    }
}

fn common(a: &[u64], b: &[u64]) -> usize {
    a.iter().filter(|id| b.contains(id)).count()
}

fn similarity(a: &Card, b: &Card) -> Matches {
    Matches {
        languages: common(&a.languages, &b.languages),
        genres: common(&a.genres, &b.genres),
        fandoms: common(&a.fandoms, &b.fandoms),
        themes: common(&a.themes, &b.themes),
        books: a
            .books
            .iter()
            .filter(|book| b.books.iter().any(|other| other.id == book.id))
            .count(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub card: Card,
    pub matches: Matches,
    /// Only observed additional audience, never promised acquisition.
    pub overlap: ResultView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryResult {
    /// Comparable, releasable observations; lower Jaccard first.
    pub measured: Vec<Match>,
    /// Separate thematic list, not ranked as zero overlap.
    pub thematic: Vec<Match>,
}

fn card_for(row: &Row<'_>, party: Party, now: u64) -> Result<Option<Card>, Denial> {
    if row.entry.id != party.id
        || row.entry.snapshot.scope != party.scope
        || row.entry.snapshot.controller_id != party.controller
        || row.entry.snapshot.revision != party.revision
    {
        return Err(Denial::WrongScope);
    }
    eligible(row, now)
        .map(|value| value.map(|item| item.card))
        .map_err(Denial::Directory)
}

fn comparison(
    key: DiscoveryKey,
    target: Party,
    actor: i64,
    data: &Comparison<'_>,
    now: u64,
) -> ResultView {
    let c = data.key;
    if c.environment != key.source.scope.environment
        || c.left != overlap::Entity::Community(key.source.scope)
        || c.right != overlap::Entity::Community(target.scope)
        || c.period != key.period
        || c.definition_revision != key.definition_revision
        || c.policy_revision != key.policy_revision
        || data.access.actor_id != actor
    {
        return ResultView::Unavailable;
    }
    overlap::compare(c, data.access, data.left, data.right, now).unwrap_or(ResultView::Unavailable)
}

/// The directory projection excludes hidden communities. Discovery and offers
/// require a separate opt-in; enabling directory or analytics never enables them.
pub fn discover(input: &Discovery<'_>, limit: usize, now: u64) -> Result<DiscoveryResult, Denial> {
    let key = input.key;
    if !key.period.valid(now)
        || key.definition_revision == 0
        || key.policy_revision == 0
        || key.query_id == 0
        || !(1..=MAX_PAGE).contains(&limit)
    {
        return Err(Denial::Invalid);
    }
    if !input.complete || input.candidates.len() > MAX_ROWS {
        return Err(Denial::OverBudget);
    }
    if input.current.party != key.source
        || !input.current.valid(now)
        || !input.manager.permits(key.source, now)
    {
        return Err(Denial::Unauthorized);
    }
    let source = card_for(input.source_row, key.source, now)?.ok_or(Denial::Unauthorized)?;
    let mut ids = BTreeSet::new();
    let mut chats = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut measured = Vec::new();
    let mut thematic = Vec::new();
    for candidate in input.candidates {
        let target = candidate.current.party;
        if !ids.insert(target.id) || !chats.insert(target.scope.chat_id) {
            return Err(Denial::Duplicate);
        }
        if !key.source.distinct(target)
            || !candidate.current.valid(now)
            || !candidate.current.receive_offers
            || candidate.blocked_either_way
        {
            continue;
        }
        let Some(card) = card_for(candidate.row, target, now)? else {
            continue;
        };
        if source.username == card.username || !names.insert(card.username.clone()) {
            return Err(Denial::Duplicate);
        }
        let matches = similarity(&source, &card);
        // A shared language alone is not a thematic match.
        if matches.genres + matches.fandoms + matches.themes + matches.books == 0 {
            continue;
        }
        let observed = candidate
            .overlap
            .as_ref()
            .map_or(ResultView::Unavailable, |data| {
                comparison(key, target, input.manager.actor_id, data, now)
            });
        let value = Match {
            card,
            matches,
            overlap: observed,
        };
        if matches!(observed, ResultView::Observed(_)) {
            measured.push(value);
        } else {
            thematic.push(value);
        }
    }
    measured.sort_by(|a, b| {
        let (ResultView::Observed(x), ResultView::Observed(y)) = (a.overlap, b.overlap) else {
            return a.card.id.cmp(&b.card.id);
        };
        (u128::from(x.jaccard.numerator) * u128::from(y.jaccard.denominator))
            .cmp(&(u128::from(y.jaccard.numerator) * u128::from(x.jaccard.denominator)))
            .then_with(|| y.right_only.cmp(&x.right_only))
            .then_with(|| b.matches.total().cmp(&a.matches.total()))
            .then_with(|| a.card.id.cmp(&b.card.id))
    });
    thematic.sort_by_key(|value| (std::cmp::Reverse(value.matches.total()), value.card.id));
    measured.truncate(limit);
    thematic.truncate(limit);
    Ok(DiscoveryResult { measured, thematic })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Recommendations,
    Events,
    Announcements,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Proposed,
    Accepted,
    Declined,
    Withdrawn,
    Expired,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub id: u64,
    pub revision: u64,
    pub from: Party,
    pub to: Party,
    pub purpose: Purpose,
    pub created_at: u64,
    pub expires_at: u64,
    pub status: Status,
}

impl Offer {
    pub fn effective_status(self, now: u64) -> Status {
        if self.status == Status::Proposed && now >= self.expires_at {
            Status::Expired
        } else {
            self.status
        }
    }

    fn valid(self) -> bool {
        self.id > 0
            && self.revision > 0
            && self.from.valid()
            && self.to.valid()
            && self.from.distinct(self.to)
            && self.created_at < self.expires_at
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairProof {
    pub offer: Offer,
    pub from: Current,
    pub to: Current,
    pub blocked_either_way: bool,
}

impl PairProof {
    fn check(self, offer: Offer, now: u64) -> Result<(), Denial> {
        if !offer.valid() || offer.created_at > now {
            return Err(Denial::Invalid);
        }
        if self.offer != offer || self.from.party != offer.from || self.to.party != offer.to {
            return Err(Denial::WrongScope);
        }
        if self.blocked_either_way {
            return Err(Denial::Blocked);
        }
        if !self.from.valid(now) || !self.to.valid(now) {
            return Err(Denial::Stale);
        }
        Ok(())
    }
}

/// A verified accepted offer is not an approval to publish anything.
pub fn authorize_pair(offer: Offer, proof: PairProof, now: u64) -> Result<(), Denial> {
    proof.check(offer, now)?;
    if offer.status != Status::Accepted {
        return Err(Denial::WrongPhase);
    }
    Ok(())
}

pub fn propose(
    offer: Offer,
    proof: PairProof,
    manager: Manager,
    pair_available: bool,
    rate_reserved: bool,
    now: u64,
) -> Result<Offer, Denial> {
    proof.check(offer, now)?;
    if offer.status != Status::Proposed || offer.revision != 1 || now >= offer.expires_at {
        return Err(Denial::Invalid);
    }
    if !manager.permits(offer.from, now) || !proof.to.receive_offers {
        return Err(Denial::Unauthorized);
    }
    if !pair_available {
        return Err(Denial::Duplicate);
    }
    if !rate_reserved {
        return Err(Denial::RateLimited);
    }
    Ok(offer)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Accept,
    Decline,
    Withdraw,
    Block,
}

/// Compare exact stored offer and revision transactionally. Withdrawal/block
/// need only the withdrawing side's current grant, not the other side's consent.
pub fn decide(
    offer: Offer,
    expected: Offer,
    proof: PairProof,
    manager: Manager,
    decision: Decision,
    now: u64,
) -> Result<Offer, Denial> {
    if offer != expected || proof.offer != offer {
        return Err(Denial::Changed);
    }
    if !offer.valid() || offer.created_at > now {
        return Err(Denial::Invalid);
    }
    let from = manager.permits(offer.from, now)
        && proof.from.party == offer.from
        && proof.from.current_registry
        && fresh(proof.from.observed_at, proof.from.valid_until, now);
    let to = manager.permits(offer.to, now)
        && proof.to.party == offer.to
        && proof.to.current_registry
        && fresh(proof.to.observed_at, proof.to.valid_until, now);
    if !from && !to {
        return Err(Denial::Unauthorized);
    }
    let status = offer.effective_status(now);
    let next = match decision {
        Decision::Accept if to && status == Status::Proposed => {
            proof.check(offer, now)?;
            if !proof.to.receive_offers {
                return Err(Denial::Unauthorized);
            }
            Status::Accepted
        }
        Decision::Decline if to && status == Status::Proposed => Status::Declined,
        Decision::Withdraw
            if (from && status == Status::Proposed) || status == Status::Accepted =>
        {
            Status::Withdrawn
        }
        Decision::Block if status != Status::Blocked => Status::Blocked,
        _ if status == Status::Expired => return Err(Denial::Expired),
        _ => return Err(Denial::WrongPhase),
    };
    Ok(Offer {
        revision: offer.revision.checked_add(1).ok_or(Denial::Invalid)?,
        status: next,
        ..offer
    })
}
