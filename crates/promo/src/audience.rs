//! AUD-001: observed activity, membership snapshots and retention cohorts.
//! Transient scoped facts only. No raw message content or identity export.

use crate::{community::Scope, conversion_report::Coverage};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_FACTS: usize = 8192;
pub const RETENTION_DAYS: [u64; 3] = [1, 7, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub from: u64,
    pub until: u64,
}

impl Period {
    pub(crate) fn valid(self, now: u64) -> bool {
        self.from < self.until && self.until <= now
    }

    pub(crate) fn contains(self, at: u64) -> bool {
        self.from <= at && at < self.until
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub scope: Scope,
    pub period: Period,
    pub community_revision: u64,
    pub observation_epoch: u64,
    pub query_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub key: Key,
    pub actor_id: i64,
    pub authorized: bool,
    pub policy_approved: bool,
    pub privacy_release: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    PrivacyBlocked,
    Stale,
    OverBudget,
    ConflictingFact,
}

pub(crate) fn valid_scope(scope: Scope) -> bool {
    scope.environment > 0 && scope.bot_id > 0 && scope.chat_id < 0
}

pub(crate) fn fresh(observed_at: u64, valid_until: u64, now: u64) -> bool {
    observed_at <= now && now < valid_until
}

pub(crate) fn check_access(key: Key, access: Access, now: u64) -> Result<(), Denial> {
    if !valid_scope(key.scope)
        || !key.period.valid(now)
        || key.community_revision == 0
        || key.observation_epoch == 0
        || key.query_id == 0
    {
        return Err(Denial::Invalid);
    }
    if key != access.key {
        return Err(Denial::WrongScope);
    }
    if access.actor_id <= 0 || !access.authorized {
        return Err(Denial::Unauthorized);
    }
    if !access.policy_approved || !access.privacy_release {
        return Err(Denial::PrivacyBlocked);
    }
    if !fresh(access.observed_at, access.valid_until, now) {
        return Err(Denial::Stale);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub at: u64,
    pub members: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MembershipKind {
    Joined,
    Left,
}

/// Episode identity allocated by the canonical membership ledger.
/// Rejoining is a new episode; it does not imply a new distinct person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Membership {
    pub episode: u64,
    pub at: u64,
    pub kind: MembershipKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MessageKind {
    Original,
    Edit(u64),
}

/// Opaque, period-scoped subject reference, never a public user identifier.
/// Deliberately no Debug implementation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Human(u128),
    Bot,
    Service,
    Anonymous,
    Channel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub id: u64,
    pub at: u64,
    pub kind: MessageKind,
    pub actor: Actor,
    /// Local hour resolved by trusted TOR timezone rules for this event.
    pub local_hour: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionState {
    Retained,
    Departed,
    Unknown,
}

/// One observation per join episode and horizon. Retained means continuous
/// membership through the horizon; a later rejoin starts another episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionFact {
    pub episode: u64,
    pub days: u64,
    pub state: RetentionState,
}

pub struct Batch<'a> {
    pub key: Key,
    pub observed_at: u64,
    pub valid_until: u64,
    pub membership_coverage: Coverage,
    pub message_coverage: Coverage,
    pub retention_coverage: Coverage,
    pub start: Option<Snapshot>,
    pub end: Option<Snapshot>,
    pub membership: &'a [Membership],
    pub messages: &'a [Message],
    pub retention: &'a [RetentionFact],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observed<T> {
    pub value: T,
    pub coverage: Coverage,
}

fn observed<T>(value: T, coverage: Coverage) -> Option<Observed<T>> {
    (coverage != Coverage::Unavailable).then_some(Observed { value, coverage })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flow {
    pub joins: u64,
    pub leaves: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Activity {
    pub human_messages: u64,
    pub bot_messages: u64,
    pub service_messages: u64,
    pub anonymous_messages: u64,
    pub channel_messages: u64,
    pub edits: u64,
    pub distinct_active: u64,
    pub human_messages_by_hour: [u64; 24],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cohort {
    pub retained: u64,
    pub departed: u64,
    pub unknown: u64,
    pub immature: u64,
}

impl Cohort {
    /// Denominator excludes immature and unknown episodes.
    pub fn eligible(self) -> u64 {
        self.retained + self.departed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub start: Option<Snapshot>,
    pub end: Option<Snapshot>,
    pub net_change: Option<i128>,
    pub observed_flow: Option<Observed<Flow>>,
    pub activity: Option<Observed<Activity>>,
    pub retention: Option<Observed<[Cohort; 3]>>,
}

struct MembershipFacts {
    flow: Flow,
    joins: BTreeMap<u64, u64>,
    leaves: BTreeMap<u64, u64>,
}

fn collect_membership(period: Period, rows: &[Membership]) -> Result<MembershipFacts, Denial> {
    let mut facts = BTreeMap::new();
    for &row in rows {
        if row.episode == 0 || !period.contains(row.at) {
            return Err(Denial::Invalid);
        }
        let key = (row.episode, row.kind);
        if facts.insert(key, row.at).is_some_and(|old| old != row.at) {
            return Err(Denial::ConflictingFact);
        }
    }
    let mut flow = Flow::default();
    let mut joins = BTreeMap::new();
    let mut leaves = BTreeMap::new();
    for ((episode, kind), at) in facts {
        match kind {
            MembershipKind::Joined => {
                flow.joins += 1;
                joins.insert(episode, at);
            }
            MembershipKind::Left => {
                if joins.get(&episode).is_some_and(|joined| *joined > at) {
                    return Err(Denial::ConflictingFact);
                }
                flow.leaves += 1;
                leaves.insert(episode, at);
            }
        }
    }
    Ok(MembershipFacts {
        flow,
        joins,
        leaves,
    })
}

fn collect_activity(period: Period, rows: &[Message]) -> Result<Activity, Denial> {
    let mut facts = BTreeMap::new();
    for &row in rows {
        if row.id == 0
            || !period.contains(row.at)
            || row.local_hour >= 24
            || row.kind == MessageKind::Edit(0)
            || row.actor == Actor::Human(0)
        {
            return Err(Denial::Invalid);
        }
        if facts
            .insert((row.id, row.kind), row)
            .is_some_and(|old| old != row)
        {
            return Err(Denial::ConflictingFact);
        }
    }
    let mut active = BTreeSet::new();
    let mut value = Activity::default();
    for row in facts.into_values() {
        if matches!(row.kind, MessageKind::Edit(_)) {
            value.edits += 1;
            continue;
        }
        match row.actor {
            Actor::Human(subject) => {
                active.insert(subject);
                value.human_messages += 1;
                value.human_messages_by_hour[usize::from(row.local_hour)] += 1;
            }
            Actor::Bot => value.bot_messages += 1,
            Actor::Service => value.service_messages += 1,
            Actor::Anonymous => value.anonymous_messages += 1,
            Actor::Channel => value.channel_messages += 1,
        }
    }
    value.distinct_active = active.len() as u64;
    Ok(value)
}

fn collect_retention(
    membership: &MembershipFacts,
    rows: &[RetentionFact],
    now: u64,
) -> Result<[Cohort; 3], Denial> {
    let mut facts = BTreeMap::new();
    for &row in rows {
        let joined = membership.joins.get(&row.episode).ok_or(Denial::Invalid)?;
        if !RETENTION_DAYS.contains(&row.days)
            || joined
                .checked_add(row.days * 86400)
                .is_none_or(|due| due > now)
        {
            return Err(Denial::Invalid);
        }
        let due = joined
            .checked_add(row.days * 86400)
            .ok_or(Denial::Invalid)?;
        if row.state == RetentionState::Retained
            && membership
                .leaves
                .get(&row.episode)
                .is_some_and(|left| *left <= due)
        {
            return Err(Denial::ConflictingFact);
        }
        if facts
            .insert((row.episode, row.days), row.state)
            .is_some_and(|old| old != row.state)
        {
            return Err(Denial::ConflictingFact);
        }
    }
    let mut result = [Cohort::default(); 3];
    for (&episode, &joined) in &membership.joins {
        let mut departed = false;
        for (index, days) in RETENTION_DAYS.into_iter().enumerate() {
            let cohort = &mut result[index];
            if joined.checked_add(days * 86400).is_none_or(|due| due > now) {
                cohort.immature += 1;
                continue;
            }
            match facts
                .get(&(episode, days))
                .copied()
                .unwrap_or(RetentionState::Unknown)
            {
                RetentionState::Retained if departed => return Err(Denial::ConflictingFact),
                RetentionState::Retained => cohort.retained += 1,
                RetentionState::Departed => {
                    departed = true;
                    cohort.departed += 1;
                }
                RetentionState::Unknown => cohort.unknown += 1,
            }
        }
    }
    Ok(result)
}

/// Reports observed facts, never inferred missing joins or summed daily
/// distinct counts. All input rows are bound to an authenticated batch.
pub fn build_report(
    key: Key,
    access: Access,
    batch: &Batch<'_>,
    now: u64,
) -> Result<Report, Denial> {
    check_access(key, access, now)?;
    if batch.key != key {
        return Err(Denial::WrongScope);
    }
    if !fresh(batch.observed_at, batch.valid_until, now) || batch.observed_at < key.period.until {
        return Err(Denial::Stale);
    }
    if batch.membership.len() > MAX_FACTS
        || batch.messages.len() > MAX_FACTS
        || batch.retention.len() > MAX_FACTS
    {
        return Err(Denial::OverBudget);
    }
    if batch.start.is_some_and(|value| value.at != key.period.from)
        || batch.end.is_some_and(|value| value.at != key.period.until)
        || (batch.membership_coverage == Coverage::Unavailable && !batch.membership.is_empty())
        || (batch.message_coverage == Coverage::Unavailable && !batch.messages.is_empty())
        || (batch.retention_coverage == Coverage::Unavailable && !batch.retention.is_empty())
        || (batch.membership_coverage == Coverage::Unavailable
            && batch.retention_coverage != Coverage::Unavailable)
        || (batch.membership_coverage == Coverage::Partial
            && batch.retention_coverage == Coverage::Complete)
    {
        return Err(Denial::Invalid);
    }
    let membership = collect_membership(key.period, batch.membership)?;
    let activity = collect_activity(key.period, batch.messages)?;
    let retention = collect_retention(&membership, batch.retention, batch.observed_at)?;
    Ok(Report {
        start: batch.start,
        end: batch.end,
        net_change: batch
            .start
            .zip(batch.end)
            .map(|(start, end)| i128::from(end.members) - i128::from(start.members)),
        observed_flow: observed(membership.flow, batch.membership_coverage),
        activity: observed(activity, batch.message_coverage),
        retention: observed(retention, batch.retention_coverage),
    })
}
