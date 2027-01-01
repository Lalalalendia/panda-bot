//! AUD-003: exact aggregate comparison of mutually authorized observations.
//! No subject IDs in results, global identity graph, or Telegram probing.

use crate::{
    audience::{fresh, valid_scope, Denial, Period, MAX_FACTS},
    community::Scope,
    conversion_report::Coverage,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    Community(Scope),
    Book(u64),
    Translator(u64),
    Team(u64),
    Genre(u64),
    Tor,
}

impl Entity {
    fn valid(self, environment: u64) -> bool {
        match self {
            Self::Community(scope) => valid_scope(scope) && scope.environment == environment,
            Self::Book(id) | Self::Translator(id) | Self::Team(id) | Self::Genre(id) => id > 0,
            Self::Tor => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub environment: u64,
    pub left: Entity,
    pub right: Entity,
    pub period: Period,
    /// Exact common definition and policy, not a population-wide estimate.
    pub definition_revision: u64,
    pub policy_revision: u64,
    /// Comparison-specific pseudonym namespace, not a global person key.
    pub comparison_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub key: Key,
    pub actor_id: i64,
    pub authorized: bool,
    pub left_opt_in: bool,
    pub right_opt_in: bool,
    pub consent_policy_approved: bool,
    pub security_privacy_reviewed: bool,
    pub history_aware_release: bool,
    pub minimum_cell: u64,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Transient comparison-local pseudonym. No Debug/serialization or public
/// constructor from a Telegram ID; adapter supplies already keyed values.
#[derive(Clone, Copy)]
pub struct Observation {
    pub pseudonym: [u8; 16],
    pub consent_current: bool,
    pub verified_link_if_required: bool,
}

pub struct Batch<'a> {
    pub key: Key,
    pub entity: Entity,
    pub coverage: Coverage,
    pub definition_compatible: bool,
    pub observed_at: u64,
    pub valid_until: u64,
    pub subjects: &'a [Observation],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Aggregate {
    pub left_observed: u64,
    pub right_observed: u64,
    pub intersection: u64,
    pub left_only: u64,
    pub right_only: u64,
    pub jaccard: Fraction,
    pub left_overlap: Fraction,
    pub right_overlap: Fraction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultView {
    Unavailable,
    Suppressed,
    Observed(Aggregate),
}

fn set(rows: &[Observation], excluded: &BTreeSet<[u8; 16]>) -> Result<BTreeSet<[u8; 16]>, Denial> {
    let mut eligible = BTreeSet::new();
    for row in rows {
        if row.pseudonym == [0; 16] {
            return Err(Denial::Invalid);
        }
        if !excluded.contains(&row.pseudonym) {
            eligible.insert(row.pseudonym);
        }
    }
    Ok(eligible)
}

/// All three disjoint cells must pass the threshold; otherwise release
/// nothing, including denominators. TOR must additionally enforce fixed
/// windows and history-aware differencing controls transactionally.
pub fn compare(
    key: Key,
    access: Access,
    left: &Batch<'_>,
    right: &Batch<'_>,
    now: u64,
) -> Result<ResultView, Denial> {
    if key.environment == 0
        || key.left == key.right
        || !key.left.valid(key.environment)
        || !key.right.valid(key.environment)
        || !key.period.valid(now)
        || key.definition_revision == 0
        || key.policy_revision == 0
        || key.comparison_id == 0
    {
        return Err(Denial::Invalid);
    }
    if access.key != key
        || left.key != key
        || right.key != key
        || left.entity != key.left
        || right.entity != key.right
    {
        return Err(Denial::WrongScope);
    }
    if access.actor_id <= 0 || !access.authorized {
        return Err(Denial::Unauthorized);
    }
    if !access.left_opt_in
        || !access.right_opt_in
        || !access.consent_policy_approved
        || !access.security_privacy_reviewed
        || !access.history_aware_release
        || access.minimum_cell < 2
    {
        return Err(Denial::PrivacyBlocked);
    }
    if !fresh(access.observed_at, access.valid_until, now)
        || !fresh(left.observed_at, left.valid_until, now)
        || !fresh(right.observed_at, right.valid_until, now)
        || left.observed_at != right.observed_at
        || left.observed_at < key.period.until
    {
        return Err(Denial::Stale);
    }
    if left.subjects.len() > MAX_FACTS || right.subjects.len() > MAX_FACTS {
        return Err(Denial::OverBudget);
    }
    if left.coverage != Coverage::Complete
        || right.coverage != Coverage::Complete
        || !left.definition_compatible
        || !right.definition_compatible
    {
        return Ok(ResultView::Unavailable);
    }
    // A withdrawn or unverified comparison subject cannot leak into a
    // side-only cell through an otherwise valid observation on the other side.
    let excluded: BTreeSet<_> = left
        .subjects
        .iter()
        .chain(right.subjects)
        .filter(|row| !row.consent_current || !row.verified_link_if_required)
        .map(|row| row.pseudonym)
        .collect();
    let a = set(left.subjects, &excluded)?;
    let b = set(right.subjects, &excluded)?;
    let common = a.intersection(&b).count() as u64;
    let left_observed = a.len() as u64;
    let right_observed = b.len() as u64;
    let left_only = left_observed - common;
    let right_only = right_observed - common;
    if [common, left_only, right_only]
        .into_iter()
        .any(|cell| cell < access.minimum_cell)
    {
        return Ok(ResultView::Suppressed);
    }
    Ok(ResultView::Observed(Aggregate {
        left_observed,
        right_observed,
        intersection: common,
        left_only,
        right_only,
        jaccard: Fraction {
            numerator: common,
            denominator: left_only + common + right_only,
        },
        left_overlap: Fraction {
            numerator: common,
            denominator: left_observed,
        },
        right_overlap: Fraction {
            numerator: common,
            denominator: right_observed,
        },
    }))
}
