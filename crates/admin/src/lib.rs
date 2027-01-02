//! PANDA-ADMIN-01. Read-only private requests from the authenticated inbox.
pub mod alerts;
pub mod digest;
mod reports;
pub use reports::Report;

use panda_core::{
    commands::{menu, private_message, resolve, validate_text, Access, Chat, Invocation, COMMANDS},
    delivery::Endpoint,
    inbox::Update,
    Profile,
};
use std::num::NonZeroU64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub endpoint: Endpoint,
    pub actor: u64,
    pub update: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub request: Request,
    pub binding_revision: NonZeroU64,
    pub policy_revision: NonZeroU64,
}

pub struct Grant {
    pub context: Context,
    pub expires_at: u64,
    pub features: Vec<&'static str>,
}

pub struct Snapshot {
    pub context: Context,
    pub observed_at: u64,
    pub expires_at: u64,
    pub window_minutes: u32,
    pub report: Report,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Stale,
    Mismatch,
    Unavailable,
}

/// The TOR adapter must recheck the complete context, feature set and expiry
/// inside idempotent staging keyed by endpoint + update. Never send directly.
pub trait Authority {
    fn grant(&mut self, request: Request) -> Result<Grant, Error>;
    fn read(&mut self, context: Context, feature: &str) -> Result<Snapshot, Error>;
    fn stage(
        &mut self,
        context: Context,
        features: &[&str],
        expires_at: u64,
        text: &str,
    ) -> Result<(), Error>;
}

pub fn registry_valid() -> bool {
    let mut admin = COMMANDS.iter().filter(|c| c.profile == Profile::Admin);
    admin.clone().count() == Report::FEATURES.len()
        && admin.all(|c| {
            c.access == Access::Administrator
                && !c.group
                && !c.query
                && Profile::Admin.owns(c.feature)
        })
        && Report::FEATURES.iter().all(|feature| {
            COMMANDS
                .iter()
                .filter(|c| c.profile == Profile::Admin && c.feature == *feature)
                .count()
                == 1
        })
}

/// Clock returns trusted Unix seconds. A slow read cannot extend a grant.
pub fn handle(
    endpoint: Endpoint,
    bot_name: &str,
    update: &Update,
    authority: &mut impl Authority,
    now: impl Fn() -> u64,
) -> Result<(), Error> {
    if endpoint.scope.profile != Profile::Admin || endpoint.bot_id.get() > 9_007_199_254_740_991 {
        return Err(Error::Denied);
    }
    let input = private_message(update).map_err(|_| Error::Denied)?;
    let started = now();
    if input.date > started || started - input.date > 300 {
        return Err(Error::Stale);
    }
    let request = Request {
        endpoint,
        actor: input.actor,
        update: update.id,
    };
    let grant = authority.grant(request)?;
    let context = grant.context;
    if context.request != request || grant.features.len() > Report::FEATURES.len() {
        return Err(Error::Mismatch);
    }
    if grant.expires_at <= now() {
        return Err(Error::Stale);
    }
    let invocation = resolve(Profile::Admin, Chat::Private, bot_name, &input.text, |c| {
        grant.features.contains(&c.feature)
    })
    .map_err(|_| Error::Denied)?;
    let mut expires = grant.expires_at;
    let mut features = Vec::new();
    let text = match invocation {
        Invocation::Menu => menu(Profile::Admin, Chat::Private, |command| {
            if grant.features.contains(&command.feature) {
                features.push(command.feature);
                true
            } else {
                false
            }
        }),
        Invocation::Feature { command, .. } => {
            features.push(command.feature);
            let data = authority.read(context, command.feature)?;
            if data.context != context || data.report.feature() != command.feature {
                return Err(Error::Mismatch);
            }
            if data.observed_at == 0
                || data.observed_at > now()
                || data.observed_at >= data.expires_at
            {
                return Err(Error::Stale);
            }
            expires = expires.min(data.expires_at);
            let period = match data.window_minutes {
                0 => "Текущее состояние".to_owned(),
                1440 => "За последние 24 часа".to_owned(),
                n => format!("За последние {n} мин."),
            };
            format!("{}\n{period}\n\n{}", command.title, data.report.lines()?)
        }
    };
    if features.is_empty() || validate_text(&text).is_err() {
        return Err(Error::Denied);
    }
    let finished = now();
    if finished < started || finished >= expires || finished - input.date > 300 {
        return Err(Error::Stale);
    }
    authority.stage(context, &features, expires, &text)
}

#[cfg(test)]
mod tests;
