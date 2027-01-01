//! PROMO-BOOK-001/002: scoped command and reply planning.
//! The dispatcher supplies authenticated command/update/callback facts.

use crate::{
    book_card::{render_card, CardPreview, PreparedCover, PublicBook, PublicOrigin},
    community_settings::Snapshot,
    showcase::{
        build_showcase, verify_access, Access, BookRef, Context, Cursor, Feed, Page, Query,
        QueryKey, Showcase, SourceBatch,
    },
};

const MAX_COMMAND_BYTES: usize = 512;
const MAX_ENTROPY_ATTEMPTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Search(String),
    Books,
    New,
    Updates,
    Popular,
    Collections,
    Random,
}

impl Command {
    fn accepts_feed(&self, feed: Feed) -> bool {
        matches!(
            (self, feed),
            (Self::Search(_), Feed::Search)
                | (Self::Books | Self::Random | Self::Collections, Feed::Books)
                | (Self::New, Feed::LatestAdded)
                | (Self::Updates, Feed::RecentUpdates)
                | (Self::Popular, Feed::Popular { .. })
        )
    }

    fn valid(&self) -> bool {
        match self {
            Self::Search(term) => {
                !term.trim().is_empty()
                    && term.trim().chars().count() <= 80
                    && !term.chars().any(char::is_control)
            }
            _ => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    InvalidCommand,
    Unauthorized,
    RateLimited,
    WrongContext,
    WrongSource,
    WrongAction,
    InvalidCallback,
    EntropyUnavailable,
    StaleBook,
    CardUnavailable,
    Showcase(crate::showcase::Denial),
}

impl From<crate::showcase::Denial> for Denial {
    fn from(value: crate::showcase::Denial) -> Self {
        Self::Showcase(value)
    }
}

/// Parse only an explicit command. Bare commands are allowed only when the
/// dispatcher has independently resolved that this bot is the target.
/// bot_name comes from the authenticated bot identity, without '@'.
pub fn parse(raw: &str, bot_name: &str, allow_bare: bool) -> Result<Command, Denial> {
    if raw.len() > MAX_COMMAND_BYTES
        || raw.chars().any(char::is_control)
        || bot_name.is_empty()
        || !bot_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Denial::InvalidCommand);
    }
    let raw = raw.strip_prefix('/').ok_or(Denial::InvalidCommand)?;
    let (head, arg) = raw.split_once(' ').unwrap_or((raw, ""));
    let name = match head.split_once('@') {
        Some((name, recipient)) if recipient.eq_ignore_ascii_case(bot_name) => name,
        Some(_) => return Err(Denial::WrongContext),
        None if allow_bare => head,
        None => return Err(Denial::WrongContext),
    };
    let arg = arg.trim();
    let command = match (name, arg.is_empty()) {
        ("search", false) => Command::Search(arg.to_owned()),
        ("books", true) => Command::Books,
        ("new", true) => Command::New,
        ("updates", true) => Command::Updates,
        ("popular", true) => Command::Popular,
        ("collections", true) => Command::Collections,
        ("random", true) => Command::Random,
        _ => return Err(Denial::InvalidCommand),
    };
    if command.valid() {
        Ok(command)
    } else {
        Err(Denial::InvalidCommand)
    }
}

/// Trusted per-command opt-in and current rate reservation. The underlying
/// access key binds the community, actor, exact immutable query and generation.
pub struct CommandAccess<'a> {
    pub command: &'a Command,
    pub access: Access,
    pub enabled: bool,
    pub explicitly_addressed: bool,
    pub rate_allowed: bool,
}

