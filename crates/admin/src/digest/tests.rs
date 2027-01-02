use super::*;
use crate::alerts::{Policy, Signal, Stream};
use panda_core::{Environment, Scope as BotScope};
use std::cell::Cell;

const ONE: NonZeroU64 = NonZeroU64::MIN;
const END: u64 = 86_400;
const DUE: u64 = END + 3600;

fn scope() -> Scope {
    Scope {
        edition: Edition {
            endpoint: Endpoint {
                bot_id: ONE,
                scope: BotScope {
                    profile: Profile::Admin,
                    environment: Environment::Test,
                },
            },
            recipient: ONE,
            schedule: ONE,
            cadence: Cadence::Daily,
            period_start: 0,
            period_end: END,
        },
        binding_revision: ONE,
        policy_revision: ONE,
    }
}

fn section(scope: Scope) -> Section {
    Section {
        scope,
        report: Report::Activity {
            active: Some(0),
            readers: None,
        },
        observed_at: END,
        expires_at: END * 2,
    }
}

fn warning(scope: Scope, subscription: NonZeroU64) -> Pending {
    let stream = Stream {
        endpoint: scope.edition.endpoint,
        recipient: scope.edition.recipient,
        binding_revision: scope.binding_revision,
        policy_revision: scope.policy_revision,
        subscription,
        signal: Signal::ErrorsGateway,
        window_minutes: 10,
    };
    let incident = Incident {
        opened_at: 300,
        critical: false,
        repeats: 0,
    };
    Pending {
        event: Observation {
            stream,
            sequence: ONE,
            observed_at: 300,
            expires_at: END * 2,
            report: Report::Errors {
                missing: None,
                internal: None,
                gateway: Some(10),
            },
        },
        incident,
        change: Change::Warning,
        latest: Checkpoint {
            policy: Policy {
                stream,
                warning: 10,
                critical: 20,
                clear: 5,
                warning_route: Route::Digest,
            },
            sequence: ONE,
            observed_at: 300,
            active: Some(incident),
        },
        surfaced: false,
    }
}

struct Memory {
    scope: Scope,
    quiet: Option<Quiet>,
    offset: i16,
    allowed: Vec<&'static str>,
    batch: Option<Batch>,
    staged: Vec<String>,
    revoked: bool,
    lost_ack: bool,
}

impl Memory {
    fn new() -> Self {
        let scope = scope();
        Self {
            scope,
            quiet: None,
            offset: 0,
            allowed: vec!["F31", "F41"],
            batch: Some(Batch {
                scope,
                revision: ONE,
                sections: vec![section(scope)],
                pending: vec![warning(scope, ONE)],
            }),
            staged: Vec::new(),
            revoked: false,
            lost_ack: false,
        }
    }

    fn run(&mut self, now: u64) -> Result<Outcome, Error> {
        let edition = self.scope.edition;
        tick(self, edition, || now)
    }

    fn input(&mut self) -> Result<&mut Batch, Error> {
        self.batch.as_mut().ok_or(Error::Unavailable)
    }
}

impl Store for Memory {
    fn grant(&mut self, _: Edition) -> Result<Option<Grant>, Error> {
        Ok(self.staged.is_empty().then(|| Grant {
            scope: self.scope,
            features: self.allowed.clone(),
            due_at: self.scope.edition.period_end + 3600,
            expires_at: self.scope.edition.period_end + END,
            quiet: self.quiet,
            offset_minutes: self.offset,
        }))
    }

    fn read(&mut self, _: Scope) -> Result<Batch, Error> {
        self.batch.take().ok_or(Error::Unavailable)
    }

    fn stage(
        &mut self,
        scope: Scope,
        revision: NonZeroU64,
        deadline: u64,
        parts: &[String],
    ) -> Result<bool, Error> {
        assert!(scope == self.scope && revision == ONE);
        assert_eq!(deadline, scope.edition.period_end + END);
        if self.revoked {
            return Err(Error::Denied);
        }
        self.staged = parts.to_vec();
        if self.lost_ack {
            return Err(Error::Unavailable);
        }
        Ok(true)
    }
}

#[test]
fn due_once_even_after_lost_ack() -> Result<(), Error> {
    let mut store = Memory::new();
    assert_eq!(store.run(DUE - 1)?, Outcome::Deferred);
    store.lost_ack = true;
    assert_eq!(store.run(DUE), Err(Error::Unavailable));
    assert_eq!(store.run(DUE + 1)?, Outcome::AlreadyStaged);
    assert_eq!(store.staged.len(), 1);
    let text = &store.staged[0];
    assert!(text.contains("HTTP 502: 10"));
    assert!(text.contains("Активные пользователи: 0"));
    assert!(text.contains("Читатели: нет данных"));
    Ok(())
}

