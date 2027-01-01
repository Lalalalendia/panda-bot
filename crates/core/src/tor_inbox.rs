//! CORE-002/008. Scoped client for the authenticated TOR inbox API.
//! Transport and server authentication are separate from this client.
use crate::delivery::Endpoint;
use crate::inbox::{
    checked_next_offset, valid_cursor, valid_endpoint, Cursor, Inbox, PollError, Update,
};

/// Opaque credential provisioned for one service principal. Never log its
/// contents. Format checking is not authentication: TOR must verify the key.
pub struct ServiceCredential(String);

impl ServiceCredential {
    pub fn new(value: String) -> Result<Self, PollError> {
        if !(32..=256).contains(&value.len())
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(PollError::Unauthorized);
        }
        Ok(Self(value))
    }

    /// For the authenticated transport only. Do not copy into payloads or logs.
    pub fn bearer_value(&self) -> &str {
        &self.0
    }
}

/// Exactly two permitted inbox operations; no generic request/SQL interface.
/// Implementations must authenticate every request, bound time and response
/// size, and never retry a claim or commit after an uncertain network outcome.
/// TOR derives and verifies scope from the authenticated principal, not the
/// supplied endpoint. The commit result echoes the committed generation and
/// offset. The server independently derives the new offset from the batch.
pub trait TorInboxTransport {
    fn claim(
        &self,
        credential: &ServiceCredential,
        endpoint: Endpoint,
    ) -> Result<Cursor, PollError>;

    fn commit(
        &self,
        credential: &ServiceCredential,
        previous: Cursor,
        batch: &[Update],
    ) -> Result<Cursor, PollError>;
}

/// One client belongs to exactly one bot, profile and environment. It never
/// caches a cursor or retries: every cycle claims a fresh server-side lease.
pub struct TorInbox<T> {
    endpoint: Endpoint,
    credential: ServiceCredential,
    transport: T,
}

impl<T: TorInboxTransport> TorInbox<T> {
    pub fn new(
        endpoint: Endpoint,
        credential: ServiceCredential,
        transport: T,
    ) -> Result<Self, PollError> {
        if !valid_endpoint(endpoint) {
            return Err(PollError::Conflict);
        }
        Ok(Self {
            endpoint,
            credential,
            transport,
        })
    }
}

impl<T: TorInboxTransport> Inbox for TorInbox<T> {
    fn cursor(&self, endpoint: Endpoint) -> Result<Cursor, PollError> {
        if endpoint != self.endpoint {
            return Err(PollError::Conflict);
        }
        let cursor = self.transport.claim(&self.credential, self.endpoint)?;
        if !valid_cursor(cursor, self.endpoint) {
            return Err(PollError::Protocol);
        }
        Ok(cursor)
    }

    fn commit(&mut self, previous: Cursor, batch: &[Update], next: u64) -> Result<(), PollError> {
        if !valid_cursor(previous, self.endpoint) {
            return Err(PollError::Conflict);
        }
        if checked_next_offset(previous.offset, batch)? != next {
            return Err(PollError::InvalidBatch);
        }
        let committed = self.transport.commit(&self.credential, previous, batch)?;
        if !valid_cursor(committed, self.endpoint)
            || committed.generation != previous.generation
            || committed.offset != next
        {
            // A malformed or misrouted response does not imply rollback. Never
            // replay this batch from RAM; the next cycle claims TOR's cursor.
            return Err(PollError::Protocol);
        }
        Ok(())
    }
}
