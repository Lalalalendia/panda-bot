//! PROMO-BOOK-006: voluntary private spoiler formatting.
//! No message scanning, raw debug output, automatic delete or repost.

use crate::{
    book_card::{CAPTION_LIMIT, TEXT_LIMIT},
    community::{ChatKind, Scope},
    community_settings::Snapshot,
};

const MAX_DRAFT_AGE: u64 = 900;
const MAX_ENTITIES: usize = 64;
const MAX_TEXT_BYTES: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraftIdentity {
    pub environment: u64,
    pub bot_id: i64,
    pub actor_id: i64,
    pub id: u64,
    pub revision: u64,
    pub created_at: u64,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub offset: usize,
    pub length: usize,
}

/// Only opaque validated media references. No arbitrary URL or raw media.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    None,
    Photo { reference: u64, validated: bool },
    Video { reference: u64, validated: bool },
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    PrivateOnly,
    Unauthorized,
    Invalid,
    Expired,
    InvalidEntities,
    OverLimit,
    UnsupportedMedia,
    WrongScope,
    Stale,
    AlreadyUsed,
}

/// No Debug or serialization implementation: raw draft is transient.
pub struct PrivateInput<'a> {
    pub identity: DraftIdentity,
    pub private_chat: bool,
    pub explicit_request: bool,
    pub text: &'a str,
    /// Optional exact UTF-16 spans, which must cover the entire story.
    pub spans: &'a [Span],
    pub media: Media,
}

/// Only the final trusted typed transport may read the original text.
/// The entire text has spoiler entities; preview/log only metadata.
pub struct Masked<'a> {
    identity: DraftIdentity,
    text: &'a str,
    spans: Vec<Span>,
    media: Media,
}

impl Masked<'_> {
    pub fn identity(&self) -> DraftIdentity {
        self.identity
    }

    pub fn text_for_transport(&self) -> &str {
        self.text
    }

    pub fn entities(&self) -> &[Span] {
        &self.spans
    }

    pub fn media(&self) -> Media {
        self.media
    }

    pub fn media_has_spoiler(&self) -> bool {
        !matches!(self.media, Media::None)
    }
}

fn check_identity(id: DraftIdentity, now: u64) -> Result<(), Denial> {
    if id.environment == 0
        || id.bot_id <= 0
        || id.actor_id <= 0
        || id.id == 0
        || id.revision == 0
        || id.expires_at <= id.created_at
        || id.expires_at - id.created_at > MAX_DRAFT_AGE
    {
        return Err(Denial::Invalid);
    }
    if now < id.created_at || now >= id.expires_at {
        return Err(Denial::Expired);
    }
    Ok(())
}

fn boundaries(text: &str) -> Vec<usize> {
    let mut result = vec![0];
    let mut offset = 0;
    for c in text.chars() {
        offset += c.len_utf16();
        result.push(offset);
    }
    result
}

fn verify_spans(spans: &[Span], boundaries: &[usize], total: usize) -> Result<(), Denial> {
    if spans.len() > MAX_ENTITIES {
        return Err(Denial::InvalidEntities);
    }
    let mut cursor = 0;
    for span in spans {
        if span.offset != cursor || span.length == 0 {
            return Err(Denial::InvalidEntities);
        }
        let end = span
            .offset
            .checked_add(span.length)
            .ok_or(Denial::InvalidEntities)?;
        if boundaries.binary_search(&end).is_err() {
            return Err(Denial::InvalidEntities);
        }
        cursor = end;
    }
    if cursor != total {
        return Err(Denial::InvalidEntities);
    }
    Ok(())
}

/// Reject group input without quoting it. No HTML/Markdown interpretation:
/// use native spoiler entities, and disable link previews at transport.
pub fn prepare_private(input: PrivateInput<'_>, now: u64) -> Result<Masked<'_>, Denial> {
    if !input.private_chat {
        return Err(Denial::PrivateOnly);
    }
    if !input.explicit_request {
        return Err(Denial::Unauthorized);
    }
    check_identity(input.identity, now)?;
    let limit = match input.media {
        Media::None => TEXT_LIMIT,
        Media::Photo {
            reference,
            validated,
        }
        | Media::Video {
            reference,
            validated,
        } if reference > 0 && validated => CAPTION_LIMIT,
        _ => return Err(Denial::UnsupportedMedia),
    };
    if input.text.len() > MAX_TEXT_BYTES || input.text.encode_utf16().count() > limit {
        return Err(Denial::OverLimit);
    }
    if input.text.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) || (input.media == Media::None && input.text.trim().is_empty())
    {
        return Err(Denial::Invalid);
    }
    if input.spans.len() > MAX_ENTITIES {
        return Err(Denial::InvalidEntities);
    }
    let boundaries = boundaries(input.text);
    let total = boundaries.last().copied().unwrap_or(0);
    let spans = if input.spans.is_empty() && total > 0 {
        vec![Span {
            offset: 0,
            length: total,
        }]
    } else {
        input.spans.to_vec()
    };
    verify_spans(&spans, &boundaries, total)?;
    Ok(Masked {
        identity: input.identity,
        text: input.text,
        spans,
        media: input.media,
    })
}

/// Current authorization must attest explicit consent to this exact private
/// draft revision and exact target, including media and spoiler spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    pub draft: DraftIdentity,
    pub scope: Scope,
    pub thread_id: Option<u64>,
    pub community_revision: u64,
    pub actor_id: i64,
    pub kind: ChatKind,
    pub confirmed_exact: bool,
    pub module_enabled: bool,
    pub actor_allowed: bool,
    pub bot_can_send: bool,
    pub unused: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Reference-only proposal, no raw text and no original-message mutation.
/// TOR atomically consumes consent and fences the single delivery intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicationPlan {
    pub draft: DraftIdentity,
    pub scope: Scope,
    pub thread_id: Option<u64>,
    pub community_revision: u64,
}

pub fn plan_publication(
    snapshot: &Snapshot,
    masked: &Masked<'_>,
    consent: Consent,
    now: u64,
) -> Result<PublicationPlan, Denial> {
    check_identity(masked.identity, now)?;
    if consent.scope != snapshot.scope
        || consent.scope.environment != masked.identity.environment
        || consent.scope.bot_id != masked.identity.bot_id
        || consent.scope.chat_id >= 0
        || consent.actor_id != masked.identity.actor_id
        || consent.draft != masked.identity
    {
        return Err(Denial::WrongScope);
    }
    if consent.thread_id == Some(0)
        || (consent.thread_id.is_some() && consent.kind != ChatKind::Supergroup)
    {
        return Err(Denial::Invalid);
    }
    if consent.community_revision != snapshot.revision
        || consent.observed_at < masked.identity.created_at
        || consent.observed_at > now
        || now >= consent.valid_until
    {
        return Err(Denial::Stale);
    }
    if !snapshot.connected
        || !consent.module_enabled
        || !consent.confirmed_exact
        || !consent.actor_allowed
        || !consent.bot_can_send
    {
        return Err(Denial::Unauthorized);
    }
    if !consent.unused {
        return Err(Denial::AlreadyUsed);
    }
    Ok(PublicationPlan {
        draft: masked.identity,
        scope: consent.scope,
        thread_id: consent.thread_id,
        community_revision: consent.community_revision,
    })
}
