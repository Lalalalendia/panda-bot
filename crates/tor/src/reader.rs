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
    Login,
    Continue,
    Recommendations,
    Digest,
    Sales,
    Income,
    Audience,
    Issues,
    Moderation,
    Releases,
    Queue,
    Import,
    BookStats,
    Payouts,
    Teams,
    Campaigns,
}

impl ReadCommand {
    pub const ALL: [Self; 22] = [
        Self::Search,
        Self::New,
        Self::Popular,
        Self::Collections,
        Self::Support,
        Self::Library,
        Self::Login,
        Self::Continue,
        Self::Recommendations,
        Self::Digest,
        Self::Sales,
        Self::Income,
        Self::Audience,
        Self::Issues,
        Self::Moderation,
        Self::Releases,
        Self::Queue,
        Self::Import,
        Self::BookStats,
        Self::Payouts,
        Self::Teams,
        Self::Campaigns,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "search" => Some(Self::Search),
            "new" => Some(Self::New),
            "popular" => Some(Self::Popular),
            "collections" => Some(Self::Collections),
            "support" => Some(Self::Support),
            "library" => Some(Self::Library),
            "login" => Some(Self::Login),
            "continue" => Some(Self::Continue),
            "recommendations" => Some(Self::Recommendations),
            "digest" => Some(Self::Digest),
            "sales" => Some(Self::Sales),
            "income" => Some(Self::Income),
            "audience" => Some(Self::Audience),
            "issues" => Some(Self::Issues),
            "moderation_status" => Some(Self::Moderation),
            "releases" => Some(Self::Releases),
            "queue" => Some(Self::Queue),
            "import" => Some(Self::Import),
            "book_stats" => Some(Self::BookStats),
            "payouts" => Some(Self::Payouts),
            "teams" => Some(Self::Teams),
            "campaigns" => Some(Self::Campaigns),
            _ => None,
        }
    }

    pub fn feature(self) -> &'static str {
        match self {
            Self::Search => "F09",
            Self::New | Self::Popular | Self::Collections => "TOR-GUEST-001",
            Self::Support => "F12",
            Self::Library => "F04",
            Self::Login => "F57",
            Self::Continue => "F10",
            Self::Recommendations => "F05",
            Self::Digest => "F11",
            Self::Sales => "F13",
            Self::Income => "F14",
            Self::Audience => "F15",
            Self::Issues => "F16",
            Self::Moderation => "F17",
            Self::Releases => "F18",
            Self::Queue => "F19",
            Self::Import => "F20",
            Self::BookStats => "F21",
            Self::Payouts => "F22",
            Self::Teams => "F23",
            Self::Campaigns => "F24",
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
    BookStats {
        book_id: u64,
        days: crate::translator::Days,
    },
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
        } else if command == ReadCommand::BookStats && !argument.is_empty() {
            let mut fields = argument.split_ascii_whitespace();
            let raw = fields.next().ok_or(Error::Invalid)?;
            if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::Invalid);
            }
            let book_id = raw.parse::<u64>().map_err(|_| Error::Invalid)?;
            let days = crate::translator::Days::parse(fields.next().ok_or(Error::Invalid)?)?;
            if !crate::safe_id(book_id) || fields.next().is_some() {
                return Err(Error::Invalid);
            }
            Ok(Self::BookStats { book_id, days })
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
            Self::BookStats { .. } => ReadCommand::BookStats,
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

impl<T> Page<T> {
    pub(crate) fn info(&self) -> Result<String, Error> {
        let len = self.rows.len() as u64;
        if self.rows.len() > 6 || (len == 0 && self.more) {
            return Err(Error::Mismatch);
        }
        let count = match self.total {
            Count::Exact(n) if n >= len && (n > len) == self.more => format!("Всего: {n}"),
            Count::Approximate(n) if n >= len => format!("Примерно: {n}"),
            Count::Unknown => "Общее количество неизвестно".to_owned(),
            _ => return Err(Error::Mismatch),
        };
        Ok(if self.more {
            format!("{count} · показана первая часть")
        } else {
            count
        })
    }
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
    Login(panda_core::security::LoginStatus),
    Translator(crate::translator::Report),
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
        match self {
            Self::Login(status) if viewer.bound() && query.command() == ReadCommand::Login => {
                Ok(format!("{}\n{}", status.description(), site.login()))
            }
            Self::Login(_) => Err(Error::Denied),
            Self::Translator(report) if viewer.bound() => report.render(site, query, now),
            Self::Translator(_) => Err(Error::Denied),
            reader => render::projection(reader, site, viewer, query.command(), now),
        }
    }
}
