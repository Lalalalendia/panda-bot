//! PANDA-TOR-01. Read-only private command handling; TOR owns authorization.
pub mod import_preview;
pub mod notices;
pub mod reader;
mod site;
pub mod translator;
pub use site::Site;

use panda_core::{
    commands::{menu, private_message, resolve, validate_text, Chat, Invocation},
    delivery::Endpoint,
    inbox::Update,
    Profile,
};
use reader::{Projection, Query, ReadCommand};
use std::num::NonZeroU64;

const MAX_ID: u64 = 9_007_199_254_740_991;
const MAX_AGE: u64 = 300;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub endpoint: Endpoint,
    pub actor: u64,
    pub update: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    Guest,
    Bound { binding_revision: NonZeroU64 },
}

impl Viewer {
    pub(crate) fn bound(self) -> bool {
        matches!(self, Self::Bound { .. })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub request: Request,
    pub viewer: Viewer,
    pub policy_revision: NonZeroU64,
}

pub struct Grant {
    pub context: Context,
    pub expires_at: u64,
    pub commands: Vec<ReadCommand>,
}

pub struct Snapshot {
    pub context: Context,
    pub query: Query,
    pub evidence: NonZeroU64,
    pub observed_at: u64,
    pub expires_at: u64,
    pub projection: Projection,
}

pub enum ResponseKind {
    Menu(Vec<ReadCommand>),
    Answer { query: Query, evidence: NonZeroU64 },
}

pub struct Response {
    pub context: Context,
    pub kind: ResponseKind,
    pub expires_at: u64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Denied,
    Invalid,
    Mismatch,
    Stale,
    Unavailable,
}

/// The protected TOR adapter resolves the authenticated inbox identity.
/// Final stage must recheck the binding, policy, evidence and query inside
/// idempotent staging of the original update. No direct send or mutation.
pub trait Authority {
    fn grant(&mut self, request: Request) -> Result<Grant, Error>;
    fn read(&mut self, context: Context, query: &Query) -> Result<Snapshot, Error>;
    fn stage(&mut self, response: &Response) -> Result<(), Error>;
}

pub(crate) fn safe_id(id: u64) -> bool {
    (1..=MAX_ID).contains(&id)
}

pub(crate) fn valid_endpoint(endpoint: Endpoint) -> bool {
    endpoint.scope.profile == Profile::Tor && safe_id(endpoint.bot_id.get())
}

pub(crate) fn fresh(observed: u64, expires: u64, now: u64) -> bool {
    observed > 0 && observed <= now && now < expires && now - observed <= MAX_AGE
}

/// Only original private human messages enter this first adapter.
/// Public group commands need a separate safe group response contract.
pub fn handle(
    endpoint: Endpoint,
    bot_name: &str,
    update: &Update,
    site: &Site,
    authority: &mut impl Authority,
    now: impl Fn() -> u64,
) -> Result<(), Error> {
    if !valid_endpoint(endpoint) {
        return Err(Error::Denied);
    }
    let input = private_message(update).map_err(|_| Error::Denied)?;
    let started = now();
    if input.date > started || started - input.date >= MAX_AGE {
        return Err(Error::Stale);
    }
    let request = Request {
        endpoint,
        actor: input.actor,
        update: update.id,
    };
    let grant = authority.grant(request)?;
    let context = grant.context;
    if context.request != request
        || grant.commands.len() > ReadCommand::ALL.len()
        || grant.commands.iter().enumerate().any(|(index, command)| {
            grant.commands[..index].contains(command)
                || (!context.viewer.bound() && !command.public())
        })
    {
        return Err(Error::Mismatch);
    }
    if grant.expires_at <= now() {
        return Err(Error::Stale);
    }
    let invocation = resolve(
        Profile::Tor,
        Chat::Private,
        bot_name,
        &input.text,
        |command| {
            ReadCommand::from_name(command.name).is_some_and(|id| grant.commands.contains(&id))
        },
    )
    .map_err(|_| Error::Denied)?;
    let mut expires = grant.expires_at.min(input.date.saturating_add(MAX_AGE));
    let (kind, text) = match invocation {
        Invocation::Menu => {
            let text = menu(Profile::Tor, Chat::Private, |command| {
                ReadCommand::from_name(command.name).is_some_and(|id| grant.commands.contains(&id))
            });
            if text.is_empty() {
                return Err(Error::Denied);
            }
            (
                ResponseKind::Menu(grant.commands),
                format!("{text}\n\nTOR: {}", site.home()),
            )
        }
        Invocation::Feature { command, argument } => {
            let id = ReadCommand::from_name(command.name).ok_or(Error::Denied)?;
            let query = Query::new(id, argument)?;
            let data = authority.read(context, &query)?;
            if data.context != context || data.query != query {
                return Err(Error::Mismatch);
            }
            let checked = now();
            if checked < started || !fresh(data.observed_at, data.expires_at, checked) {
                return Err(Error::Stale);
            }
            expires = expires.min(data.expires_at);
            let text = data
                .projection
                .render(site, context.viewer, &query, checked)?;
            (
                ResponseKind::Answer {
                    query,
                    evidence: data.evidence,
                },
                text,
            )
        }
    };
    let finished = now();
    if finished < started || finished >= expires {
        return Err(Error::Stale);
    }
    validate_text(&text).map_err(|_| Error::Invalid)?;
    authority.stage(&Response {
        context,
        kind,
        expires_at: expires,
        text,
    })
}

#[cfg(test)]
mod tests;
