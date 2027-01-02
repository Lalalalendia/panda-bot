//! F59: record an explicit private challenge decision, never execute an action.
//! The original code stays in the encrypted inbox. TOR verifies it and
//! atomically records the decision under the exact challenge and actor.
use crate::{commands::private_message, delivery::Endpoint, inbox::Update};
use std::num::NonZeroU64;

const MAX_ID: u64 = 9_007_199_254_740_991;
/// Provisional test ceiling. TOR may require a shorter expiry.
const MAX_LIFETIME: u64 = 300;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub endpoint: Endpoint,
    pub actor: u64,
    pub update: u64,
    pub message_at: u64,
    pub decision: Decision,
}

/// Opaque references only, not a browser session credential or code.
/// TOR binds the password proof and canonical intent to these exact values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    pub request: Request,
    pub challenge: NonZeroU64,
    pub account: NonZeroU64,
    pub browser_session: NonZeroU64,
    pub binding_revision: NonZeroU64,
    pub policy_revision: NonZeroU64,
    pub operation: NonZeroU64,
    pub resource: NonZeroU64,
    pub resource_revision: NonZeroU64,
    pub intent_digest: [u8; 32],
    pub issued_at: u64,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Denied,
    Stale,
    Mismatch,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recorded {
    Recorded,
    AlreadyRecorded,
}

pub struct Receipt {
    pub fence: Fence,
    pub outcome: Recorded,
}

/// Only a protected TOR adapter can implement this contract. The read
/// verifies the persisted original event and code, fresh session, binding,
/// policy and rate limit. It must not trust a caller-supplied identity/code.
/// The write atomically rechecks the full fence, source and one-time code,
/// deduplicates this exact update, and records the explicit decision/audit.
/// It MUST NOT perform or authorize execution of the underlying operation.
pub trait Authority {
    fn grant(&mut self, request: Request) -> Result<Fence, Error>;
    fn record(&mut self, fence: Fence) -> Result<Receipt, Error>;
}

fn canonical_code(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 43
        && bytes[..42]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && matches!(
            bytes[42],
            b'A' | b'E'
                | b'I'
                | b'M'
                | b'Q'
                | b'U'
                | b'Y'
                | b'c'
                | b'g'
                | b'k'
                | b'o'
                | b's'
                | b'w'
                | b'0'
                | b'4'
                | b'8'
        )
}

// Explicit separate actions, not a generic button approval or a menu grant.
// Neither the clear code nor its digest is returned to the adapter here.
fn decision(text: &str) -> Result<Decision, Error> {
    let (action, code) = if let Some(value) = text.strip_prefix("/confirm_action ") {
        (Decision::Approve, value)
    } else if let Some(value) = text.strip_prefix("/reject_action ") {
        (Decision::Reject, value)
    } else {
        return Err(Error::Invalid);
    };
    if !canonical_code(code) {
        return Err(Error::Invalid);
    }
    Ok(action)
}

pub fn handle(
    endpoint: Endpoint,
    update: &Update,
    authority: &mut impl Authority,
    now: impl Fn() -> u64,
) -> Result<Recorded, Error> {
    if endpoint.bot_id.get() > MAX_ID {
        return Err(Error::Denied);
    }
    let input = private_message(update).map_err(|_| Error::Denied)?;
    let started = now();
    if input.date > started || started - input.date >= MAX_LIFETIME {
        return Err(Error::Stale);
    }
    let request = Request {
        endpoint,
        actor: input.actor,
        update: update.id,
        message_at: input.date,
        decision: decision(&input.text)?,
    };
    let grant = authority.grant(request)?;
    if grant.request != request || grant.intent_digest == [0; 32] {
        return Err(Error::Mismatch);
    }
    let checked = now();
    if checked < started
        || grant.issued_at == 0
        || grant.issued_at > input.date
        || grant.expires_at <= checked
        || grant.expires_at > grant.issued_at.saturating_add(MAX_LIFETIME)
        || checked - started >= MAX_LIFETIME
    {
        return Err(Error::Stale);
    }
    let receipt = authority.record(grant)?;
    if receipt.fence != grant {
        // A malformed/lost receipt is not a rejection and must not lead to
        // a blind retry. Reconcile this update with TOR's durable audit.
        return Err(Error::Mismatch);
    }
    Ok(receipt.outcome)
}

#[cfg(test)]
mod tests;
