use super::*;
use crate::{Environment, Profile, Scope};
use std::cell::Cell;

fn endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Tor,
            environment: Environment::Test,
        },
        bot_id: NonZeroU64::MIN,
    }
}

fn event(command: &str) -> Update {
    let text = format!("{command} {}", "A".repeat(43));
    let payload = serde_json::json!({
        "update_id": 7,
        "message": {
            "message_id": 8, "date": 100,
            "chat": {"type":"private", "id":9},
            "from": {"id":9, "is_bot":false}, "text":text
        }
    });
    Update {
        id: 7,
        payload: payload.to_string().into_bytes(),
    }
}

struct Tor {
    change: u8,
    grants: usize,
    writes: usize,
    recorded: Option<Fence>,
}

impl Tor {
    fn new() -> Self {
        Self {
            change: 0,
            grants: 0,
            writes: 0,
            recorded: None,
        }
    }

    fn run(&mut self, command: &str) -> Result<Recorded, Error> {
        handle(endpoint(), &event(command), self, || 110)
    }
}

impl Authority for Tor {
    fn grant(&mut self, mut request: Request) -> Result<Fence, Error> {
        self.grants += 1;
        match self.change {
            1 => request.actor += 1,
            2 => request.endpoint.scope.environment = Environment::Production,
            3 => request.update += 1,
            4 => request.decision = Decision::Reject,
            _ => {}
        }
        Ok(Fence {
            request,
            challenge: NonZeroU64::MIN,
            account: NonZeroU64::MIN,
            browser_session: NonZeroU64::MIN,
            binding_revision: NonZeroU64::MIN,
            policy_revision: NonZeroU64::MIN,
            operation: NonZeroU64::MIN,
            resource: NonZeroU64::MIN,
            resource_revision: NonZeroU64::MIN,
            intent_digest: if self.change == 5 { [0; 32] } else { [1; 32] },
            issued_at: if self.change == 6 { 101 } else { 90 },
            expires_at: match self.change {
                7 => 110,
                8 => 391,
                _ => 150,
            },
        })
    }

    fn record(&mut self, mut fence: Fence) -> Result<Receipt, Error> {
        self.writes += 1;
        if self.change == 9 {
            return Err(Error::Denied);
        }
        if self.change == 10 {
            fence.resource_revision = NonZeroU64::MAX;
        }
        let outcome = if self.recorded == Some(fence) {
            Recorded::AlreadyRecorded
        } else if self.recorded.is_some() {
            return Err(Error::Denied);
        } else {
            self.recorded = Some(fence);
            Recorded::Recorded
        };
        Ok(Receipt { fence, outcome })
    }
}

#[test]
fn separate_explicit_decision_and_idempotent_receipt() {
    for command in ["/confirm_action", "/reject_action"] {
        let mut tor = Tor::new();
        assert_eq!(tor.run(command), Ok(Recorded::Recorded));
        assert_eq!(tor.run(command), Ok(Recorded::AlreadyRecorded));
        assert!(tor.recorded.is_some());
    }
}

#[test]
fn stale_and_wrong_scope_actor_update_or_decision_never_record() {
    for change in 1..=8 {
        let mut tor = Tor::new();
        tor.change = change;
        assert!(tor.run("/confirm_action").is_err());
        assert_eq!(tor.writes, 0);
    }
    let mut tor = Tor::new();
    let clock = Cell::new(100);
    assert_eq!(
        handle(endpoint(), &event("/confirm_action"), &mut tor, || clock
            .replace(clock.get() + 60)),
        Err(Error::Stale)
    );
    assert_eq!(tor.writes, 0);
}

#[test]
fn final_recheck_and_exact_receipt_are_required() {
    let mut tor = Tor::new();
    tor.change = 9;
    assert_eq!(tor.run("/confirm_action"), Err(Error::Denied));
    assert!(tor.recorded.is_none());
    tor.change = 10;
    assert_eq!(tor.run("/confirm_action"), Err(Error::Mismatch));
    assert_eq!(tor.writes, 2);
}

#[test]
fn no_group_forwarded_bot_or_untrusted_command_reaches_authority() {
    let mut tor = Tor::new();
    for command in [
        "/approve",
        "/confirm_action@OtherBot",
        "/confirm_action extra",
    ] {
        assert!(tor.run(command).is_err());
    }
    for (before, after) in [
        ("private", "group"),
        ("false", "true"),
        ("\"date\":100", "\"forward_origin\":{},\"date\":100"),
        ("\"date\":100", "\"sender_business_bot\":{},\"date\":100"),
        ("update_id\":7", "update_id\":8"),
        ("AAAAAAAA", "AAAAAAA!"),
    ] {
        let mut update = event("/confirm_action");
        update.payload = String::from_utf8_lossy(&update.payload)
            .replace(before, after)
            .into_bytes();
        assert!(handle(endpoint(), &update, &mut tor, || 110).is_err());
    }
    assert_eq!(tor.grants, 0);
    assert_eq!(tor.writes, 0);
}
