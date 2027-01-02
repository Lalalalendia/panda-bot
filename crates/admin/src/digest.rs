//! F60 / PANDA-ADMIN-01. One authorized, calendar-aligned digest slot.
//! TOR resolves timezone transitions and owns the durable outbox.
use crate::{
    alerts::{Change, Checkpoint, Incident, Observation, Route},
    Error, Report,
};
use panda_core::{
    commands::{validate_text, COMMANDS},
    delivery::Endpoint,
    Profile,
};
use std::num::NonZeroU64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    Daily,
    Weekly,
    Monthly,
}

/// The business key excludes revisions: changing preferences cannot resend
/// an already staged edition for this recipient and period.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    pub endpoint: Endpoint,
    pub recipient: NonZeroU64,
    pub schedule: NonZeroU64,
    pub cadence: Cadence,
    pub period_start: u64,
    pub period_end: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub edition: Edition,
    pub binding_revision: NonZeroU64,
    pub policy_revision: NonZeroU64,
}

#[derive(Clone, Copy)]
pub struct Quiet {
    pub start_minute: u16,
    pub end_minute: u16,
}

pub struct Grant {
    pub scope: Scope,
    pub features: Vec<&'static str>,
    pub due_at: u64,
    pub expires_at: u64,
    pub quiet: Option<Quiet>,
    /// Current UTC offset in minutes. Expire this grant before an offset change.
    pub offset_minutes: i16,
}

pub struct Section {
    pub scope: Scope,
    pub report: Report,
    pub observed_at: u64,
    pub expires_at: u64,
}

/// Exact transition retained by TOR plus the newest incident checkpoint.
/// Recovery is eligible only for a warning already surfaced to this recipient.
pub struct Pending {
    pub event: Observation,
    pub incident: Incident,
    pub change: Change,
    pub latest: Checkpoint,
    pub surfaced: bool,
}

pub struct Batch {
    pub scope: Scope,
    pub revision: NonZeroU64,
    pub sections: Vec<Section>,
    pub pending: Vec<Pending>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Deferred,
    Empty,
    AlreadyStaged,
    Staged(usize),
}

pub trait Store {
    /// None means this exact edition was already staged. Denials are errors.
    fn grant(&mut self, edition: Edition) -> Result<Option<Grant>, Error>;
    fn read(&mut self, scope: Scope) -> Result<Batch, Error>;
    /// Atomically recheck scope, consent, features, time, latest alert state
    /// and batch revision. Insert all ordered parts or none. False on replay.
    fn stage(
        &mut self,
        scope: Scope,
        revision: NonZeroU64,
        deadline: u64,
        parts: &[String],
    ) -> Result<bool, Error>;
}

impl Grant {
    fn due(&self, now: u64) -> Result<bool, Error> {
        let edition = self.scope.edition;
        if self.due_at < edition.period_end
            || self.due_at >= self.expires_at
            || !(-720..=840).contains(&self.offset_minutes)
            || self.features.len() > Report::FEATURES.len()
        {
            return Err(Error::Mismatch);
        }
        if now >= self.expires_at {
            return Err(Error::Stale);
        }
        if now < self.due_at {
            return Ok(false);
        }
        let Some(quiet) = self.quiet else {
            return Ok(true);
        };
        let (from, to) = (quiet.start_minute, quiet.end_minute);
        if from >= 1440 || to >= 1440 || from == to {
            return Err(Error::Mismatch);
        }
        let utc = (now / 60 % 1440) as i32;
        let local = (utc + i32::from(self.offset_minutes)).rem_euclid(1440) as u16;
        Ok(if from < to {
            !(from..to).contains(&local)
        } else {
            local >= to && local < from
        })
    }

