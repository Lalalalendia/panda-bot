//! CORE-008. The poller never derives its next request offset from RAM alone.
use crate::delivery::Endpoint;
use std::num::NonZeroU64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PollError {
    Conflict,
    Unavailable,
    InvalidBatch,
    WebhookActive,
}

pub struct Update {
    pub id: u64,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub endpoint: Endpoint,
    pub generation: NonZeroU64,
    pub offset: u64,
}

pub trait Inbox {
    /// Read the committed offset under the active poller's fencing generation.
    fn cursor(&self, endpoint: Endpoint) -> Result<Cursor, PollError>;
    /// One transaction checks generation and previous offset, inserts unique
    /// (endpoint, update_id) rows, and advances the cursor, or rolls back all.
    fn commit(&mut self, previous: Cursor, batch: &[Update], next: u64) -> Result<(), PollError>;
}

pub trait Poller {
    fn endpoint(&self) -> Endpoint;
    fn webhook_active(&mut self) -> Result<bool, PollError>;
    fn updates(&mut self, offset: u64, limit: u8) -> Result<Vec<Update>, PollError>;
}

pub fn poll(inbox: &mut impl Inbox, poller: &mut impl Poller) -> Result<usize, PollError> {
    const LIMIT: u8 = 50;
    let endpoint = poller.endpoint();
    let cursor = inbox.cursor(endpoint)?;
    if cursor.endpoint != endpoint || cursor.offset > i64::MAX as u64 {
        return Err(PollError::Conflict);
    }
    if poller.webhook_active()? {
        return Err(PollError::WebhookActive);
    }
    let batch = poller.updates(cursor.offset, LIMIT)?;
    if batch.len() > usize::from(LIMIT) {
        return Err(PollError::InvalidBatch);
    }
    let mut next = cursor.offset;
    let mut remaining = 8 * 1024 * 1024;
    for update in &batch {
        if update.id < next
            || update.id >= i64::MAX as u64
            || update.payload.is_empty()
            || update.payload.len() > remaining
        {
            return Err(PollError::InvalidBatch);
        }
        remaining -= update.payload.len();
        next = update.id + 1;
    }
    // Even an empty poll releases its generation and records liveness.
    // Its next offset remains the last committed one.
    inbox.commit(cursor, &batch, next)?;
    Ok(batch.len())
}
