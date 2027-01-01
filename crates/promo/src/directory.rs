//! DIR-001: public projections of the canonical verified community registry.
//! No new registry, network calls, media fetch, SEO activation or public writes.

use crate::{
    attribution::PublicUsername,
    audience::{fresh, valid_scope},
    book_card::{valid_text, Visibility},
    community::{ChatKind, Scope},
    community_settings::Snapshot,
};
use std::collections::BTreeSet;

pub const MAX_ROWS: usize = 512;
pub const MAX_PAGE: usize = 24;
const MAX_TAXA: usize = 64;
const MAX_BOOKS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Channel,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filter {
    pub kind: Option<Kind>,
    pub language: Option<u64>,
    pub genre: Option<u64>,
    pub fandom: Option<u64>,
    pub theme: Option<u64>,
}

impl Filter {
    fn valid(self) -> bool {
        [self.language, self.genre, self.fandom, self.theme]
            .into_iter()
            .flatten()
            .all(|id| id > 0)
    }

    fn accepts(self, card: &Card) -> bool {
        self.kind.is_none_or(|kind| card.kind == kind)
            && self.language.is_none_or(|id| card.languages.contains(&id))
            && self.genre.is_none_or(|id| card.genres.contains(&id))
            && self.fandom.is_none_or(|id| card.fandoms.contains(&id))
            && self.theme.is_none_or(|id| card.themes.contains(&id))
    }
}

/// All taxonomy IDs are canonical and active after TOR alias resolution.
#[derive(Clone, Copy, Default)]
pub struct Taxonomy<'a> {
    pub languages: &'a [u64],
    pub genres: &'a [u64],
    pub fandoms: &'a [u64],
    pub themes: &'a [u64],
}

impl Taxonomy<'_> {
    pub(crate) fn valid(self) -> bool {
        [self.languages, self.genres, self.fandoms, self.themes]
            .into_iter()
            .all(|ids| {
                ids.len() <= MAX_TAXA
                    && ids.iter().all(|id| *id > 0)
                    && ids.iter().copied().collect::<BTreeSet<_>>().len() == ids.len()
            })
    }
}

/// A selection on a community card is not a reciprocal relation on a book.
#[derive(Clone, Copy)]
pub struct Book<'a> {
    pub id: u64,
    pub revision: u64,
    pub title: &'a str,
    pub visibility: Visibility,
    pub selected: bool,
    pub current: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Clone, Copy)]
pub struct MemberSnapshot {
    pub scope: Scope,
    pub members: u64,
    pub as_of: u64,
    pub valid_until: u64,
}

pub struct Entry<'a> {
    pub snapshot: Snapshot,
    pub id: u64,
    pub slug: &'a str,
    pub metadata_revision: u64,
    pub title: &'a str,
    pub description: &'a str,
    pub kind: ChatKind,
    pub username: &'a PublicUsername,
    pub taxonomy: Taxonomy<'a>,
    pub books: &'a [Book<'a>],
    /// Optional approved TOR public cover ID, never a private file URL.
    pub cover_id: Option<u64>,
    pub members: Option<MemberSnapshot>,
}

pub struct Proof<'a> {
    pub scope: Scope,
    pub controller_id: i64,
    pub community_revision: u64,
    pub public_id: u64,
    pub approved_metadata_revision: u64,
    pub kind: ChatKind,
    pub current_registry: bool,
    pub owner_or_manager_current: bool,
    pub bot_rights_current: bool,
    pub directory_approved: bool,
    pub metadata_public: bool,
    pub taxonomy_current: bool,
    pub cover_public: bool,
    pub current_username: &'a PublicUsername,
    /// Numeric chat resolved from the public username, in the same scope.
    pub username_scope: Scope,
    pub observed_at: u64,
    pub valid_until: u64,
}

pub struct Row<'a> {
    pub entry: Entry<'a>,
    pub proof: Proof<'a>,
}

/// Only public TOR data, no numeric Telegram chat ID or manager identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookCard {
    pub id: u64,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberCount {
    pub members: u64,
    pub as_of: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: u64,
    pub slug: String,
    pub kind: Kind,
    pub username: String,
    pub title: String,
    pub description: String,
    pub languages: Vec<u64>,
    pub genres: Vec<u64>,
    pub fandoms: Vec<u64>,
    pub themes: Vec<u64>,
    pub books: Vec<BookCard>,
    pub cover_id: Option<u64>,
    pub members: Option<MemberCount>,
}

