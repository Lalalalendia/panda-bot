//! CORE-007. Bounded policy for canonical cleanup; never deletes an active
//! or uncertain attempt, replay fence, post history or anonymous aggregate.
use crate::delivery::Endpoint;
use std::{collections::BTreeSet, num::NonZeroU64};

pub const BATCH_LIMIT: usize = 64;
const DAY: u64 = 86_400;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    SuccessfulDelivery,
    Technical,
    DeliveryError,
    AdministrativeAudit,
    Incident,
    PostHistory,
    AnonymousAggregate,
    RawMembership,
}

impl Class {
    pub fn minimum_age(self) -> Option<u64> {
        match self {
            Self::SuccessfulDelivery | Self::Technical => Some(30 * DAY),
            Self::DeliveryError => Some(90 * DAY),
            Self::AdministrativeAudit | Self::Incident => Some(365 * DAY),
            Self::PostHistory | Self::AnonymousAggregate | Self::RawMembership => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Active,
    Unknown,
    Terminal,
}

/// Metadata only; a candidate is not authority to delete. None in expires_at
/// remains protected, including raw membership whose policy is undecided.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub endpoint: Endpoint,
    pub id: NonZeroU64,
    pub revision: NonZeroU64,
    pub class: Class,
    pub state: State,
    pub created_at: u64,
    pub expires_at: Option<u64>,
    pub replay_fenced: bool,
    pub aggregates_preserved: bool,
}

impl Candidate {
    fn due(self, now: u64) -> bool {
        let Some(age) = self.class.minimum_age() else {
            return false;
        };
        let Some(expiry) = self.expires_at else {
            return false;
        };
        self.state == State::Terminal
            && self.created_at > 0
            && self
                .created_at
                .checked_add(age)
                .is_some_and(|minimum| expiry >= minimum)
            && expiry <= now
            && self.replay_fenced
            && self.aggregates_preserved
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Mismatch,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purge {
    Removed,
    Changed,
    Protected,
}

pub trait Store {
    /// Canonical bounded due index, ordered by expiry/id, exact endpoint.
    /// No raw payload. The adapter may return protected rows for diagnostics.
    fn due(&mut self, endpoint: Endpoint, now: u64, limit: usize) -> Result<Vec<Candidate>, Error>;

    /// Atomically lock and recheck the complete candidate and live retention
    /// policy; preserve immutable dedup fence and aggregates before deletion.
    /// A concurrent change/active/unknown row must return Changed/Protected.
    /// Uncertain commits require a fresh scan, never a blind destructive retry.
    fn purge_if_due(&mut self, expected: Candidate, now: u64) -> Result<Purge, Error>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub scanned: usize,
    pub removed: usize,
    pub changed: usize,
    pub protected: usize,
    pub oldest_eligible_lag_seconds: u64,
    pub batch_full: bool,
}

/// One bounded pass. Validate the entire returned page before any deletion.
/// Prior successful deletions are not rolled back if a later call fails.
/// Caller must reread canonical state after any unavailable result.
pub fn sweep(endpoint: Endpoint, now: u64, store: &mut impl Store) -> Result<Report, Error> {
    if !crate::inbox::valid_endpoint(endpoint) || now == 0 {
        return Err(Error::Invalid);
    }
    let candidates = store.due(endpoint, now, BATCH_LIMIT)?;
    let mut ids = BTreeSet::new();
    if candidates.len() > BATCH_LIMIT
        || candidates
            .iter()
            .any(|row| row.endpoint != endpoint || !ids.insert(row.id))
    {
        return Err(Error::Mismatch);
    }
    let mut report = Report {
        scanned: candidates.len(),
        batch_full: candidates.len() == BATCH_LIMIT,
        ..Report::default()
    };
    for row in candidates {
        if !row.due(now) {
            report.protected += 1;
            continue;
        }
        let lag = now - row.expires_at.ok_or(Error::Mismatch)?;
        report.oldest_eligible_lag_seconds = report.oldest_eligible_lag_seconds.max(lag);
        match store.purge_if_due(row, now)? {
            Purge::Removed => report.removed += 1,
            Purge::Changed => report.changed += 1,
            Purge::Protected => report.protected += 1,
        }
    }
    Ok(report)
}
