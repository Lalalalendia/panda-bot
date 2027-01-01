//! F49/F50: public collection and organic ranking publication proposals.
//! Only authenticated TOR adapters may provide the source facts.

use crate::{
    autopost::{
        check_authority, check_common_policy, check_enqueue_fence, Authority, Denial,
        ExistingIntent, Policy, PostContext, Purpose, Source, Template, Trigger,
    },
    book_card::{
        escaped, truncate, units, valid_text, PublicBook, PublicOrigin, Visibility, TEXT_LIMIT,
    },
    community_settings::Selection,
};
use std::collections::BTreeSet;

pub const MAX_COLLECTION: usize = 100;
pub const MAX_RETAINED_RANK: usize = 512;
pub const MAX_SCANNED_RANK: usize = 4096;
const MAX_PREVIEW_BOOKS: usize = 5;
const MAX_RANK_AGE: u64 = 900;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankPeriod {
    Day,
    Week,
    Month,
    RetainedHistory,
}

impl RankPeriod {
    fn label(self) -> &'static str {
        match self {
            Self::Day => "24 часа",
            Self::Week => "7 дней",
            Self::Month => "30 дней",
            Self::RetainedHistory => "История учёта",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestSource {
    Collection {
        id: u64,
        revision: u64,
    },
    Ranking {
        period: RankPeriod,
        generation: u64,
        until_epoch: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestRequest {
    pub context: PostContext,
    pub source: DigestSource,
}

#[derive(Clone, Copy)]
pub struct BookEntry<'a> {
    pub book: &'a PublicBook<'a>,
    pub within_selection: bool,
}

pub struct CollectionBatch<'a> {
    pub request: DigestRequest,
    pub complete: bool,
    pub public_metadata_verified: bool,
    pub canonical_url: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub observed_at: u64,
    pub valid_until: u64,
    pub rows: &'a [BookEntry<'a>],
}

#[derive(Clone, Copy)]
pub struct RankedEntry<'a> {
    pub entry: BookEntry<'a>,
    pub rank: u32,
    pub verified_readers: u64,
    pub live_free_publication: bool,
}

/// A complete retained organic list from one TOR generation, not a partial
/// scan or editorial list. Hidden entries may carry redacted metadata.
pub struct RankBatch<'a> {
    pub request: DigestRequest,
    pub complete: bool,
    pub organic: bool,
    pub scanned_books: usize,
    pub generated_at: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub rows: &'a [RankedEntry<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleBook {
    pub id: u64,
    pub revision: u64,
    pub rank: Option<u32>,
    pub verified_readers: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestPreview {
    request: DigestRequest,
    controller_id: i64,
    template: Template,
    html: String,
    visible_units: usize,
    valid_until: u64,
    collection_url: Option<String>,
    visible: Vec<VisibleBook>,
}