impl Card {
    pub fn path(&self) -> String {
        format!("/communities/{}", self.slug)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Stale,
    Incomplete,
    ConflictingFact,
    Unauthorized,
    Unavailable,
}

fn slug_valid(value: &str) -> bool {
    (3..=64).contains(&value.len())
        && !value.starts_with('-')
        && !value.ends_with('-')
        && !["new", "search", "settings", "admin", "api"].contains(&value)
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) struct Eligible<'a> {
    pub card: Card,
    pub scope: Scope,
    pub community_revision: u64,
    pub metadata_revision: u64,
    pub username: &'a PublicUsername,
}

/// A denied or stale entry is absent from every public projection.
/// Invalid authenticated public metadata is a source contract error.
/// Public text remains plain text; the rendering adapter must escape it.
pub(crate) fn eligible<'a>(row: &'a Row<'a>, now: u64) -> Result<Option<Eligible<'a>>, Denial> {
    let entry = &row.entry;
    let proof = &row.proof;
    let snapshot = entry.snapshot;
    let kind = match entry.kind {
        ChatKind::Channel => Kind::Channel,
        ChatKind::Supergroup => Kind::Group,
        ChatKind::Group => return Ok(None),
    };
    if !valid_scope(snapshot.scope)
        || snapshot.revision == 0
        || snapshot.controller_id <= 0
        || entry.id == 0
        || entry.metadata_revision == 0
    {
        return Err(Denial::Invalid);
    }
    if !snapshot.connected
        || !snapshot.settings.directory
        || !proof.current_registry
        || !proof.owner_or_manager_current
        || !proof.bot_rights_current
        || !proof.directory_approved
        || !proof.metadata_public
        || !proof.taxonomy_current
        || proof.scope != snapshot.scope
        || proof.username_scope != snapshot.scope
        || proof.controller_id != snapshot.controller_id
        || proof.community_revision != snapshot.revision
        || proof.public_id != entry.id
        || proof.approved_metadata_revision != entry.metadata_revision
        || proof.kind != entry.kind
        || proof.current_username != entry.username
        || !fresh(proof.observed_at, proof.valid_until, now)
    {
        return Ok(None);
    }
    if !slug_valid(entry.slug)
        || !valid_text(entry.title)
        || entry.title.trim().is_empty()
        || entry.title.chars().count() > 256
        || !valid_text(entry.description)
        || entry.description.chars().count() > 4096
        || !entry.taxonomy.valid()
        || entry.books.len() > MAX_BOOKS
    {
        return Err(Denial::Invalid);
    }
    let mut books = Vec::new();
    let mut seen = BTreeSet::new();
    for book in entry.books {
        if book.id == 0 || !seen.insert(book.id) {
            return Err(Denial::ConflictingFact);
        }
        if book.selected
            && book.current
            && book.visibility == Visibility::PublicBasic
            && fresh(book.observed_at, book.valid_until, now)
        {
            if book.revision == 0
                || !valid_text(book.title)
                || book.title.trim().is_empty()
                || book.title.chars().count() > 256
            {
                return Err(Denial::Invalid);
            }
            books.push(BookCard {
                id: book.id,
                title: book.title.to_owned(),
            });
        }
    }
    let members = entry
        .members
        .filter(|value| value.scope == snapshot.scope && fresh(value.as_of, value.valid_until, now))
        .map(|value| MemberCount {
            members: value.members,
            as_of: value.as_of,
        });
    Ok(Some(Eligible {
        card: Card {
            id: entry.id,
            slug: entry.slug.to_owned(),
            kind,
            username: entry.username.as_str().to_owned(),
            title: entry.title.to_owned(),
            description: entry.description.to_owned(),
            languages: entry.taxonomy.languages.to_vec(),
            genres: entry.taxonomy.genres.to_vec(),
            fandoms: entry.taxonomy.fandoms.to_vec(),
            themes: entry.taxonomy.themes.to_vec(),
            books,
            cover_id: entry.cover_id.filter(|id| *id > 0 && proof.cover_public),
            members,
        },
        scope: snapshot.scope,
        community_revision: snapshot.revision,
        metadata_revision: entry.metadata_revision,
        username: entry.username,
    }))
}

