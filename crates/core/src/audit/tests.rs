use super::{retention::*, *};
use crate::delivery::Endpoint;
use std::num::NonZeroU64;

const NOW: u64 = 400 * 86_400;
const DAY: u64 = 86_400;

fn endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Admin,
            environment: Environment::Test,
        },
        bot_id: NonZeroU64::MIN,
    }
}

fn row(class: Class) -> Candidate {
    Candidate {
        endpoint: endpoint(),
        id: NonZeroU64::MIN,
        revision: NonZeroU64::MIN,
        class,
        state: State::Terminal,
        created_at: DAY,
        expires_at: class.minimum_age().map(|age| DAY + age),
        replay_fenced: true,
        aggregates_preserved: true,
    }
}

#[derive(Default)]
struct Fixture {
    rows: Vec<Candidate>,
    writes: Vec<Candidate>,
    change: bool,
    unavailable: bool,
}

impl Store for Fixture {
    fn due(&mut self, _: Endpoint, _: u64, limit: usize) -> Result<Vec<Candidate>, Error> {
        assert_eq!(limit, BATCH_LIMIT);
        Ok(self.rows.clone())
    }

    fn purge_if_due(&mut self, expected: Candidate, _: u64) -> Result<Purge, Error> {
        self.writes.push(expected);
        if self.unavailable {
            return Err(Error::Unavailable);
        }
        if self.change {
            return Ok(Purge::Changed);
        }
        self.rows.retain(|row| row != &expected);
        Ok(Purge::Removed)
    }
}

#[test]
fn exact_retention_boundaries_for_all_expiring_classes() -> Result<(), Error> {
    for (class, days) in [
        (Class::SuccessfulDelivery, 30),
        (Class::Technical, 30),
        (Class::DeliveryError, 90),
        (Class::AdministrativeAudit, 365),
        (Class::Incident, 365),
    ] {
        let candidate = row(class);
        let expiry = DAY + days * DAY;
        assert_eq!(candidate.expires_at, Some(expiry));
        let mut store = Fixture {
            rows: vec![candidate],
            ..Fixture::default()
        };
        assert_eq!(sweep(endpoint(), expiry - 1, &mut store)?.protected, 1);
        assert!(store.writes.is_empty());
        assert_eq!(sweep(endpoint(), expiry, &mut store)?.removed, 1);
        assert_eq!(sweep(endpoint(), expiry + 1, &mut store)?.removed, 0);
    }
    Ok(())
}

#[test]
fn protected_classes_states_and_missing_replay_or_aggregate_fences_never_purge() -> Result<(), Error>
{
    for class in [
        Class::PostHistory,
        Class::AnonymousAggregate,
        Class::RawMembership,
    ] {
        let mut candidate = row(class);
        candidate.expires_at = Some(DAY);
        let mut store = Fixture {
            rows: vec![candidate],
            ..Fixture::default()
        };
        assert_eq!(sweep(endpoint(), NOW, &mut store)?.protected, 1);
        assert!(store.writes.is_empty());
    }
    for case in 0..6 {
        let mut candidate = row(Class::DeliveryError);
        match case {
            0 => candidate.state = State::Active,
            1 => candidate.state = State::Unknown,
            2 => candidate.replay_fenced = false,
            3 => candidate.aggregates_preserved = false,
            4 => candidate.expires_at = Some(DAY),
            _ => candidate.created_at = u64::MAX,
        }
        let mut store = Fixture {
            rows: vec![candidate],
            ..Fixture::default()
        };
        assert_eq!(sweep(endpoint(), NOW, &mut store)?.protected, 1);
        assert!(store.writes.is_empty());
    }
    Ok(())
}

#[test]
fn reject_mixed_scopes_and_duplicates_before_any_write() {
    for case in 0..3 {
        let mut other = row(Class::Technical);
        match case {
            0 => other.endpoint.scope.environment = Environment::Production,
            1 => other.endpoint.scope.profile = Profile::Tor,
            _ => {}
        }
        let mut store = Fixture {
            rows: vec![row(Class::Technical), other],
            ..Fixture::default()
        };
        assert_eq!(sweep(endpoint(), NOW, &mut store), Err(Error::Mismatch));
        assert!(store.writes.is_empty());
    }
    let mut store = Fixture {
        rows: vec![row(Class::Technical); BATCH_LIMIT + 1],
        ..Fixture::default()
    };
    assert_eq!(sweep(endpoint(), NOW, &mut store), Err(Error::Mismatch));
    assert!(store.writes.is_empty());
}

#[test]
fn concurrent_revision_and_unavailable_store_are_not_reported_as_removed() -> Result<(), Error> {
    let candidate = row(Class::Technical);
    let mut store = Fixture {
        rows: vec![candidate],
        change: true,
        ..Fixture::default()
    };
    let report = sweep(endpoint(), NOW, &mut store)?;
    assert_eq!(report.changed, 1);
    assert_eq!(report.removed, 0);
    assert_eq!(report.oldest_eligible_lag_seconds, NOW - 31 * DAY);
    store.unavailable = true;
    assert_eq!(sweep(endpoint(), NOW, &mut store), Err(Error::Unavailable));
    assert_eq!(store.rows.len(), 1);
    Ok(())
}

#[test]
fn local_log_schema_is_closed_and_write_failure_is_returned() -> io::Result<()> {
    let mut out = Vec::new();
    write_local(&mut out, endpoint().scope, DAY, Event::DeliveryUnknown)?;
    let value: serde_json::Value = serde_json::from_slice(&out).map_err(io::Error::other)?;
    assert_eq!(value.as_object().map(|v| v.len()), Some(6));
    assert_eq!(value["event"], "delivery_unknown");
    assert_eq!(value["retention"], "error");
    assert_eq!(value["profile"], "admin");
    assert_eq!(value["stage"], "test");
    assert_eq!(out.iter().filter(|b| **b == b'\n').count(), 1);
    let mut failed = &mut [][..];
    assert!(write_local(&mut failed, endpoint().scope, DAY, Event::InboxEmpty).is_err());
    assert!(write_local(&mut out, endpoint().scope, 0, Event::InboxEmpty).is_err());
    Ok(())
}
