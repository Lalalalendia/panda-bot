//! Bounded offline selection and paging for PROMO-SHOWCASE-001.
//! The caller supplies authenticated, current TOR projections.

use crate::{
    book_card::Visibility,
    community::Scope,
    community_settings::{Selection, Snapshot},
};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PAGE: usize = 24;
/// Local working-set budget, not a limit on the size of a TOR collection.
pub const MAX_BATCH: usize = 512;
const MAX_FACETS: usize = 64;
const MAX_FACET_BYTES: usize = 800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    Books,
    Search,
    LatestAdded,
    RecentUpdates,
    Popular { from: u64, to: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    GroupRequest,
    PrivateRequest,
    OwnerApprovedPost,
}

/// The trusted server allocates a unique query_id for immutable filter,
/// selection, ordering, context and snapshot inputs, never a client value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryKey {
    pub scope: Scope,
    pub community_revision: u64,
    pub actor_id: i64,
    pub context: Context,
    pub query_id: u64,
    pub generation: u64,
    pub feed: Feed,
}

/// Independent current proof of permitted context, enabled command and
/// relevant bot/actor rights. Unknown facts must result in allowed=false.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub key: QueryKey,
    pub allowed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Filter<'a> {
    pub language: Option<&'a str>,
    pub genre: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub fandom: Option<&'a str>,
}

fn valid_facet(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_FACET_BYTES
}

impl Filter<'_> {
    fn valid(self) -> bool {
        [self.language, self.genre, self.tag, self.fandom]
            .into_iter()
            .flatten()
            .all(valid_facet)
    }

    fn accepts(self, row: &Candidate<'_>) -> bool {
        self.language.is_none_or(|value| row.language == value)
            && self.genre.is_none_or(|value| row.genres.contains(&value))
            && self.tag.is_none_or(|value| row.tags.contains(&value))
            && self.fandom.is_none_or(|value| row.fandoms.contains(&value))
    }
}

/// All facets are canonical TOR values, not independently normalized here.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub book_id: u64,
    pub revision: u64,
    pub visibility: Visibility,
    pub within_selection: bool,
    pub rank: Option<u32>,
    pub language: &'a str,
    pub genres: &'a [&'a str],
    pub tags: &'a [&'a str],
    pub fandoms: &'a [&'a str],
}

impl Candidate<'_> {
    fn valid(self) -> bool {
        self.book_id > 0
            && self.revision > 0
            && valid_facet(self.language)
            && [self.genres, self.tags, self.fandoms]
                .into_iter()
                .all(|items| {
                    items.len() <= MAX_FACETS && items.iter().all(|value| valid_facet(value))
                })
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SelectionMode<'a> {
    Manual(&'a [u64]),
    Automatic,
}

pub struct Query<'a> {
    pub key: QueryKey,
    pub mode: SelectionMode<'a>,
    pub filter: Filter<'a>,
    pub page_size: usize,
}

/// Complete bounded candidate batch, with canonical TOR source order.
/// Never mark a globally truncated or pre-paged result complete.
pub struct SourceBatch<'a> {
    pub key: QueryKey,
    pub complete: bool,
    pub observed_at: u64,
    pub valid_until: u64,
    pub rows: &'a [Candidate<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    Disabled,
    Unauthorized,
    ContextMismatch,
    Stale,
    Incomplete,
    InvalidSource,
    InvalidCursor,
}

fn fresh(observed_at: u64, valid_until: u64, now: u64) -> bool {
    observed_at <= now && now < valid_until
}

fn valid_selection(selection: Selection) -> bool {
    match selection {
        Selection::Translator(id) | Selection::Team(id) | Selection::Book(id) => id > 0,
        Selection::Thematic | Selection::Official => true,
    }
}

