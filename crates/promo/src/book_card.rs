//! Offline F53 public card preview. No media retrieval or message delivery.
//! All book and cover facts come from independently authenticated adapters.

pub const CAPTION_LIMIT: usize = 1024;
pub const TEXT_LIMIT: usize = 4096;
const TITLE_LIMIT: usize = 256;
const MAX_INPUT_BYTES: usize = 65536;

/// Config-only HTTPS origin; never derive it from a request or book field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOrigin(String);

impl PublicOrigin {
    pub fn from_config(value: &str) -> Option<Self> {
        let host = value.strip_prefix("https://")?;
        if host.len() > 253 || !host.contains('.') {
            return None;
        }
        let valid_label = |label: &str| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if !host.split('.').all(valid_label)
            || host.rsplit('.').next()?.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some(Self(value.to_owned()))
    }

    pub(crate) fn origin(&self) -> &str {
        &self.0
    }

    pub(crate) fn book_url(&self, id: u64) -> String {
        format!("{}/books/{id}", self.0)
    }

    pub(crate) fn collection_url(&self, id: u64) -> String {
        format!("{}/collections/{id}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    PublicBasic,
    Private,
    Held,
    PendingDeletion,
    Deleted,
    Adult,
    ProAdult,
    Unknown,
}

/// The value is already the canonical rounded public work rating from TOR.
/// Invalid values are omitted; do not calculate a second ranking in Panda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rating {
    pub hundredths: u16,
    pub votes: u64,
}

pub struct PublicBook<'a> {
    pub id: u64,
    pub revision: u64,
    pub visibility: Visibility,
    pub canonical_url: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub published_chapters: Option<u64>,
    pub work_rating: Option<Rating>,
    pub cover_revision: Option<u64>,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoFormat {
    Jpeg,
    Png,
    Unsupported,
}

/// Opaque references resolved only by the trusted media adapter.
/// No remote URL, raw file identifier, storage key or credential is carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaReference {
    PreparedBytes(u64),
    BotCache { bot_id: i64, reference: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreparedCover {
    pub book_id: u64,
    pub revision: u64,
    pub public_verified: bool,
    pub format: PhotoFormat,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub reference: MediaReference,
}

impl PreparedCover {
    fn acceptable(self, book: &PublicBook<'_>, bot_id: i64) -> bool {
        let width = u64::from(self.width);
        let height = u64::from(self.height);
        let source_ok = match self.reference {
            MediaReference::PreparedBytes(id) => id > 0,
            MediaReference::BotCache {
                bot_id: owner,
                reference,
            } => owner == bot_id && reference > 0,
        };
        self.book_id == book.id
            && self.revision > 0
            && book.cover_revision == Some(self.revision)
            && self.public_verified
            && matches!(self.format, PhotoFormat::Jpeg | PhotoFormat::Png)
            && (1..=10_000_000).contains(&self.bytes)
            && width > 0
            && height > 0
            && width + height <= 10_000
            && width.max(height) <= 20 * width.min(height)
            && source_ok
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardMode {
    Text,
    Photo(PreparedCover),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPreview {
    book_id: u64,
    revision: u64,
    bot_id: i64,
    html: String,
    visible_units: usize,
    button_url: String,
    mode: CardMode,
}

impl CardPreview {
    pub fn book_id(&self) -> u64 {
        self.book_id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn bot_id(&self) -> i64 {
        self.bot_id
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn visible_units(&self) -> usize {
        self.visible_units
    }

    pub fn button_url(&self) -> &str {
        &self.button_url
    }

    pub fn mode(&self) -> CardMode {
        self.mode
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardError {
    InvalidIdentity,
    Unavailable,
    StaleEvidence,
    NonCanonicalLink,
    InvalidText,
    PreviewChanged,
    FallbackNotAllowed,
}

/// Reject control characters (except normal description whitespace) and
/// bidi override/isolate characters; allow normal multilingual text and emoji.
pub(crate) fn valid_text(value: &str) -> bool {
    value.len() <= MAX_INPUT_BYTES
        && value.chars().all(|c| {
            (!c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(crate) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Bound the visible text before escaping. Never split a Unicode scalar or
/// a generated entity; UTF-16 is a conservative budget for Telegram.
pub(crate) fn truncate(value: &str, budget: usize) -> String {
    if units(value) <= budget {
        return value.to_owned();
    }
    if budget == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mut remaining = budget - 1;
    for c in value.chars() {
        let size = c.len_utf16();
        if size > remaining {
            break;
        }
        result.push(c);
        remaining -= size;
    }
    result.push('…');
    result
}

pub(crate) fn escaped(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            _ => result.push(c),
        }
    }
    result
}

fn facts(book: &PublicBook<'_>) -> String {
    let mut lines = Vec::new();
    if let Some(count) = book.published_chapters {
        lines.push(format!("Опубликовано глав: {count}"));
    }
    if let Some(rating) = book.work_rating {
        if rating.votes > 0 && (100..=500).contains(&rating.hundredths) {
            let integer = rating.hundredths / 100;
            let fraction = rating.hundredths % 100;
            lines.push(format!(
                "Оценка произведения: {integer}.{fraction:02}/5 (голосов: {})",
                rating.votes
            ));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n\n{}", lines.join("\n"))
    }
}

/// Render exactly one preview. Missing or invalid media selects text before
/// any network attempt. The caller must pass HTML mode and disable link previews.
pub fn render_card(
    origin: &PublicOrigin,
    book: &PublicBook<'_>,
    bot_id: i64,
    cover: Option<PreparedCover>,
    now: u64,
) -> Result<CardPreview, CardError> {
    if book.id == 0 || book.revision == 0 || bot_id <= 0 {
        return Err(CardError::InvalidIdentity);
    }
    if book.visibility != Visibility::PublicBasic {
        return Err(CardError::Unavailable);
    }
    if book.observed_at > now || now >= book.valid_until {
        return Err(CardError::StaleEvidence);
    }
    let button_url = origin.book_url(book.id);
    if book.canonical_url != button_url {
        return Err(CardError::NonCanonicalLink);
    }
    if !valid_text(book.title) || !valid_text(book.description) || book.title.trim().is_empty() {
        return Err(CardError::InvalidText);
    }
    let mode = cover
        .filter(|value| value.acceptable(book, bot_id))
        .map_or(CardMode::Text, CardMode::Photo);
    let limit = match mode {
        CardMode::Text => TEXT_LIMIT,
        CardMode::Photo(_) => CAPTION_LIMIT,
    };
    let title = truncate(
        &book.title.split_whitespace().collect::<Vec<_>>().join(" "),
        TITLE_LIMIT,
    );
    let facts = facts(book);
    let base_units = units(&title) + units(&facts);
    let remaining = limit - base_units;
    let description = truncate(book.description.trim(), remaining.saturating_sub(2));
    let mut html = format!("<b>{}</b>", escaped(&title));
    let mut visible_units = base_units;
    if !description.is_empty() {
        html.push_str("\n\n");
        html.push_str(&escaped(&description));
        visible_units += 2 + units(&description);
    }
    html.push_str(&facts);
    Ok(CardPreview {
        book_id: book.id,
        revision: book.revision,
        bot_id,
        html,
        visible_units,
        button_url,
        mode,
    })
}

/// Re-render from freshly verified TOR facts, then compare the exact preview.
/// This does not replace the durable queue, revision or authorization fence.
pub fn revalidate_preview(approved: &CardPreview, fresh: &CardPreview) -> Result<(), CardError> {
    if approved == fresh {
        Ok(())
    } else {
        Err(CardError::PreviewChanged)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaOutcome {
    DefinitiveMediaRejection,
    DefinitiveOtherRejection,
    Unknown,
    Confirmed,
}

/// Only an authoritative media rejection permits proposing the same content
/// as text. Unknown/confirmed outcomes must never cause a duplicate post.
/// The queue must persist the rejected attempt and authorize the fallback.
pub fn fallback_preview(
    approved: &CardPreview,
    fresh: &CardPreview,
    outcome: MediaOutcome,
) -> Result<CardPreview, CardError> {
    revalidate_preview(approved, fresh)?;
    if outcome != MediaOutcome::DefinitiveMediaRejection
        || !matches!(approved.mode, CardMode::Photo(_))
    {
        return Err(CardError::FallbackNotAllowed);
    }
    let mut fallback = approved.clone();
    fallback.mode = CardMode::Text;
    Ok(fallback)
}
