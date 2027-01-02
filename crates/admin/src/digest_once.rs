//! Explicit Unix test runner. TOR owns the calendar and the outbox.
use panda_admin::{
    digest::{tick, Batch, Cadence, Edition, Grant, Outcome, Quiet, Scope, Section, Store},
    Error, Report,
};
use panda_core::tor_digest::{Client, Slot};
use std::num::NonZeroU64;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

struct Remote {
    client: Client,
    grant: Option<Grant>,
    batch: Option<Batch>,
    scope: Scope,
    revision: NonZeroU64,
    expires: u64,
}

impl Remote {
    fn new(client: Client, slot: Slot) -> Result<Self, Error> {
        let cadence = match slot.cadence.as_str() {
            "daily" => Cadence::Daily,
            "weekly" => Cadence::Weekly,
            "monthly" => Cadence::Monthly,
            _ => return Err(Error::Mismatch),
        };
        let edition = Edition {
            endpoint: slot.endpoint,
            recipient: slot.recipient,
            schedule: slot.schedule,
            cadence,
            period_start: slot.start,
            period_end: slot.end,
        };
        let scope = Scope {
            edition,
            binding_revision: slot.binding,
            policy_revision: slot.policy,
        };
        let mut sections = Vec::new();
        let mut features = Vec::new();
        for (code, metrics) in slot.sections {
            let report = Report::from_metrics(&code, metrics)?;
            features.push(report.feature());
            sections.push(Section {
                scope,
                report,
                observed_at: slot.observed,
                expires_at: slot.expires,
            });
        }
        let grant = Grant {
            scope,
            features,
            due_at: slot.due,
            expires_at: slot.expires,
            quiet: slot.quiet.map(|(start_minute, end_minute)| Quiet {
                start_minute,
                end_minute,
            }),
            offset_minutes: slot.offset,
        };
        let batch = Batch {
            scope,
            revision: slot.revision,
            sections,
            pending: Vec::new(),
        };
        Ok(Self {
            client,
            grant: Some(grant),
            batch: Some(batch),
            scope,
            revision: slot.revision,
            expires: slot.expires,
        })
    }
}

impl Store for Remote {
    fn grant(&mut self, edition: Edition) -> Result<Option<Grant>, Error> {
        if edition != self.scope.edition {
            return Err(Error::Denied);
        }
        self.grant.take().map(Some).ok_or(Error::Mismatch)
    }

    fn read(&mut self, scope: Scope) -> Result<Batch, Error> {
        if scope != self.scope {
            return Err(Error::Denied);
        }
        self.batch.take().ok_or(Error::Mismatch)
    }

    fn stage(
        &mut self,
        scope: Scope,
        revision: NonZeroU64,
        deadline: u64,
        parts: &[String],
    ) -> Result<bool, Error> {
        if scope != self.scope || revision != self.revision || deadline != self.expires {
            return Err(Error::Mismatch);
        }
        self.client.stage(parts).map_err(|_| Error::Unavailable)
    }
}

fn cycle() -> Result<Outcome, Error> {
    let mut client = Client::from_env().map_err(|_| Error::Denied)?;
    let Some(slot) = client.fetch().map_err(|_| Error::Unavailable)? else {
        return Ok(Outcome::Empty);
    };
    let mut remote = Remote::new(client, slot)?;
    let edition = remote.scope.edition;
    tick(&mut remote, edition, || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(u64::MAX, |d| d.as_secs())
    })
}

pub(super) fn run() -> ExitCode {
    let (code, message) = match cycle() {
        Ok(Outcome::Staged(_)) => (0, "test digest staged by TOR"),
        Ok(Outcome::AlreadyStaged) => (0, "test digest already staged"),
        Ok(Outcome::Empty | Outcome::Deferred) => (2, "no test digest due"),
        Err(_) => (1, "test digest unconfirmed; check TOR before retry"),
    };
    println!("panda-admin: {message}");
    ExitCode::from(code)
}