pub(crate) fn verify_access(
    snapshot: &Snapshot,
    key: QueryKey,
    access: &Access,
    now: u64,
) -> Result<(), Denial> {
    if key.scope.environment == 0
        || key.scope.bot_id <= 0
        || key.scope.chat_id >= 0
        || key.actor_id <= 0
        || key.query_id == 0
        || key.generation == 0
        || !valid_selection(snapshot.selection)
        || matches!(key.feed, Feed::Popular { from, to } if from >= to)
    {
        return Err(Denial::Invalid);
    }
    if key.scope != snapshot.scope || key != access.key {
        return Err(Denial::ContextMismatch);
    }
    if !snapshot.connected || !snapshot.settings.showcase {
        return Err(Denial::Disabled);
    }
    if snapshot.revision != key.community_revision
        || !fresh(access.observed_at, access.valid_until, now)
    {
        return Err(Denial::Stale);
    }
    if !access.allowed {
        return Err(Denial::Unauthorized);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookRef {
    pub book_id: u64,
    pub revision: u64,
    /// Original TOR rank, not a new rank within the filtered showcase.
    pub rank: Option<u32>,
}

/// Keep this cursor in server-owned callback state, never trust a wire offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    key: QueryKey,
    offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub books: Vec<BookRef>,
    pub next: Option<Cursor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Showcase {
    key: QueryKey,
    selection: Selection,
    page_size: usize,
    valid_until: u64,
    books: Vec<BookRef>,
}

impl Showcase {
    pub(crate) fn valid_until(&self) -> u64 {
        self.valid_until
    }

    pub(crate) fn eligible_books(
        &self,
        snapshot: &Snapshot,
        access: &Access,
        now: u64,
    ) -> Result<&[BookRef], Denial> {
        verify_access(snapshot, self.key, access, now)?;
        if now >= self.valid_until || snapshot.selection != self.selection {
            return Err(Denial::Stale);
        }
        Ok(&self.books)
    }

    /// This is a read-only proposal, not a callback or a delivery permission.
    /// The adapter must recheck each book before rendering the F53 card.
    pub fn page(
        &self,
        snapshot: &Snapshot,
        access: &Access,
        cursor: Option<Cursor>,
        now: u64,
    ) -> Result<Page, Denial> {
        self.eligible_books(snapshot, access, now)?;
        let start = match cursor {
            Some(value) if value.key == self.key && value.offset < self.books.len() => value.offset,
            Some(_) => return Err(Denial::InvalidCursor),
            None => 0,
        };
        let end = (start + self.page_size).min(self.books.len());
        let next = (end < self.books.len()).then_some(Cursor {
            key: self.key,
            offset: end,
        });
        Ok(Page {
            books: self.books[start..end].to_vec(),
            next,
        })
    }
}

fn valid_order(feed: Feed, rows: &[Candidate<'_>]) -> bool {
    match feed {
        Feed::Popular { .. } => {
            rows.iter().all(|row| row.rank.is_some_and(|rank| rank > 0))
                && rows.windows(2).all(|pair| pair[0].rank < pair[1].rank)
        }
        Feed::LatestAdded => {
            rows.iter().all(|row| row.rank.is_none())
                && rows
                    .windows(2)
                    .all(|pair| pair[0].book_id > pair[1].book_id)
        }
        Feed::Books | Feed::Search | Feed::RecentUpdates => {
            rows.iter().all(|row| row.rank.is_none())
        }
    }
}

/// Apply current visibility and scope/facet filters before local pagination.
/// Only complete bounded batches are accepted. Large automatic catalogs
/// need a separate TOR-side filtered keyset adapter, not partial results.
pub fn build_showcase(
    snapshot: &Snapshot,
    access: &Access,
    query: &Query<'_>,
    source: &SourceBatch<'_>,
    now: u64,
) -> Result<Showcase, Denial> {
    verify_access(snapshot, query.key, access, now)?;
    if query.key != source.key {
        return Err(Denial::ContextMismatch);
    }
    if !fresh(source.observed_at, source.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !(1..=MAX_PAGE).contains(&query.page_size) || !query.filter.valid() {
        return Err(Denial::Invalid);
    }
    if !source.complete || source.rows.len() > MAX_BATCH {
        return Err(Denial::Incomplete);
    }

    let manual = match query.mode {
        SelectionMode::Automatic => None,
        SelectionMode::Manual(ids) => {
            if ids.len() > MAX_BATCH || ids.contains(&0) {
                return Err(Denial::Invalid);
            }
            let unique: BTreeSet<_> = ids.iter().copied().collect();
            if unique.len() != ids.len() {
                return Err(Denial::Invalid);
            }
            Some((ids, unique))
        }
    };
    let mut seen = BTreeSet::new();
    if !valid_order(query.key.feed, source.rows)
        || source
            .rows
            .iter()
            .any(|row| !row.valid() || !seen.insert(row.book_id))
    {
        return Err(Denial::InvalidSource);
    }

    let mut books: Vec<_> = source
        .rows
        .iter()
        .filter(|row| {
            row.visibility == Visibility::PublicBasic
                && row.within_selection
                && !matches!(snapshot.selection, Selection::Book(id) if u64::try_from(id).ok() != Some(row.book_id))
                && query.filter.accepts(row)
                && manual.as_ref().is_none_or(|(_, ids)| ids.contains(&row.book_id))
        })
        .map(|row| BookRef {
            book_id: row.book_id,
            revision: row.revision,
            rank: row.rank,
        })
        .collect();
    if let Some((ids, _)) = manual {
        if query.key.feed == Feed::Books {
            let positions: BTreeMap<_, _> = ids
                .iter()
                .enumerate()
                .map(|(index, id)| (*id, index))
                .collect();
            books.sort_by_key(|row| positions.get(&row.book_id).copied());
        }
    }

    Ok(Showcase {
        key: query.key,
        selection: snapshot.selection,
        page_size: query.page_size,
        valid_until: source.valid_until,
        books,
    })
}
