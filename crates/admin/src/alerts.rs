//! PANDA-ADMIN-01. Evaluate one TOR-owned alert subscription against one sample.
//! Never acknowledge an observation independently of its notification intent.
mod signal;
pub use signal::Signal;

use crate::{Error, Report};
use panda_core::{
    commands::{validate_text, COMMANDS},
    delivery::Endpoint,
    Profile,
};
use std::num::NonZeroU64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    pub endpoint: Endpoint,
    pub recipient: NonZeroU64,
    pub binding_revision: NonZeroU64,
    pub policy_revision: NonZeroU64,
    pub subscription: NonZeroU64,
    pub signal: Signal,
    pub window_minutes: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Immediate,
    Digest,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub stream: Stream,
    pub warning: u64,
    pub critical: u64,
    pub clear: u64,
    pub warning_route: Route,
}

pub struct Observation {
    pub stream: Stream,
    pub sequence: NonZeroU64,
    pub observed_at: u64,
    pub expires_at: u64,
    pub report: Report,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Warning,
    Critical,
    Escalated,
    Recovered,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Incident {
    pub opened_at: u64,
    pub critical: bool,
    pub repeats: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    pub policy: Policy,
    pub sequence: NonZeroU64,
    pub observed_at: u64,
    pub active: Option<Incident>,
}

pub struct Subscription {
    pub policy: Policy,
    pub valid_until: u64,
    pub previous: Option<Checkpoint>,
}

pub struct Notice {
    pub change: Change,
    pub route: Route,
    pub text: String,
}

/// Load only a currently permitted subscription with affirmative consent.
/// Commit must atomically recheck expiry, rights, binding, policy and the
/// previous sequence before storing both the cursor and optional intent.
/// An unknown outcome requires reloading the authoritative checkpoint.
pub trait Store {
    fn load(&mut self, stream: Stream) -> Result<Subscription, Error>;
    fn commit(
        &mut self,
        previous: Option<NonZeroU64>,
        next: Checkpoint,
        deadline: u64,
        notice: Option<Notice>,
    ) -> Result<(), Error>;
}

impl Policy {
    pub(crate) fn levels(&self, value: u64) -> Result<(bool, bool, bool), Error> {
        let low = self.stream.signal == Signal::CertificatesDaysLeft;
        let (clear, warn, critical) = (self.clear, self.warning, self.critical);
        if low && critical < warn && warn < clear {
            return Ok((value >= clear, value <= warn, value <= critical));
        }
        if !low && clear < warn && warn < critical {
            return Ok((value <= clear, value >= warn, value >= critical));
        }
        Err(Error::Mismatch)
    }

    fn advance(
        &self,
        active: &mut Option<Incident>,
        value: u64,
        at: u64,
    ) -> Result<Option<Change>, Error> {
        let (clear, warn, critical) = self.levels(value)?;
        match active {
            Some(_) if clear => {
                *active = None;
                Ok(Some(Change::Recovered))
            }
            Some(open) if critical && !open.critical => {
                open.critical = true;
                Ok(Some(Change::Escalated))
            }
            Some(open) => {
                if warn {
                    open.repeats = open.repeats.saturating_add(1);
                }
                Ok(None)
            }
            None if warn => {
                *active = Some(Incident {
                    opened_at: at,
                    critical,
                    repeats: 0,
                });
                Ok(Some(if critical {
                    Change::Critical
                } else {
                    Change::Warning
                }))
            }
            None => Ok(None),
        }
    }

    pub(crate) fn notice(
        &self,
        observation: &Observation,
        change: Change,
        label: &str,
        value: u64,
        incident: Incident,
    ) -> Result<Notice, Error> {
        let feature = observation.report.feature();
        let title = COMMANDS
            .iter()
            .find(|cmd| cmd.profile == Profile::Admin && cmd.feature == feature)
            .ok_or(Error::Mismatch)?
            .title;
        let (headline, threshold) = match change {
            Change::Warning => ("Предупреждение", self.warning),
            Change::Critical => ("Критический уровень", self.critical),
            Change::Escalated => ("Рост до критического уровня", self.critical),
            Change::Recovered => ("Восстановление", self.clear),
        };
        let route = if incident.critical {
            Route::Immediate
        } else {
            self.warning_route
        };
        let duration = observation.observed_at - incident.opened_at;
        let mut text = format!("{headline} · {title}\n{label}: {value}\nПорог: {threshold}");
        if self.stream.window_minutes > 0 {
            text.push_str(&format!("\nПериод: {} мин.", self.stream.window_minutes));
        }
        if matches!(change, Change::Recovered | Change::Escalated) {
            text.push_str(&format!(
                "\nПрошло: {duration} с\nПовторных превышений: {}",
                incident.repeats
            ));
        }
        validate_text(&text).map_err(|_| Error::Mismatch)?;
        Ok(Notice {
            change,
            route,
            text,
        })
    }
}

/// A missing measurement advances ordering only. It never signals recovery.
pub fn process(
    store: &mut impl Store,
    observation: &Observation,
    now: impl Fn() -> u64,
) -> Result<Option<Change>, Error> {
    let stream = observation.stream;
    let start = now();
    if stream.endpoint.scope.profile != Profile::Admin
        || stream.endpoint.bot_id.get() > 9_007_199_254_740_991
        || stream.recipient.get() > 9_007_199_254_740_991
    {
        return Err(Error::Denied);
    }
    if observation.observed_at == 0
        || observation.observed_at > start
        || observation.expires_at <= start
    {
        return Err(Error::Stale);
    }
    let subscription = store.load(stream)?;
    let policy = subscription.policy;
    if policy.stream != stream {
        return Err(Error::Mismatch);
    }
    let previous = subscription.previous;
    if let Some(old) = previous {
        if old.policy != policy || old.active.is_some_and(|i| i.opened_at > old.observed_at) {
            return Err(Error::Mismatch);
        }
        if observation.sequence <= old.sequence {
            return Ok(None);
        }
        if observation.observed_at < old.observed_at {
            return Err(Error::Stale);
        }
    }
    let deadline = observation.expires_at.min(subscription.valid_until);
    if deadline <= start {
        return Err(Error::Stale);
    }
    observation.report.validate()?;
    policy.levels(0)?;
    if matches!(observation.report, Report::Vps { .. }) && policy.critical > 100 {
        return Err(Error::Mismatch);
    }
    let (label, value) = stream.signal.read(&observation.report)?;
    let before = previous.and_then(|c| c.active);
    let mut next = Checkpoint {
        policy,
        sequence: observation.sequence,
        observed_at: observation.observed_at,
        active: before,
    };
    let mut notice = None;
    if let Some(value) = value {
        if let Some(change) = policy.advance(&mut next.active, value, observation.observed_at)? {
            let incident = next.active.or(before).ok_or(Error::Mismatch)?;
            notice = Some(policy.notice(observation, change, label, value, incident)?);
        }
    }
    let result = notice.as_ref().map(|n| n.change);
    let finished = now();
    if finished < start || finished >= deadline {
        return Err(Error::Stale);
    }
    store.commit(previous.map(|c| c.sequence), next, deadline, notice)?;
    Ok(result)
}

#[cfg(test)]
mod tests;