#[test]
fn overnight_quiet_hours_use_local_time_and_exclusive_end() -> Result<(), Error> {
    let mut store = Memory::new();
    store.offset = -180;
    store.quiet = Some(Quiet {
        start_minute: 22 * 60,
        end_minute: 7 * 60,
    });
    assert_eq!(store.run(DUE)?, Outcome::Deferred);
    assert_eq!(store.run(END + 10 * 3600 - 1)?, Outcome::Deferred);
    assert_eq!(store.run(END + 10 * 3600)?, Outcome::Staged(1));
    Ok(())
}

#[test]
fn quiet_or_expired_during_read_is_not_staged() {
    let cases = [
        (DUE + 60, Ok(Outcome::Deferred)),
        (END * 2, Err(Error::Stale)),
    ];
    for (finish, expected) in cases {
        let mut store = Memory::new();
        store.quiet = Some(Quiet {
            start_minute: 61,
            end_minute: 90,
        });
        let clock = Cell::new(DUE);
        assert_eq!(
            tick(&mut store, scope().edition, || clock.replace(finish)),
            expected
        );
        assert!(store.staged.is_empty());
    }
}

#[test]
fn withdrawn_permissions_and_wrong_scope_abort_whole_edition() -> Result<(), Error> {
    let mut store = Memory::new();
    store.allowed.pop();
    assert_eq!(store.run(DUE), Err(Error::Denied));
    assert!(store.staged.is_empty());
    let mut store = Memory::new();
    store.revoked = true;
    assert_eq!(store.run(DUE), Err(Error::Denied));
    assert!(store.staged.is_empty());
    let mut store = Memory::new();
    let item = &mut store.input()?.pending[0];
    item.event.stream.endpoint.scope.environment = Environment::Production;
    assert_eq!(store.run(DUE), Err(Error::Mismatch));
    assert!(store.staged.is_empty());
    Ok(())
}

#[test]
fn closed_or_escalated_warning_cannot_leak_into_digest() -> Result<(), Error> {
    for critical in [true, false] {
        let mut store = Memory::new();
        let batch = store.input()?;
        batch.sections.clear();
        let item = &mut batch.pending[0];
        item.latest.active = critical.then_some(Incident {
            critical: true,
            ..item.incident
        });
        assert_eq!(store.run(DUE)?, Outcome::Empty);
        assert!(store.staged.is_empty());
    }
    Ok(())
}

#[test]
fn recovery_requires_a_previously_surfaced_warning() -> Result<(), Error> {
    for surfaced in [true, false] {
        let mut store = Memory::new();
        let batch = store.input()?;
        batch.sections.clear();
        let item = &mut batch.pending[0];
        item.surfaced = surfaced;
        item.change = Change::Recovered;
        item.latest.active = None;
        item.event.observed_at = 360;
        item.latest.observed_at = 360;
        item.event.report = Report::Errors {
            gateway: Some(1),
            internal: None,
            missing: None,
        };
        store.run(DUE)?;
        assert_eq!(store.staged.join("").contains("Восстановление"), surfaced);
    }
    Ok(())
}

#[test]
fn bounded_parts_preserve_every_complete_block() -> Result<(), Error> {
    let mut store = Memory::new();
    let batch = store.input()?;
    batch.pending = (1..=100)
        .filter_map(NonZeroU64::new)
        .map(|id| warning(scope(), id))
        .collect();
    store.run(DUE)?;
    assert!(store.staged.len() > 1);
    for part in &store.staged {
        assert!(validate_text(part).is_ok());
        assert!(part.starts_with("Panda Admin · Сводка за день"));
    }
    assert_eq!(store.staged.join("").matches("HTTP 502: 10").count(), 100);
    Ok(())
}

#[test]
fn duplicate_sections_and_stale_reports_are_not_silently_truncated() -> Result<(), Error> {
    let mut store = Memory::new();
    store.input()?.sections.push(section(scope()));
    assert_eq!(store.run(DUE), Err(Error::Mismatch));
    let mut store = Memory::new();
    store.input()?.sections[0].expires_at = DUE;
    assert_eq!(store.run(DUE), Err(Error::Stale));
    Ok(())
}

#[test]
fn respects_calendar_periods_from_tor() -> Result<(), Error> {
    let periods = [
        (Cadence::Weekly, 7 * END - 3600, "за неделю"),
        (Cadence::Monthly, 29 * END, "за месяц"),
        (Cadence::Monthly, 31 * END, "за месяц"),
    ];
    for (cadence, end, title) in periods {
        let mut store = Memory::new();
        store.scope.edition.cadence = cadence;
        store.scope.edition.period_end = end;
        let scope = store.scope;
        let batch = store.input()?;
        batch.scope = scope;
        batch.pending.clear();
        batch.sections[0].scope = scope;
        batch.sections[0].observed_at = end;
        batch.sections[0].expires_at = end + END;
        assert_eq!(store.run(end + 3599)?, Outcome::Deferred);
        assert_eq!(store.run(end + 3600)?, Outcome::Staged(1));
        assert!(store.staged[0].contains(title));
    }
    Ok(())
}
