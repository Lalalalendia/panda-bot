//! AUD-002: report projection over canonical Guard facts.
//! The Guard agent owns the ledger; no dependency on its in-progress branch.

use crate::{
    audience::{check_access, fresh, Access, Denial, Key, Observed, MAX_FACTS},
    conversion_report::Coverage,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeOutcome {
    Pending,
    Passed,
    Failed,
    TimedOut,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Pending,
    Confirmed,
    Rejected,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SanctionOutcome {
    Pending,
    Confirmed,
    Failed,
    Unknown,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptOutcome {
    Pending,
    Confirmed,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EventKind {
    Raid,
    Report,
    Case,
    Appeal,
    Warning,
    Violation,
    ExternalAdminAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Challenge {
        outcome: ChallengeOutcome,
        admission: Admission,
    },
    Sanction(SanctionOutcome),
    Attempt {
        intent_id: u64,
        outcome: AttemptOutcome,
    },
    Hit {
        incident_id: u64,
        reason_id: u64,
    },
    Event(EventKind),
}

/// Canonical fact ID is scoped to its kind by the adapter. Cohort rows
/// carry current outcome as of batch observation, not every transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub at: u64,
    pub fact: Fact,
}

pub struct Batch<'a> {
    pub key: Key,
    pub observed_at: u64,
    pub valid_until: u64,
    pub coverage: Coverage,
    pub canonical_ledger_verified: bool,
    pub rows: &'a [Row],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Challenges {
    pub started: u64,
    pub pending: u64,
    pub passed: u64,
    pub failed: u64,
    pub timed_out: u64,
    pub unknown: u64,
    pub admissions_confirmed: u64,
    pub admissions_rejected: u64,
    pub admissions_unknown: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sanctions {
    pub intents: u64,
    pub confirmed: u64,
    pub pending: u64,
    pub failed: u64,
    pub unknown: u64,
    pub revoked: u64,
    pub attempts: u64,
    pub attempts_confirmed: u64,
    pub attempts_failed: u64,
    pub attempts_unknown: u64,
    pub attempts_pending: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub challenges: Challenges,
    pub sanctions: Sanctions,
    pub distinct_hit_incidents: u64,
    pub reason_hits: BTreeMap<u64, u64>,
    pub events: BTreeMap<EventKind, u64>,
}

fn namespace(fact: Fact) -> (u8, Option<EventKind>) {
    match fact {
        Fact::Challenge { .. } => (1, None),
        Fact::Sanction(_) => (2, None),
        Fact::Attempt { .. } => (3, None),
        Fact::Hit { .. } => (4, None),
        Fact::Event(kind) => (5, Some(kind)),
    }
}

fn add_challenge(value: &mut Challenges, outcome: ChallengeOutcome, admission: Admission) {
    value.started += 1;
    match outcome {
        ChallengeOutcome::Pending => value.pending += 1,
        ChallengeOutcome::Passed => value.passed += 1,
        ChallengeOutcome::Failed => value.failed += 1,
        ChallengeOutcome::TimedOut => value.timed_out += 1,
        ChallengeOutcome::Unknown => value.unknown += 1,
    }
    match admission {
        Admission::Pending => {}
        Admission::Confirmed => value.admissions_confirmed += 1,
        Admission::Rejected => value.admissions_rejected += 1,
        Admission::Unknown => value.admissions_unknown += 1,
    }
}

fn add_sanction(value: &mut Sanctions, outcome: SanctionOutcome) {
    value.intents += 1;
    match outcome {
        SanctionOutcome::Pending => value.pending += 1,
        SanctionOutcome::Confirmed => value.confirmed += 1,
        SanctionOutcome::Failed => value.failed += 1,
        SanctionOutcome::Unknown => value.unknown += 1,
        SanctionOutcome::Revoked => value.revoked += 1,
    }
}

fn add_attempt(value: &mut Sanctions, outcome: AttemptOutcome) {
    value.attempts += 1;
    match outcome {
        AttemptOutcome::Pending => value.attempts_pending += 1,
        AttemptOutcome::Confirmed => value.attempts_confirmed += 1,
        AttemptOutcome::Failed => value.attempts_failed += 1,
        AttemptOutcome::Unknown => value.attempts_unknown += 1,
    }
}

/// Started/intended within the period, current outcomes at the watermark.
/// Attempts and other events use their own event time. Late confirmation
/// changes the cohort projection, not the number of started challenges.
/// No false-positive rate or prevented-damage inference.
pub fn build_report(
    key: Key,
    access: Access,
    batch: &Batch<'_>,
    now: u64,
) -> Result<Option<Observed<Report>>, Denial> {
    check_access(key, access, now)?;
    if batch.key != key {
        return Err(Denial::WrongScope);
    }
    if !fresh(batch.observed_at, batch.valid_until, now) || batch.observed_at < key.period.until {
        return Err(Denial::Stale);
    }
    if batch.rows.len() > MAX_FACTS {
        return Err(Denial::OverBudget);
    }
    if !batch.canonical_ledger_verified || batch.coverage == Coverage::Unavailable {
        return if batch.rows.is_empty() {
            Ok(None)
        } else {
            Err(Denial::Invalid)
        };
    }
    let mut unique = BTreeMap::new();
    for &row in batch.rows {
        if row.id == 0 || !key.period.contains(row.at) {
            return Err(Denial::Invalid);
        }
        if unique
            .insert((namespace(row.fact), row.id), row)
            .is_some_and(|old| old != row)
        {
            return Err(Denial::ConflictingFact);
        }
    }
    let mut report = Report::default();
    let mut hits = BTreeSet::new();
    for row in unique.into_values() {
        match row.fact {
            Fact::Challenge { outcome, admission } => {
                add_challenge(&mut report.challenges, outcome, admission);
            }
            Fact::Sanction(outcome) => add_sanction(&mut report.sanctions, outcome),
            Fact::Attempt { intent_id, outcome } => {
                if intent_id == 0 {
                    return Err(Denial::Invalid);
                }
                add_attempt(&mut report.sanctions, outcome);
            }
            Fact::Hit {
                incident_id,
                reason_id,
            } => {
                if incident_id == 0 || reason_id == 0 {
                    return Err(Denial::Invalid);
                }
                if hits.insert((incident_id, reason_id)) {
                    *report.reason_hits.entry(reason_id).or_default() += 1;
                }
            }
            Fact::Event(kind) => *report.events.entry(kind).or_default() += 1,
        }
    }
    report.distinct_hit_incidents = hits
        .iter()
        .map(|(incident, _)| *incident)
        .collect::<BTreeSet<_>>()
        .len() as u64;
    Ok(Some(Observed {
        value: report,
        coverage: batch.coverage,
    }))
}