    fn title(&self, report: &Report) -> Result<&'static str, Error> {
        if !self.features.contains(&report.feature()) {
            return Err(Error::Denied);
        }
        COMMANDS
            .iter()
            .find(|c| c.profile == Profile::Admin && c.feature == report.feature())
            .map(|c| c.title)
            .ok_or(Error::Mismatch)
    }

    fn alert(&self, item: &Pending) -> Result<Option<String>, Error> {
        let event = &item.event;
        let stream = event.stream;
        let scope = self.scope;
        let edition = scope.edition;
        let latest = item.latest;
        let policy = latest.policy;
        if stream.endpoint != edition.endpoint
            || stream.recipient != edition.recipient
            || stream.binding_revision != scope.binding_revision
            || stream.policy_revision != scope.policy_revision
            || policy.stream != stream
            || latest.sequence < event.sequence
            || latest.observed_at < event.observed_at
            || item.incident.opened_at > event.observed_at
            || !(edition.period_start..edition.period_end).contains(&event.observed_at)
        {
            return Err(Error::Mismatch);
        }
        self.title(&event.report)?;
        if policy.warning_route != Route::Digest || item.incident.critical {
            return Ok(None);
        }
        let incident = match (item.change, latest.active) {
            (Change::Warning, Some(open))
                if !open.critical && open.opened_at == item.incident.opened_at =>
            {
                open
            }
            (Change::Recovered, None) if item.surfaced => item.incident,
            _ => return Ok(None),
        };
        event.report.validate()?;
        let (label, value) = stream.signal.read(&event.report)?;
        let value = value.ok_or(Error::Mismatch)?;
        let (clear, warn, critical) = policy.levels(value)?;
        if (item.change == Change::Recovered && !clear)
            || (item.change == Change::Warning && (!warn || critical))
        {
            return Err(Error::Mismatch);
        }
        let notice = policy.notice(event, item.change, label, value, incident)?;
        Ok(Some(notice.text))
    }
}

fn append(parts: &mut Vec<String>, header: &str, block: String) -> Result<(), Error> {
    if let Some(last) = parts.last_mut() {
        let candidate = format!("{last}\n\n{block}");
        if validate_text(&candidate).is_ok() {
            *last = candidate;
            return Ok(());
        }
    }
    let part = format!("{header}\n\n{block}");
    validate_text(&part).map_err(|_| Error::Mismatch)?;
    parts.push(part);
    Ok(())
}

pub fn tick(
    store: &mut impl Store,
    edition: Edition,
    now: impl Fn() -> u64,
) -> Result<Outcome, Error> {
    if edition.endpoint.scope.profile != Profile::Admin
        || edition.endpoint.bot_id.get() > 9_007_199_254_740_991
        || edition.recipient.get() > 9_007_199_254_740_991
        || edition.period_start >= edition.period_end
    {
        return Err(Error::Denied);
    }
    let Some(grant) = store.grant(edition)? else {
        return Ok(Outcome::AlreadyStaged);
    };
    if grant.scope.edition != edition {
        return Err(Error::Mismatch);
    }
    let start = now();
    if !grant.due(start)? {
        return Ok(Outcome::Deferred);
    }
    let batch = store.read(grant.scope)?;
    if batch.scope != grant.scope
        || batch.sections.len() > Report::FEATURES.len()
        || batch.pending.len() > 128
    {
        return Err(Error::Mismatch);
    }
    let header = match edition.cadence {
        Cadence::Daily => "Panda Admin · Сводка за день",
        Cadence::Weekly => "Panda Admin · Сводка за неделю",
        Cadence::Monthly => "Panda Admin · Сводка за месяц",
    };
    let mut parts = Vec::new();
    let mut deadline = grant.expires_at;
    for (i, section) in batch.sections.iter().enumerate() {
        if section.scope != grant.scope
            || batch.sections[..i]
                .iter()
                .any(|s| s.report.feature() == section.report.feature())
        {
            return Err(Error::Mismatch);
        }
        if section.observed_at < edition.period_end || section.observed_at > start {
            return Err(Error::Stale);
        }
        deadline = deadline.min(section.expires_at);
        let title = grant.title(&section.report)?;
        let lines = section.report.lines()?;
        append(&mut parts, header, format!("{title}\n{lines}"))?;
    }
    for (i, item) in batch.pending.iter().enumerate() {
        if batch.pending[..i]
            .iter()
            .any(|p| p.event.stream == item.event.stream)
        {
            return Err(Error::Mismatch);
        }
        if let Some(text) = grant.alert(item)? {
            if item.latest.observed_at > start {
                return Err(Error::Stale);
            }
            deadline = deadline.min(item.event.expires_at);
            append(&mut parts, header, text)?;
        }
    }
    let finished = now();
    if finished < start || finished >= deadline {
        return Err(Error::Stale);
    }
    if !grant.due(finished)? {
        return Ok(Outcome::Deferred);
    }
    if parts.is_empty() {
        return Ok(Outcome::Empty);
    }
    if store.stage(grant.scope, batch.revision, deadline, &parts)? {
        Ok(Outcome::Staged(parts.len()))
    } else {
        Ok(Outcome::AlreadyStaged)
    }
}

#[cfg(test)]
mod tests;
