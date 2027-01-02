//! F20: owner-only preflight of a document already stored in the inbox.
//! No file download, archive expansion, publication or raw capability URL.
use crate::{safe_id, site::label, valid_endpoint, Context, Error, Request, MAX_AGE};
use panda_core::{commands::private_document, delivery::Endpoint, inbox::Update};
use std::num::NonZeroU64;

/// Provisional upper bound for declared metadata, not a Telegram upload
/// entitlement. The TOR/Worker adapter must impose its own lower actual cap.
pub const MAX_DECLARED_BYTES: u64 = 30_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Txt,
    Markdown,
    Docx,
    Zip,
}

impl Format {
    fn parse(name: &str, mime: Option<&str>) -> Result<Self, Error> {
        label(name)?;
        if name.starts_with('.') || name.trim() != name || name.contains(['/', '\\', ':']) {
            return Err(Error::Invalid);
        }
        let (stem, extension) = name.rsplit_once('.').ok_or(Error::Invalid)?;
        if stem.trim().is_empty() || stem.ends_with('.') {
            return Err(Error::Invalid);
        }
        let (format, allowed): (Self, &[&str]) = match extension.to_ascii_lowercase().as_str() {
            "txt" => (Self::Txt, &["text/plain"]),
            "md" => (Self::Markdown, &["text/plain", "text/markdown"]),
            "docx" => (
                Self::Docx,
                &["application/vnd.openxmlformats-officedocument.wordprocessingml.document"],
            ),
            "zip" => (
                Self::Zip,
                &["application/zip", "application/x-zip-compressed"],
            ),
            _ => return Err(Error::Invalid),
        };
        if mime
            .is_some_and(|value| value != "application/octet-stream" && !allowed.contains(&value))
        {
            return Err(Error::Invalid);
        }
        Ok(format)
    }
}

/// Server-selected, active, exact owner-only import target. An adapter must
/// derive this from the persisted actor's explicit selection, never a caption.
pub struct Grant {
    pub context: Context,
    pub book_id: u64,
    pub selection_revision: NonZeroU64,
    pub book_revision: NonZeroU64,
    pub owner: bool,
    pub expires_at: u64,
    pub max_bytes: u64,
}

pub struct Preflight {
    pub context: Context,
    pub book_id: u64,
    pub selection_revision: NonZeroU64,
    pub book_revision: NonZeroU64,
    pub expires_at: u64,
    pub format: Format,
    pub declared_bytes: u64,
}

pub trait Authority {
    fn grant(&mut self, request: Request) -> Result<Grant, Error>;
    /// Atomically register one preview-only request against the original
    /// inbox update and revisions. No download or chapter write is authorized
    /// by this type; later TOR validation must inspect the actual bytes.
    fn stage_preview(&mut self, request: &Preflight) -> Result<(), Error>;
}

pub fn prepare(
    endpoint: Endpoint,
    update: &Update,
    authority: &mut impl Authority,
    now: impl Fn() -> u64,
) -> Result<(), Error> {
    if !valid_endpoint(endpoint) {
        return Err(Error::Denied);
    }
    let document = private_document(update).map_err(|_| Error::Invalid)?;
    let started = now();
    if document.date > started || started - document.date >= MAX_AGE {
        return Err(Error::Stale);
    }
    let format = Format::parse(&document.filename, document.mime.as_deref())?;
    if document.declared_bytes > MAX_DECLARED_BYTES {
        return Err(Error::Invalid);
    }
    let request = Request {
        endpoint,
        actor: document.actor,
        update: update.id,
    };
    let grant = authority.grant(request)?;
    if grant.context.request != request || !safe_id(grant.book_id) {
        return Err(Error::Mismatch);
    }
    if !grant.context.viewer.bound() || !grant.owner {
        return Err(Error::Denied);
    }
    if grant.max_bytes == 0 || document.declared_bytes > grant.max_bytes {
        return Err(Error::Invalid);
    }
    let expires_at = grant.expires_at.min(document.date.saturating_add(MAX_AGE));
    let finished = now();
    if finished < started || finished >= expires_at {
        return Err(Error::Stale);
    }
    authority.stage_preview(&Preflight {
        context: grant.context,
        book_id: grant.book_id,
        selection_revision: grant.selection_revision,
        book_revision: grant.book_revision,
        expires_at,
        format,
        declared_bytes: document.declared_bytes,
    })
}

#[cfg(test)]
mod tests;
