use super::*;
use panda_core::{Environment, Scope};
use std::cell::Cell;

struct Memory {
    policy: Policy,
    saved: Option<Checkpoint>,
    sent: Vec<Notice>,
    deny: bool,
    lost_response: bool,
    commits: usize,
}

impl Memory {
    fn new() -> Self {
        let one = NonZeroU64::MIN;
        Self {
            policy: Policy {
                stream: Stream {
                    endpoint: Endpoint {
                        bot_id: one,
                        scope: Scope {
                            profile: Profile::Admin,
                            environment: Environment::Test,
                        },
                    },
                    recipient: one,
                    binding_revision: one,
                    policy_revision: one,
                    subscription: one,
                    signal: Signal::ErrorsGateway,
                    window_minutes: 10,
                },
                warning: 10,
                critical: 20,
                clear: 5,
                warning_route: Route::Digest,
            },
            saved: None,
            sent: Vec::new(),
            deny: false,
            lost_response: false,
            commits: 0,
        }
    }

    fn sample(&self, timestamp: u64, value: Option<u64>) -> Observation {
        Observation {
            stream: self.policy.stream,
            sequence: NonZeroU64::new(timestamp).unwrap_or(NonZeroU64::MIN),
            observed_at: timestamp,
            expires_at: 300,
            report: Report::Errors {
                missing: None,
                internal: None,
                gateway: value,
            },
        }
    }

    fn step(&mut self, time: u64, value: Option<u64>) -> Result<Option<Change>, Error> {
        let sample = self.sample(time, value);
        process(self, &sample, || 200)
    }
}

impl Store for Memory {
    fn load(&mut self, _: Stream) -> Result<Subscription, Error> {
        Ok(Subscription {
            policy: self.policy,
            valid_until: 250,
            previous: self.saved,
        })
    }

    fn commit(
        &mut self,
        previous: Option<NonZeroU64>,
        next: Checkpoint,
        deadline: u64,
        notice: Option<Notice>,
    ) -> Result<(), Error> {
        assert_eq!(deadline, 250);
        if self.deny || previous != self.saved.map(|c| c.sequence) {
            return Err(Error::Denied);
        }
        self.saved = Some(next);
        self.commits += 1;
        if let Some(n) = notice {
            self.sent.push(n);
        }
        if self.lost_response {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}

#[test]
fn single_escalation_and_evidence_based_recovery() -> Result<(), Error> {
    let mut store = Memory::new();
    assert_eq!(store.step(1, Some(9))?, None);
    assert_eq!(store.step(2, Some(10))?, Some(Change::Warning));
    assert_eq!(store.step(3, Some(10))?, None);
    assert_eq!(store.step(4, Some(8))?, None);
    assert_eq!(store.step(5, Some(20))?, Some(Change::Escalated));
    assert_eq!(store.step(6, None)?, None);
    assert_eq!(store.step(7, Some(12))?, None);
    assert_eq!(store.step(8, Some(22))?, None);
    assert_eq!(store.step(9, Some(5))?, Some(Change::Recovered));
    assert_eq!(store.step(10, Some(0))?, None);
    assert_eq!(store.sent.len(), 3);
    assert_eq!(store.sent[0].route, Route::Digest);
    assert_eq!(store.sent[1].route, Route::Immediate);
    assert_eq!(store.sent[2].route, Route::Immediate);
    assert!(store.sent[2].text.contains("Прошло: 7 с"));
    assert!(store.sent[2].text.contains("Повторных превышений: 3"));
    assert!(store.sent[2].text.contains("HTTP 502: 5"));
    assert_eq!(store.step(11, Some(21))?, Some(Change::Critical));
    Ok(())
}

#[test]
fn unknown_commit_and_old_samples_never_duplicate() -> Result<(), Error> {
    let mut store = Memory::new();
    store.lost_response = true;
    assert_eq!(store.step(8, Some(50)), Err(Error::Unavailable));
    store.lost_response = false;
    assert_eq!(store.step(8, Some(50))?, None);
    assert_eq!(store.step(7, Some(0))?, None);
    assert_eq!(store.commits, 1);
    assert_eq!(store.sent.len(), 1);
    let mut bad = store.sample(9, Some(0));
    bad.observed_at = 6;
    assert_eq!(process(&mut store, &bad, || 200), Err(Error::Stale));
    assert_eq!(store.step(10, Some(0))?, Some(Change::Recovered));
    Ok(())
}

#[test]
fn certificate_days_use_inverse_thresholds() -> Result<(), Error> {
    let mut store = Memory::new();
    store.policy.stream.signal = Signal::CertificatesDaysLeft;
    store.policy.critical = 3;
    store.policy.clear = 14;
    for (time, days, expected) in [
        (1, 10, Some(Change::Warning)),
        (2, 3, Some(Change::Escalated)),
        (3, 0, None),
        (4, 13, None),
        (5, 14, Some(Change::Recovered)),
    ] {
        let mut sample = store.sample(time, None);
        sample.report = Report::Certificates {
            expired: None,
            renewed: None,
            days_left: Some(days),
        };
        assert_eq!(process(&mut store, &sample, || 200)?, expected);
    }
    Ok(())
}

#[test]
fn no_commit_after_revocation_expiry_or_scope_change() {
    let mut store = Memory::new();
    store.deny = true;
    assert_eq!(store.step(1, Some(11)), Err(Error::Denied));
    store.deny = false;
    let mut sample = store.sample(2, Some(11));
    let clock = Cell::new(200);
    let result = process(&mut store, &sample, || clock.replace(250));
    assert_eq!(result, Err(Error::Stale));
    sample.stream.endpoint.scope.environment = Environment::Production;
    assert_eq!(process(&mut store, &sample, || 200), Err(Error::Mismatch));
    sample.stream.endpoint.scope.profile = Profile::Promo;
    assert_eq!(process(&mut store, &sample, || 200), Err(Error::Denied));
    assert_eq!(store.commits, 0);
    assert!(store.sent.is_empty());
}

#[test]
fn rejects_stale_policy_invalid_bounds_and_wrong_report() -> Result<(), Error> {
    let mut store = Memory::new();
    store.policy.warning = 20;
    assert_eq!(store.step(1, None), Err(Error::Mismatch));
    store.policy.warning = 10;
    store.policy.stream.signal = Signal::CiFailed;
    assert_eq!(store.step(2, Some(30)), Err(Error::Mismatch));
    store.policy.stream.signal = Signal::ErrorsGateway;
    store.step(3, Some(12))?;
    store.policy.stream.binding_revision = NonZeroU64::new(2).ok_or(Error::Mismatch)?;
    assert_eq!(store.step(4, Some(0)), Err(Error::Mismatch));
    assert_eq!(store.commits, 1);
    Ok(())
}

#[test]
fn each_signal_maps_to_exactly_one_report_and_label() {
    let reports = Report::samples();
    assert_eq!(Signal::ALL.len(), 36);
    for signal in Signal::ALL {
        let pairs: Vec<_> = reports.iter().filter_map(|r| signal.read(r).ok()).collect();
        assert_eq!(pairs.len(), 1);
        assert!(!pairs[0].0.is_empty());
        assert_eq!(pairs[0].1, Some(5));
    }
}
