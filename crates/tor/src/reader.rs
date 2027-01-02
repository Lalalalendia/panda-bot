//! Typed read projections only. No ranking, pricing or library mutation here.
use crate::{Error, Site, Viewer};
use std::num::NonZeroU64;

mod render;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadCommand {
    Search,
    New,
    Popular,
    Collections,
    Support,
    Library,
    Continue,
    Recommendations,
    Digest,
}

impl ReadCommand {
    pub const ALL: [Self; 9] = [
        Self::Search,
        Self::New,
        Self::Popular,
        Self::Collections,
        Self::Support,
        Self::Library,
        Self::Continue,
        Self::Recommendations,
        Self::Digest,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "search" => Some(Self::Search),
            "new" => Some(Self::New),
            "popular" => Some(Self::Popular),
            "collections" => Some(Self::Collections),
            "support" => Some(Self::Support),
            "library" => Some(Self::Library),
            "continue" => Some(Self::Continue),
            "recommendations" => Some(Self::Recommendations),
            "digest" => Some(Self::Digest),
            _ => None,
        }
    }

    pub fn feature(self) -> &'static str {
        match self {
            Self::Search => "F09",
            Self::New | Self::Popular | Self::Collections => "TOR-GUEST-001",
            Self::Support => "F12",
            Self::Library => "F04",
            Self::Continue => "F10",
            Self::Recommendations => "F05",
            Self::Digest => "F11",
        }
    }

    pub fn public(self) -> bool {
        matches!(
            self,
            Self::Search | Self::New | Self::Popular | Self::Collections | Self::Support
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Query {
    Search(String),
    Read(ReadCommand),
}

impl Query {
    pub(crate) fn new(command: ReadCommand, argument: &str) -> Result<Self, Error> {
        if command == ReadCommand::Search {
            if argument.trim().is_empty()
                || argument.encode_utf16().count() > 256
                || argument.chars().any(char::is_control)
            {
                return Err(Error::Invalid);
            }
            Ok(Self::Search(argument.to_owned()))
        } else if argument.is_empty() {
            Ok(Self::Read(command))
        } else {
            Err(Error::Invalid)
        }
    }

    pub fn command(&self) -> ReadCommand {
        match self {
            Self::Search(_) => ReadCommand::Search,
            Self::Read(command) => *command,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Canonical basic-public metadata, including approved zero-chapter books.
    Basic,
    /// Metadata that TOR explicitly authorized for the exact linked actor.
    LinkedOnly,
}

pub struct Book {
    pub id: u64,
    pub revision: NonZeroU64,
    pub title: String,
    pub visibility: Visibility,
    pub published_chapters: Option<u64>,
}

#[derive(Clone, Copy)]
pub enum Count {
    Exact(u64),
    Approximate(u64),
    Unknown,
}

/// First-page presentation only; a continuation is a link to TOR, never
/// a guessed cursor or a local search index.
pub struct Page<T> {
    pub rows: Vec<T>,
    pub total: Count,
    pub more: bool,
}

pub struct Collection {
    pub id: u64,
    pub title: String,
    pub public_basic: bool,
}

pub enum BookBasis {
    Search,
    New,
    Popular {
        generation: NonZeroU64,
        window_minutes: NonZeroU64,
    },
    Personalized {
        generation: NonZeroU64,
        exclusions_revision: NonZeroU64,
    },
}

#[derive(Clone, Copy)]
pub enum Unread {
    Exact(u8),
    Capped,
    Unknown,
}

#[derive(Clone, Copy)]
pub enum LibraryKind {
    Saved,
    Reading,
    Purchased,
    SavedFreeArchive,
}

pub struct LibraryEntry {
    pub book_id: u64,
    pub title: String,
    pub kind: LibraryKind,
    /// Unread updates, not inferred unread chapters or reading progress.
    pub unread_updates: Unread,
}

pub enum ContinueTarget {
    Reader(u64),
    SavedFree(u64),
    Purchases,
}

pub struct Position {
    pub title: String,
    pub chapter: Option<String>,
    pub target: ContinueTarget,
}

pub enum Cadence {
    Daily,
    Weekly,
}

pub struct DigestRow {
    pub book: Book,
    pub new_chapters: u64,
    pub new_books: u64,
    pub opened_free: u64,
}

pub struct Digest {
    pub cadence: Cadence,
    pub start: u64,
    pub end: u64,
    pub updates: Page<DigestRow>,
}

pub enum Projection {
    Books {
        basis: BookBasis,
        page: Page<Book>,
    },
    Collections(Page<Collection>),
    Library(Page<LibraryEntry>),
    Continue(Option<Position>),
    Digest(Digest),
    /// Until the guest/linked support bridge exists, provide navigation only.
    Support,
    Unavailable(ReadCommand),
}

impl Projection {
    pub(crate) fn render(
        self,
        site: &Site,
        viewer: Viewer,
        query: &Query,
        now: u64,
    ) -> Result<String, Error> {
        render::projection(self, site, viewer, query.command(), now)
    }
}
