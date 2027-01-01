use panda_core::delivery::Endpoint;
use panda_core::inbox::{poll, Cursor, Inbox, PollError, Poller, Update};
use panda_core::tor_inbox::{ServiceCredential, TorInbox, TorInboxTransport};
use panda_core::{Environment, Profile, Scope};
use std::cell::RefCell;
use std::num::NonZeroU64;

const TEST: Endpoint = Endpoint {
    scope: Scope {
        profile: Profile::Admin,
        environment: Environment::Test,
    },
    bot_id: NonZeroU64::MIN,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    BeforeCommit,
    AfterCommit,
    ForeignClaim,
    ForeignCommit,
    WrongGeneration,
    WrongOffset,
    Unauthorized,
}

#[derive(Default)]
struct State {
    generation: u64,
    offset: u64,
    persisted: Vec<u64>,
    claims: usize,
    commits: usize,
    fault: Fault,
}

#[derive(Default)]
struct Tor(RefCell<State>);

fn foreign_endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Promo,
            environment: Environment::Production,
        },
        ..TEST
    }
}

impl TorInboxTransport for &Tor {
    fn claim(
        &self,
        credential: &ServiceCredential,
        endpoint: Endpoint,
    ) -> Result<Cursor, PollError> {
        let mut state = self.0.borrow_mut();
        state.claims += 1;
        if endpoint != TEST
            || credential.bearer_value() != "a".repeat(32)
            || state.fault == Fault::Unauthorized
        {
            return Err(PollError::Unauthorized);
        }
        // Model the next lease after the previous one expired or was released.
        state.generation += 1;
        let generation = NonZeroU64::new(state.generation).ok_or(PollError::Conflict)?;
        Ok(Cursor {
            endpoint: if state.fault == Fault::ForeignClaim {
                foreign_endpoint()
            } else {
                endpoint
            },
            generation,
            offset: state.offset,
        })
    }

    fn commit(
        &self,
        credential: &ServiceCredential,
        previous: Cursor,
        batch: &[Update],
    ) -> Result<Cursor, PollError> {
        let mut state = self.0.borrow_mut();
        state.commits += 1;
        if credential.bearer_value() != "a".repeat(32) {
            return Err(PollError::Unauthorized);
        }
        if previous.endpoint != TEST
            || previous.generation.get() != state.generation
            || previous.offset != state.offset
        {
            return Err(PollError::Conflict);
        }
        if state.fault == Fault::BeforeCommit {
            return Err(PollError::Unavailable);
        }
        for item in batch {
            assert!(!state.persisted.contains(&item.id));
            state.persisted.push(item.id);
            state.offset = item.id + 1;
        }
        if state.fault == Fault::AfterCommit {
            return Err(PollError::Unavailable);
        }
        Ok(Cursor {
            endpoint: if state.fault == Fault::ForeignCommit {
                foreign_endpoint()
            } else {
                previous.endpoint
            },
            generation: if state.fault == Fault::WrongGeneration {
                NonZeroU64::MAX
            } else {
                previous.generation
            },
            offset: if state.fault == Fault::WrongOffset {
                state.offset + 1
            } else {
                state.offset
            },
        })
    }
}

fn client(tor: &Tor) -> Result<TorInbox<&Tor>, PollError> {
    TorInbox::new(TEST, ServiceCredential::new("a".repeat(32))?, tor)
}

#[derive(Default)]
struct Telegram {
    offsets: Vec<u64>,
}

impl Poller for Telegram {
    fn endpoint(&self) -> Endpoint {
        TEST
    }

    fn webhook_active(&mut self) -> Result<bool, PollError> {
        Ok(false)
    }

    fn updates(&mut self, offset: u64, limit: u8) -> Result<Vec<Update>, PollError> {
        assert_eq!(limit, 50);
        self.offsets.push(offset);
        Ok([8, 9]
            .into_iter()
            .filter(|&id| id >= offset)
            .map(|id| Update {
                id,
                payload: vec![1],
            })
            .collect())
    }
}

#[test]
fn rejects_cross_scope_and_invalid_credentials_before_io() -> Result<(), PollError> {
    let tor = Tor::default();
    let inbox = client(&tor)?;
    assert!(matches!(
        inbox.cursor(foreign_endpoint()),
        Err(PollError::Conflict)
    ));
    for value in [
        String::new(),
        "a".repeat(257),
        format!("{}\r\n", "a".repeat(32)),
    ] {
        assert!(matches!(
            ServiceCredential::new(value),
            Err(PollError::Unauthorized)
        ));
    }
    let invalid = Endpoint {
        bot_id: NonZeroU64::MAX,
        ..TEST
    };
    assert!(matches!(
        TorInbox::new(invalid, ServiceCredential::new("a".repeat(32))?, &tor),
        Err(PollError::Conflict)
    ));
    assert_eq!(tor.0.borrow().claims, 0);
    Ok(())
}

