//! F54: bounded report over canonical, permission-scoped TOR event facts.
//! No tracking collection, identity stitching, sponsorship or finance writes.

use crate::{
    attribution::{Campaign, Direction},
    community::Scope,
};
use std::collections::BTreeMap;

pub const MAX_EVENTS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportKey {
    pub campaign: Campaign,
    pub from: u64,
    pub until: u64,
    pub policy_revision: u64,
    /// Trusted immutable query/generation identity for privacy accounting.
    pub query_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub key: ReportKey,
    pub actor_id: i64,
    pub owner_id: i64,
    pub source: Scope,
    pub authorized: bool,
    pub policy_approved: bool,
    /// Includes history-aware differencing checks in the TOR privacy gate.
    pub release_approved: bool,
    pub minimum_subjects: u64,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    Landing,
    Registration,
    Outbound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    Unavailable,
    Partial,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricProof {
    pub metric: Metric,
    pub coverage: Coverage,
    pub adapter_verified: bool,
    /// Count of distinct eligible subjects from the approved TOR privacy
    /// projection; never inferred from event counts or returned to the user.
    pub distinct_subjects: Option<u64>,
}

/// Canonical event identity, not a reader/user identity. Conversion source
/// must have been chosen exclusively in the authoritative TOR ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub id: u128,
    pub metric: Metric,
    pub campaign: Campaign,
    pub occurred_at: u64,
    pub canonical: bool,
    pub confirmed: bool,
    pub consent_current: bool,
    pub bot_or_preview: bool,
    pub exclusive_source: bool,
    pub new_committed_signup: bool,
}

pub struct Batch<'a> {
    pub key: ReportKey,
    pub observed_at: u64,
    pub valid_until: u64,
    pub metrics: &'a [MetricProof],
    pub events: &'a [Event],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    Unavailable,
    Suppressed,
    Observed { events: u64, coverage: Coverage },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub landings: Count,
    pub registrations: Count,
    pub outbound: Count,
    pub reading_starts: Count,
    pub reading_completions: Count,
    pub purchases: Count,
    pub joins: Count,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    Stale,
    PrivacyBlocked,
    Incomplete,
    ConflictingEvent,
}

fn metric_allowed(direction: Direction, metric: Metric) -> bool {
    matches!(
        (direction, metric),
        (Direction::IntoTor, Metric::Landing | Metric::Registration)
            | (Direction::OutToTelegram, Metric::Outbound)
    )
}

fn count(
    metric: Metric,
    evidence: &BTreeMap<Metric, MetricProof>,
    events: &BTreeMap<(Metric, u128), Event>,
    minimum: u64,
) -> Result<Count, Denial> {
    let Some(proof) = evidence.get(&metric) else {
        return Ok(Count::Unavailable);
    };
    if !proof.adapter_verified || proof.coverage == Coverage::Unavailable {
        return Ok(Count::Unavailable);
    }
    let count = events
        .values()
        .filter(|event| {
            event.metric == metric
                && event.canonical
                && event.confirmed
                && event.consent_current
                && !event.bot_or_preview
                && event.exclusive_source
                && (metric != Metric::Registration || event.new_committed_signup)
        })
        .count() as u64;
    let Some(subjects) = proof.distinct_subjects else {
        return Ok(Count::Suppressed);
    };
    if subjects > count {
        return Err(Denial::Invalid);
    }
    if subjects < minimum {
        return Ok(Count::Suppressed);
    }
    Ok(Count::Observed {
        events: count,
        coverage: proof.coverage,
    })
}

/// No conversion rate or unique audience is inferred from period counts.
/// Unsupported or unverified read/purchase/join adapters remain unavailable.
/// Exact duplicate events are idempotent; conflicting facts fail closed.
pub fn build_report(
    key: ReportKey,
    access: Access,
    batch: &Batch<'_>,
    now: u64,
) -> Result<Report, Denial> {
    let campaign = key.campaign;
    if key.from >= key.until
        || key.until > now
        || key.policy_revision == 0
        || key.query_id == 0
        || campaign.owner_id <= 0
        || campaign.revision == 0
        || campaign.placement_id == 0
        || campaign.source.environment == 0
        || campaign.source.bot_id <= 0
        || campaign.source.chat_id >= 0
    {
        return Err(Denial::Invalid);
    }
    if key != access.key || key != batch.key || access.source != campaign.source {
        return Err(Denial::WrongScope);
    }
    if access.owner_id != campaign.owner_id || access.actor_id <= 0 || !access.authorized {
        return Err(Denial::Unauthorized);
    }
    if access.observed_at > now
        || now >= access.valid_until
        || batch.observed_at > now
        || now >= batch.valid_until
    {
        return Err(Denial::Stale);
    }
    if !access.policy_approved || !access.release_approved || access.minimum_subjects < 2 {
        return Err(Denial::PrivacyBlocked);
    }
    if batch.events.len() > MAX_EVENTS || batch.metrics.len() > 3 {
        return Err(Denial::Incomplete);
    }

    let direction = campaign.target.direction();
    let mut evidence = BTreeMap::new();
    for &proof in batch.metrics {
        if !metric_allowed(direction, proof.metric)
            || evidence.insert(proof.metric, proof).is_some()
        {
            return Err(Denial::Invalid);
        }
    }
    let mut events = BTreeMap::new();
    for &event in batch.events {
        if event.campaign != campaign {
            return Err(Denial::WrongScope);
        }
        if event.id == 0
            || event.occurred_at < key.from
            || event.occurred_at >= key.until
            || !metric_allowed(direction, event.metric)
            || !evidence.get(&event.metric).is_some_and(|proof| {
                proof.adapter_verified && proof.coverage != Coverage::Unavailable
            })
        {
            return Err(Denial::Invalid);
        }
        let event_key = (event.metric, event.id);
        if events.get(&event_key).is_some_and(|old| *old != event) {
            return Err(Denial::ConflictingEvent);
        }
        events.insert(event_key, event);
    }
    Ok(Report {
        landings: count(Metric::Landing, &evidence, &events, access.minimum_subjects)?,
        registrations: count(
            Metric::Registration,
            &evidence,
            &events,
            access.minimum_subjects,
        )?,
        outbound: count(
            Metric::Outbound,
            &evidence,
            &events,
            access.minimum_subjects,
        )?,
        reading_starts: Count::Unavailable,
        reading_completions: Count::Unavailable,
        purchases: Count::Unavailable,
        joins: Count::Unavailable,
    })
}