fn check(
    snapshot: &Snapshot,
    command: &Command,
    key: QueryKey,
    proof: &CommandAccess<'_>,
    now: u64,
) -> Result<(), Denial> {
    if !command.valid() {
        return Err(Denial::InvalidCommand);
    }
    if key != proof.access.key || command != proof.command {
        return Err(Denial::WrongSource);
    }
    if !matches!(key.context, Context::GroupRequest | Context::PrivateRequest) {
        return Err(Denial::WrongContext);
    }
    if !command.accepts_feed(key.feed) {
        return Err(Denial::WrongSource);
    }
    if !proof.enabled || !proof.explicitly_addressed {
        return Err(Denial::Unauthorized);
    }
    verify_access(snapshot, key, &proof.access, now)?;
    if !proof.rate_allowed {
        return Err(Denial::RateLimited);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRoute {
    Books(QueryKey),
    Collections(QueryKey),
}

/// Collection discovery uses the separate public collection projection,
/// not a list of book IDs disguised as collections.
pub fn route(
    snapshot: &Snapshot,
    command: &Command,
    key: QueryKey,
    proof: &CommandAccess<'_>,
    now: u64,
) -> Result<ReadRoute, Denial> {
    check(snapshot, command, key, proof, now)?;
    if *command == Command::Collections {
        Ok(ReadRoute::Collections(key))
    } else {
        Ok(ReadRoute::Books(key))
    }
}

/// Search relevance, aliases, and normalization are TOR-owned. The trusted
/// adapter must return the exact command and complete scoped candidate set.
pub struct CommandBatch<'a> {
    pub command: &'a Command,
    pub source: &'a SourceBatch<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    command: Command,
    key: QueryKey,
    showcase: Showcase,
}

pub fn open(
    snapshot: &Snapshot,
    command: &Command,
    proof: &CommandAccess<'_>,
    query: &Query<'_>,
    batch: &CommandBatch<'_>,
    now: u64,
) -> Result<Session, Denial> {
    if route(snapshot, command, query.key, proof, now)? != ReadRoute::Books(query.key)
        || command != batch.command
    {
        return Err(Denial::WrongSource);
    }
    let showcase = build_showcase(snapshot, &proof.access, query, batch.source, now)?;
    Ok(Session {
        command: command.clone(),
        key: query.key,
        showcase,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Page(Option<Cursor>),
    Random { previous: Option<u64> },
}

/// Callback facts must be resolved from opaque server-side state, never
/// decoded as client-chosen actor, message, action or offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Callback {
    pub key: QueryKey,
    pub action: Action,
    pub update_id: u64,
    pub message_id: u64,
    pub expires_at: u64,
    pub confirmed_own_message: bool,
    pub unused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interaction<'a> {
    Initial { update_id: u64 },
    Callback(&'a Callback),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyTarget {
    New,
    Edit { message_id: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyBody {
    Page(Page),
    Random(Option<BookRef>),
}

/// A proposal only. The dispatcher/TOR must consume the update/callback,
/// reserve rate budget and enqueue under a stable key atomically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyPlan {
    key: QueryKey,
    command: Command,
    update_id: u64,
    target: ReplyTarget,
    body: ReplyBody,
}

impl ReplyPlan {
    pub fn update_id(&self) -> u64 {
        self.update_id
    }

    pub fn target(&self) -> ReplyTarget {
        self.target
    }

    pub fn body(&self) -> &ReplyBody {
        &self.body
    }
}

fn resolve_interaction(
    key: QueryKey,
    action: Action,
    interaction: Interaction<'_>,
    now: u64,
) -> Result<(u64, ReplyTarget), Denial> {
    match interaction {
        Interaction::Initial { update_id }
            if update_id > 0
                && matches!(
                    action,
                    Action::Page(None) | Action::Random { previous: None }
                ) =>
        {
            Ok((update_id, ReplyTarget::New))
        }
        Interaction::Callback(callback)
            if callback.key == key
                && callback.action == action
                && callback.update_id > 0
                && callback.message_id > 0
                && callback.confirmed_own_message
                && callback.unused
                && now < callback.expires_at =>
        {
            Ok((
                callback.update_id,
                ReplyTarget::Edit {
                    message_id: callback.message_id,
                },
            ))
        }
        _ => Err(Denial::InvalidCallback),
    }
}

/// Exact uniform index over n alternatives with bounded rejection sampling.
/// Source must provide independent uniformly distributed u64 words.
fn uniform_index(n: usize, entropy: &mut impl FnMut() -> u64) -> Result<usize, Denial> {
    if n == 1 {
        return Ok(0);
    }
    let count = u64::try_from(n).map_err(|_| Denial::EntropyUnavailable)?;
    let threshold = count.wrapping_neg() % count;
    for _ in 0..MAX_ENTROPY_ATTEMPTS {
        let word = entropy();
        if word >= threshold {
            return Ok((word % count) as usize);
        }
    }
    Err(Denial::EntropyUnavailable)
}

fn random_book(
    books: &[BookRef],
    previous: Option<u64>,
    entropy: &mut impl FnMut() -> u64,
) -> Result<Option<BookRef>, Denial> {
    if books.is_empty() {
        return Ok(None);
    }
    let skip = if books.len() > 1 {
        books.iter().position(|book| Some(book.book_id) == previous)
    } else {
        None
    };
    let index = uniform_index(books.len() - usize::from(skip.is_some()), entropy)?;
    let index = index + usize::from(skip.is_some_and(|position| index >= position));
    Ok(books.get(index).copied())
}

impl Session {
    pub fn plan_reply(
        &self,
        snapshot: &Snapshot,
        proof: &CommandAccess<'_>,
        action: Action,
        interaction: Interaction<'_>,
        now: u64,
        mut entropy: impl FnMut() -> u64,
    ) -> Result<ReplyPlan, Denial> {
        check(snapshot, &self.command, self.key, proof, now)?;
        let (update_id, target) = resolve_interaction(self.key, action, interaction, now)?;
        let body = match action {
            Action::Page(cursor) if self.command != Command::Random => {
                ReplyBody::Page(self.showcase.page(snapshot, &proof.access, cursor, now)?)
            }
            Action::Random { previous } if self.command == Command::Random => {
                let books = self.showcase.eligible_books(snapshot, &proof.access, now)?;
                ReplyBody::Random(random_book(books, previous, &mut entropy)?)
            }
            _ => return Err(Denial::WrongAction),
        };
        Ok(ReplyPlan {
            key: self.key,
            command: self.command.clone(),
            update_id,
            target,
            body,
        })
    }

    /// Run against a freshly rebuilt exact scoped session immediately before
    /// F53 rendering. Any removed or changed selection requires a new read.
    pub fn render_selected(
        &self,
        snapshot: &Snapshot,
        proof: &CommandAccess<'_>,
        plan: &ReplyPlan,
        input: CardInput<'_>,
        now: u64,
    ) -> Result<CardPreview, Denial> {
        check(snapshot, &self.command, self.key, proof, now)?;
        if plan.key != self.key || plan.command != self.command {
            return Err(Denial::WrongSource);
        }
        let eligible = self.showcase.eligible_books(snapshot, &proof.access, now)?;
        let selected = match &plan.body {
            ReplyBody::Page(page) => page.books.as_slice(),
            ReplyBody::Random(book) => book.as_slice(),
        };
        if !selected.iter().any(|book| {
            book.book_id == input.book.id
                && book.revision == input.book.revision
                && eligible.contains(book)
        }) {
            return Err(Denial::StaleBook);
        }
        render_card(
            input.origin,
            input.book,
            self.key.scope.bot_id,
            input.cover,
            now,
        )
        .map_err(|_| Denial::CardUnavailable)
    }
}

pub struct CardInput<'a> {
    pub origin: &'a PublicOrigin,
    pub book: &'a PublicBook<'a>,
    pub cover: Option<PreparedCover>,
}
