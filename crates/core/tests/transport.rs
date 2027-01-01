use panda_core::delivery::*;
use panda_core::inbox::*;
use panda_core::{Environment, Profile, Scope};
use std::num::{NonZeroI64, NonZeroU64};

const TEST: Endpoint = Endpoint {
    scope: Scope {
        profile: Profile::Admin,
        environment: Environment::Test,
    },
    bot_id: NonZeroU64::MIN,
};

const JOB: Lease = Lease {
    endpoint: TEST,
    intent: NonZeroU64::MIN,
    epoch: NonZeroU64::MIN,
    binding_revision: NonZeroU64::MIN,
};

struct Tor {
    active: bool,
    began: bool,
    fail_ack: bool,
    chat: NonZeroI64,
    outcome: Option<Receipt>,
}

impl Tor {
    fn new() -> Self {
        Self {
            active: true,
            began: false,
            fail_ack: false,
            chat: NonZeroI64::MAX,
            outcome: None,
        }
    }
}

impl Authority for Tor {
    fn begin(&mut self, lease: Lease) -> Result<Permit, Failure> {
        if self.began || lease != JOB {
            return Err(Failure::Stale);
        }
        if !self.active {
            return Err(Failure::NotAuthorized);
        }
        self.began = true;
        Ok(Permit {
            lease,
            attempt: NonZeroU64::MIN,
            destination: self.chat,
            text: "fixture".into(),
        })
    }

    fn record(
        &mut self,
        lease: Lease,
        attempt: NonZeroU64,
        outcome: Receipt,
    ) -> Result<(), Failure> {
        if self.fail_ack {
            return Err(Failure::Unavailable);
        }
        if !self.began || lease != JOB || attempt != NonZeroU64::MIN {
            return Err(Failure::Stale);
        }
        self.outcome = Some(outcome);
        Ok(())
    }
}

struct Worker(Endpoint, usize, Receipt);

impl Gateway for Worker {
    fn endpoint(&self) -> Endpoint {
        self.0
    }

    fn submit_telegram(&mut self, _: Permit) -> Receipt {
        self.1 += 1;
        self.2
    }
}

fn sender() -> Result<Sender, Failure> {
    Sender::new(TEST, Some(NonZeroI64::MAX))
}

#[test]
fn isolation_precedes_handoff() -> Result<(), Failure> {
    assert!(Sender::new(TEST, None).is_err());
    let mut other = TEST;
    other.scope.environment = Environment::Production;
    assert!(Sender::new(other, Some(NonZeroI64::MAX)).is_err());
    let mut tor = Tor::new();
    let mut worker = Worker(other, 0, Receipt::Unknown);
    let s = sender()?;
    for scope in [Environment::Production, Environment::Test] {
        worker.0.scope.environment = scope;
        if scope == Environment::Test {
            worker.0.scope.profile = Profile::Promo;
        }
        assert_eq!(
            s.deliver(JOB, &mut tor, &mut worker),
            Err(Failure::WrongEndpoint)
        );
    }
    assert!(!tor.began);
    worker.0 = TEST;
    tor.active = false;
    assert_eq!(
        s.deliver(JOB, &mut tor, &mut worker),
        Err(Failure::NotAuthorized)
    );
    tor.active = true;
    tor.chat = NonZeroI64::MIN;
    assert_eq!(
        s.deliver(JOB, &mut tor, &mut worker),
        Err(Failure::InvalidPayload)
    );
    assert_eq!(worker.1, 0);
    Ok(())
}

#[test]
fn lost_ack_cannot_reissue_permission() -> Result<(), Failure> {
    let mut tor = Tor::new();
    let mut worker = Worker(TEST, 0, Receipt::Sent(NonZeroU64::MIN));
    tor.fail_ack = true;
    assert_eq!(
        sender()?.deliver(JOB, &mut tor, &mut worker),
        Err(Failure::Unavailable)
    );
    tor.fail_ack = false;
    assert_eq!(
        sender()?.deliver(JOB, &mut tor, &mut worker),
        Err(Failure::Stale)
    );
    assert_eq!(worker.1, 1);
    Ok(())
}

#[test]
fn all_receipts_recorded_without_blind_retry() -> Result<(), Failure> {
    for outcome in [
        Receipt::Unknown,
        Receipt::RateLimited(NonZeroU64::MAX),
        Receipt::Moved(NonZeroI64::MAX),
        Receipt::Blocked,
        Receipt::Sent(NonZeroU64::MIN),
        Receipt::Rejected,
    ] {
        let mut tor = Tor::new();
        let mut worker = Worker(TEST, 0, outcome);
        assert_eq!(sender()?.deliver(JOB, &mut tor, &mut worker)?, outcome);
        assert_eq!(tor.outcome, Some(outcome));
        assert_eq!(worker.1, 1);
    }
    Ok(())
}

#[derive(Default)]
struct Store {
    offset: u64,
    persisted: Vec<u64>,
    commits: usize,
    fail: bool,
}

impl Inbox for Store {
    fn cursor(&self, endpoint: Endpoint) -> Result<Cursor, PollError> {
        Ok(Cursor {
            endpoint,
            generation: NonZeroU64::MIN,
            offset: self.offset,
        })
    }

    fn commit(&mut self, old: Cursor, batch: &[Update], next: u64) -> Result<(), PollError> {
        if self.fail || self.offset != old.offset {
            return Err(PollError::Conflict);
        }
        self.persisted.extend(batch.iter().map(|u| u.id));
        self.commits += 1;
        self.offset = next;
        Ok(())
    }
}

#[derive(Default)]
struct Telegram {
    webhook: bool,
    polls: Vec<u64>,
    ids: Vec<u64>,
}

impl Poller for Telegram {
    fn endpoint(&self) -> Endpoint {
        TEST
    }

    fn webhook_active(&mut self) -> Result<bool, PollError> {
        Ok(self.webhook)
    }

    fn updates(&mut self, offset: u64, _: u8) -> Result<Vec<Update>, PollError> {
        self.polls.push(offset);
        Ok(self
            .ids
            .iter()
            .filter(|&&id| id >= offset)
            .map(|&id| Update {
                id,
                payload: vec![1],
            })
            .collect())
    }
}

#[test]
fn committed_cursor_survives_replay() -> Result<(), PollError> {
    let mut db = Store {
        fail: true,
        ..Store::default()
    };
    let mut tg = Telegram {
        ids: vec![3, 5],
        ..Telegram::default()
    };
    assert_eq!(poll(&mut db, &mut tg), Err(PollError::Conflict));
    db.fail = false;
    assert_eq!(poll(&mut db, &mut tg)?, 2);
    assert_eq!(poll(&mut db, &mut tg)?, 0);
    assert_eq!(tg.polls, [0, 0, 6]);
    assert_eq!(db.persisted, [3, 5]);
    assert_eq!(db.commits, 2, "empty poll must release its lease");
    Ok(())
}

#[test]
fn webhook_or_invalid_batch_never_advances_offset() {
    let mut db = Store::default();
    let mut tg = Telegram {
        webhook: true,
        ..Telegram::default()
    };
    assert_eq!(poll(&mut db, &mut tg), Err(PollError::WebhookActive));
    assert!(tg.polls.is_empty());
    tg.webhook = false;
    for ids in [vec![2, 1], vec![3, 3], vec![u64::MAX], (0..51).collect()] {
        tg.ids = ids;
        assert_eq!(poll(&mut db, &mut tg), Err(PollError::InvalidBatch));
    }
    assert_eq!(db.offset, 0);
    assert!(db.persisted.is_empty());
}