pub(crate) fn collect<'a>(rows: &'a [Row<'a>], now: u64) -> Result<Vec<Eligible<'a>>, Denial> {
    if rows.len() > MAX_ROWS {
        return Err(Denial::Incomplete);
    }
    let mut ids = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut scopes = BTreeSet::new();
    let mut usernames = BTreeSet::new();
    let mut result = Vec::new();
    for row in rows {
        // Canonical source must not contain both a prior public version and
        // a current withdrawn version for the same stable identity.
        let entry = &row.entry;
        let scope = entry.snapshot.scope;
        if !ids.insert(entry.id)
            || !slugs.insert(entry.slug)
            || !scopes.insert((scope.environment, scope.chat_id))
        {
            return Err(Denial::ConflictingFact);
        }
        if let Some(value) = eligible(row, now)? {
            if !usernames.insert(value.username.as_str()) {
                return Err(Denial::ConflictingFact);
            }
            result.push(value);
        }
    }
    Ok(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryKey {
    pub environment: u64,
    pub registry_generation: u64,
    pub taxonomy_revision: u64,
    pub query_id: u64,
    pub filter: Filter,
}

impl QueryKey {
    pub(crate) fn valid(self) -> bool {
        self.environment > 0
            && self.registry_generation > 0
            && self.taxonomy_revision > 0
            && self.query_id > 0
            && self.filter.valid()
    }
}

pub struct Batch<'a> {
    pub key: QueryKey,
    pub observed_at: u64,
    pub valid_until: u64,
    /// Full bounded candidate set before local filtering; never top-N.
    pub complete: bool,
    pub canonical_filter_verified: bool,
    pub rows: &'a [Row<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    key: QueryKey,
    after_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub cards: Vec<Card>,
    pub next: Option<Cursor>,
}

pub(crate) fn verified_batch<'a>(
    key: QueryKey,
    batch: &'a Batch<'a>,
    now: u64,
) -> Result<Vec<Eligible<'a>>, Denial> {
    if !key.valid() {
        return Err(Denial::Invalid);
    }
    if batch.rows.len() > MAX_ROWS {
        return Err(Denial::Incomplete);
    }
    if key != batch.key
        || batch
            .rows
            .iter()
            .any(|row| row.entry.snapshot.scope.environment != key.environment)
    {
        return Err(Denial::WrongScope);
    }
    if !fresh(batch.observed_at, batch.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !batch.complete || !batch.canonical_filter_verified {
        return Err(Denial::Incomplete);
    }
    let mut values = collect(batch.rows, now)?;
    values.retain(|value| key.filter.accepts(&value.card));
    Ok(values)
}

/// Provisional ID keyset order, visibility before page size and cursor.
/// Cursor is server-owned; no untrusted wire offset or chat ID.
pub fn page(
    key: QueryKey,
    batch: &Batch<'_>,
    cursor: Option<Cursor>,
    limit: usize,
    now: u64,
) -> Result<Page, Denial> {
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(Denial::Invalid);
    }
    let after_id = match cursor {
        Some(value) if value.key == key => value.after_id,
        Some(_) => return Err(Denial::WrongScope),
        None => 0,
    };
    let mut values = verified_batch(key, batch, now)?;
    values.retain(|value| value.card.id > after_id);
    values.sort_by_key(|value| value.card.id);
    let more = values.len() > limit;
    let cards: Vec<_> = values
        .into_iter()
        .take(limit)
        .map(|value| value.card)
        .collect();
    let next = if more {
        cards.last().map(|card| Cursor {
            key,
            after_id: card.id,
        })
    } else {
        None
    };
    Ok(Page { cards, next })
}

/// Same public eligibility for detail, not a bypass for hidden records.
pub fn detail(row: &Row<'_>, slug: &str, now: u64) -> Result<Option<Card>, Denial> {
    if slug != row.entry.slug {
        return Ok(None);
    }
    Ok(eligible(row, now)?.map(|value| value.card))
}