#[test]
fn invalid_claim_never_reaches_telegram() -> Result<(), PollError> {
    for fault in [Fault::ForeignClaim, Fault::Unauthorized] {
        let tor = Tor::default();
        tor.0.borrow_mut().fault = fault;
        let mut inbox = client(&tor)?;
        let mut tg = Telegram::default();
        let expected = if fault == Fault::Unauthorized {
            PollError::Unauthorized
        } else {
            PollError::Protocol
        };
        assert_eq!(poll(&mut inbox, &mut tg), Err(expected));
        assert!(tg.offsets.is_empty());
        assert_eq!(tor.0.borrow().claims, 1);
        assert_eq!(tor.0.borrow().commits, 0);
    }
    Ok(())
}

#[test]
fn restart_recovers_server_cursor_on_both_sides_of_commit() -> Result<(), PollError> {
    for fault in [Fault::BeforeCommit, Fault::AfterCommit] {
        let tor = Tor::default();
        tor.0.borrow_mut().fault = fault;
        let mut tg = Telegram::default();
        {
            let mut first_process = client(&tor)?;
            assert_eq!(
                poll(&mut first_process, &mut tg),
                Err(PollError::Unavailable)
            );
        }
        assert_eq!(tor.0.borrow().commits, 1);
        tor.0.borrow_mut().fault = Fault::None;
        let mut restarted = client(&tor)?;
        let committed = fault == Fault::AfterCommit;
        assert_eq!(
            poll(&mut restarted, &mut tg)?,
            if committed { 0 } else { 2 }
        );
        assert_eq!(tg.offsets, [0, if committed { 10 } else { 0 }]);
        assert_eq!(tor.0.borrow().persisted, [8, 9]);
        assert_eq!(tor.0.borrow().offset, 10);
    }
    Ok(())
}

#[test]
fn malformed_commit_response_is_uncertain_not_replayed() -> Result<(), PollError> {
    for fault in [
        Fault::ForeignCommit,
        Fault::WrongGeneration,
        Fault::WrongOffset,
    ] {
        let tor = Tor::default();
        tor.0.borrow_mut().fault = fault;
        let mut tg = Telegram::default();
        {
            let mut first_process = client(&tor)?;
            assert_eq!(poll(&mut first_process, &mut tg), Err(PollError::Protocol));
        }
        assert_eq!(tor.0.borrow().commits, 1);
        tor.0.borrow_mut().fault = Fault::None;
        assert_eq!(poll(&mut client(&tor)?, &mut tg)?, 0);
        assert_eq!(tg.offsets, [0, 10]);
        assert_eq!(tor.0.borrow().persisted, [8, 9]);
    }
    Ok(())
}

#[test]
fn direct_commit_cannot_bypass_batch_limits() -> Result<(), PollError> {
    let tor = Tor::default();
    let mut inbox = client(&tor)?;
    let cursor = inbox.cursor(TEST)?;
    let item = |id, size| Update {
        id,
        payload: vec![1; size],
    };
    for batch in [
        vec![item(1, 0)],
        vec![item(3, 1), item(3, 1)],
        vec![item(4, 1), item(2, 1)],
        vec![item(1, 8 * 1024 * 1024 + 1)],
        vec![item(i64::MAX as u64, 1)],
        (0..51).map(|id| item(id, 1)).collect(),
    ] {
        assert_eq!(
            inbox.commit(cursor, &batch, 99),
            Err(PollError::InvalidBatch)
        );
    }
    assert_eq!(
        inbox.commit(cursor, &[item(8, 1)], 10),
        Err(PollError::InvalidBatch)
    );
    let wrong = Cursor {
        endpoint: foreign_endpoint(),
        ..cursor
    };
    assert_eq!(inbox.commit(wrong, &[], 0), Err(PollError::Conflict));
    assert_eq!(tor.0.borrow().commits, 0);
    inbox.commit(cursor, &[item(8, 1)], 9)?;
    assert_eq!(tor.0.borrow().persisted, [8]);
    Ok(())
}
