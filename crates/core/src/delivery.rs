//! CORE-002/003. Only TOR can transition a leased reference into a handoff.
//! The network operation must never take place inside a database transaction.
use crate::Scope;
use std::num::{NonZeroI64, NonZeroU64};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub scope: Scope,
    pub bot_id: NonZeroU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub endpoint: Endpoint,
    pub intent: NonZeroU64,
    pub epoch: NonZeroU64,
    pub binding_revision: NonZeroU64,
}

/// Returned by TOR only after a committed, single-use handoff.
/// No Debug or Clone for content or destination.
pub struct Permit {
    pub lease: Lease,
    pub attempt: NonZeroU64,
    pub destination: NonZeroI64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Receipt {
    Sent(NonZeroU64),
    RateLimited(NonZeroU64),
    Blocked,
    Moved(NonZeroI64),
    Rejected,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    WrongEndpoint,
    NotAuthorized,
    Unavailable,
    InvalidPayload,
    Stale,
}

pub trait Authority {
    /// Atomically verify the lease, account, binding revision, permissions,
    /// consent, visibility and expiry. Commit the attempt BEFORE returning.
    /// On uncertain commit the same epoch must not yield another permit.
    fn begin(&mut self, lease: Lease) -> Result<Permit, Failure>;

    /// Fence by lease + attempt. An abandoned handoff is never auto-requeued.
    fn record(
        &mut self,
        lease: Lease,
        attempt: NonZeroU64,
        outcome: Receipt,
    ) -> Result<(), Failure>;
}

pub trait Gateway {
    fn endpoint(&self) -> Endpoint;
    /// Implementations must not retry on network or decoding errors.
    fn submit_telegram(&mut self, permit: Permit) -> Receipt;
}

pub struct Sender {
    endpoint: Endpoint,
    only_chat: Option<NonZeroI64>,
}

impl Sender {
    pub fn new(endpoint: Endpoint, only_chat: Option<NonZeroI64>) -> Result<Self, Failure> {
        if (endpoint.scope.environment == crate::Environment::Test) != only_chat.is_some() {
            return Err(Failure::WrongEndpoint);
        }
        Ok(Self {
            endpoint,
            only_chat,
        })
    }

    pub fn deliver(
        &self,
        lease: Lease,
        authority: &mut impl Authority,
        gateway: &mut impl Gateway,
    ) -> Result<Receipt, Failure> {
        if self.endpoint != lease.endpoint || gateway.endpoint() != self.endpoint {
            return Err(Failure::WrongEndpoint);
        }
        let permit = authority.begin(lease)?;
        if permit.lease != lease {
            return Err(Failure::Stale);
        }
        let attempt = permit.attempt;
        if self.only_chat.is_some_and(|id| id != permit.destination)
            || permit.text.trim().is_empty()
            || permit.text.len() > 16384
            || permit.text.encode_utf16().count() > 4096
        {
            authority.record(lease, attempt, Receipt::Rejected)?;
            return Err(Failure::InvalidPayload);
        }
        let outcome = gateway.submit_telegram(permit);
        authority.record(lease, attempt, outcome)?;
        Ok(outcome)
    }
}