impl DigestPreview {
    pub fn request(&self) -> DigestRequest {
        self.request
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn visible_units(&self) -> usize {
        self.visible_units
    }

    pub fn collection_url(&self) -> Option<&str> {
        self.collection_url.as_deref()
    }

    pub fn visible_books(&self) -> &[VisibleBook] {
        &self.visible
    }

    fn same_payload(&self, other: &Self) -> bool {
        self.request == other.request
            && self.controller_id == other.controller_id
            && self.template == other.template
            && self.html == other.html
            && self.visible_units == other.visible_units
            && self.collection_url == other.collection_url
            && self.visible == other.visible
    }
}

fn check_request(policy: &Policy, request: DigestRequest, now: u64) -> Result<(), Denial> {
    check_common_policy(policy, request.context, now)?;
    let source_ok = match request.context.key.source {
        Source::Slot {
            schedule_id,
            occurrence_id,
        } => schedule_id > 0 && occurrence_id > 0,
        Source::ManualDraft(id) => id > 0 && request.context.trigger == Trigger::Manual,
        _ => false,
    };
    let kind_ok = match (request.source, request.context.key.purpose) {
        (DigestSource::Collection { id, revision }, Purpose::Collection) => id > 0 && revision > 0,
        (
            DigestSource::Ranking {
                generation,
                until_epoch,
                ..
            },
            Purpose::Ranking,
        ) => generation > 0 && until_epoch > 0 && until_epoch % 3600 == 0 && until_epoch <= now,
        _ => false,
    };
    if !source_ok || !kind_ok {
        return Err(Denial::Invalid);
    }
    Ok(())
}

fn fresh(observed: u64, expires: u64, now: u64) -> Result<(), Denial> {
    if observed > now || now >= expires {
        Err(Denial::StaleAuthority)
    } else {
        Ok(())
    }
}

fn eligible(policy: &Policy, entry: BookEntry<'_>) -> bool {
    entry.within_selection
        && entry.book.visibility == Visibility::PublicBasic
        && !matches!(policy.community.selection, Selection::Book(id) if u64::try_from(id).ok() != Some(entry.book.id))
}

fn verify_book(origin: &PublicOrigin, book: &PublicBook<'_>, now: u64) -> Result<(), Denial> {
    fresh(book.observed_at, book.valid_until, now)?;
    if book.revision == 0
        || !valid_text(book.title)
        || book.title.trim().is_empty()
        || book.canonical_url != origin.book_url(book.id)
    {
        return Err(Denial::Invalid);
    }
    Ok(())
}

struct DigestBuilder {
    html: String,
    visible_units: usize,
    books: Vec<VisibleBook>,
    valid_until: u64,
}

impl DigestBuilder {
    fn new(template: Template, valid_until: u64) -> Self {
        Self {
            html: template.heading().to_owned(),
            visible_units: units(template.heading()),
            books: Vec::new(),
            valid_until,
        }
    }

    fn line(&mut self, text: &str, bold: bool) {
        if bold {
            self.html.push_str("<b>");
        }
        self.html.push_str(&escaped(text));
        if bold {
            self.html.push_str("</b>");
        }
        self.html.push('\n');
        self.visible_units += units(text) + 1;
    }

    fn book(&mut self, book: &PublicBook<'_>, rank: Option<u32>, readers: Option<u64>) {
        self.valid_until = self.valid_until.min(book.valid_until);
        self.books.push(VisibleBook {
            id: book.id,
            revision: book.revision,
            rank,
            verified_readers: readers,
        });
        if self.books.len() > MAX_PREVIEW_BOOKS {
            return;
        }
        let title = truncate(book.title.trim(), 256);
        let prefix = rank.map_or_else(String::new, |value| format!("{value}. "));
        let suffix = readers.map_or_else(String::new, |value| format!(" — {value}"));
        self.html.push_str(&format!(
            "{prefix}<a href=\"{}\">{}</a>{suffix}\n",
            escaped(book.canonical_url),
            escaped(&title)
        ));
        self.visible_units += units(&prefix) + units(&title) + units(&suffix) + 1;
    }

    fn finish(
        self,
        policy: &Policy,
        request: DigestRequest,
        collection_url: Option<String>,
    ) -> Result<DigestPreview, Denial> {
        if self.books.is_empty() {
            return Err(Denial::Unauthorized);
        }
        if self.visible_units > TEXT_LIMIT || self.html.len() > 16384 {
            return Err(Denial::OverLimit);
        }
        Ok(DigestPreview {
            request,
            controller_id: policy.community.controller_id,
            template: policy.template,
            html: self.html,
            visible_units: self.visible_units,
            valid_until: self.valid_until,
            collection_url,
            visible: self.books,
        })
    }
}

/// The public projection is separate from the owner's collection edit rights.
/// Filter restricted books before counting or emitting any title.
pub fn prepare_collection(
    origin: &PublicOrigin,
    policy: &Policy,
    request: DigestRequest,
    batch: &CollectionBatch<'_>,
    now: u64,
) -> Result<DigestPreview, Denial> {
    check_request(policy, request, now)?;
    if batch.request != request {
        return Err(Denial::WrongScope);
    }
    let DigestSource::Collection { id, .. } = request.source else {
        return Err(Denial::Invalid);
    };
    fresh(batch.observed_at, batch.valid_until, now)?;
    if !batch.complete || batch.rows.len() > MAX_COLLECTION {
        return Err(Denial::Invalid);
    }
    if !batch.public_metadata_verified {
        return Err(Denial::Unauthorized);
    }
    let url = origin.collection_url(id);
    if batch.canonical_url != url
        || !valid_text(batch.title)
        || batch.title.trim().is_empty()
        || !valid_text(batch.description)
    {
        return Err(Denial::Invalid);
    }
    let mut builder = DigestBuilder::new(policy.template, batch.valid_until);
    builder.line(&truncate(batch.title.trim(), 256), true);
    if !batch.description.trim().is_empty() {
        builder.line(&truncate(batch.description.trim(), 400), false);
    }
    let mut seen = BTreeSet::new();
    for &entry in batch.rows {
        if entry.book.id == 0 || !seen.insert(entry.book.id) {
            return Err(Denial::Invalid);
        }
        if eligible(policy, entry) {
            verify_book(origin, entry.book, now)?;
            builder.book(entry.book, None, None);
        }
    }
    builder.line(
        &format!(
            "Публичных книг в выбранной области: {}",
            builder.books.len()
        ),
        false,
    );
    builder.finish(policy, request, Some(url))
}

/// Accept only a fresh complete organic TOR generation; validate rather
/// than recompute ranks. Preserve global positions after live filtering.
pub fn prepare_ranking(
    origin: &PublicOrigin,
    policy: &Policy,
    request: DigestRequest,
    batch: &RankBatch<'_>,
    now: u64,
) -> Result<DigestPreview, Denial> {
    check_request(policy, request, now)?;
    if batch.request != request {
        return Err(Denial::WrongScope);
    }
    let DigestSource::Ranking {
        period,
        until_epoch,
        ..
    } = request.source
    else {
        return Err(Denial::Invalid);
    };
    fresh(batch.observed_at, batch.valid_until, now)?;
    if batch.generated_at < until_epoch
        || batch.generated_at > batch.observed_at
        || now.saturating_sub(batch.generated_at) >= MAX_RANK_AGE
    {
        return Err(Denial::StaleAuthority);
    }
    if !batch.complete
        || !batch.organic
        || batch.scanned_books > MAX_SCANNED_RANK
        || batch.rows.len() > MAX_RETAINED_RANK
        || batch.rows.len() > batch.scanned_books
    {
        return Err(Denial::Invalid);
    }
    let mut builder = DigestBuilder::new(
        policy.template,
        batch
            .valid_until
            .min(batch.generated_at.saturating_add(MAX_RANK_AGE)),
    );
    builder.line(&format!("Популярные книги TOR — {}", period.label()), true);
    builder.line("Подтверждённые уникальные читатели бесплатных глав.", false);
    builder.line("Исходные позиции TOR после фильтрации.", false);
    builder.line(&format!("Срез UTC (Unix): {until_epoch}"), false);
    let mut seen = BTreeSet::new();
    let mut previous = None;
    for (index, row) in batch.rows.iter().enumerate() {
        let book = row.entry.book;
        let order = (row.verified_readers, book.id);
        if book.id == 0
            || !seen.insert(book.id)
            || row.verified_readers < 3
            || row.rank as usize != index + 1
            || previous.is_some_and(|value| value <= order)
        {
            return Err(Denial::Invalid);
        }
        previous = Some(order);
        if row.live_free_publication && eligible(policy, row.entry) {
            verify_book(origin, book, now)?;
            builder.book(book, Some(row.rank), Some(row.verified_readers));
        }
    }
    builder.finish(policy, request, None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestIntentPlan {
    pub request: DigestRequest,
    pub controller_id: i64,
}

/// Same F52 destination, approval, schedule and ledger fence. This returns
/// only a reference proposal; TOR owns insertion, history and handoff.
pub fn plan_digest(
    policy: &Policy,
    approved: &DigestPreview,
    fresh: &DigestPreview,
    authority: &Authority<DigestRequest>,
    existing: Option<ExistingIntent>,
    now: u64,
) -> Result<DigestIntentPlan, Denial> {
    let request = fresh.request;
    check_request(policy, request, now)?;
    if now >= fresh.valid_until {
        return Err(Denial::StaleAuthority);
    }
    if !approved.same_payload(fresh)
        || fresh.controller_id != policy.community.controller_id
        || fresh.template != policy.template
    {
        return Err(Denial::PreviewChanged);
    }
    check_authority(policy, request, request.context, authority, now)?;
    check_enqueue_fence(request.context, existing, now)?;
    Ok(DigestIntentPlan {
        request,
        controller_id: authority.controller_id,
    })
}
