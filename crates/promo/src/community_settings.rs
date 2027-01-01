//! Per-community configuration proposals, not a local database or live grant.
//! All snapshots and proofs must come from trusted TOR/Telegram adapters.

use crate::community::Scope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Translator(i64),
    Team(i64),
    Book(i64),
    Thematic,
    Official,
}

impl Selection {
    fn valid(self) -> bool {
        match self {
            Self::Translator(id) | Self::Team(id) | Self::Book(id) => id > 0,
            Self::Thematic | Self::Official => true,
        }
    }

    fn accepts(self, book_id: i64) -> bool {
        !matches!(self, Self::Book(id) if id != book_id)
    }
}

/// Desired flags only. Effective availability also requires live rights.
/// No flag is enabled by enrollment or by enabling another flag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    pub guard: bool,
    pub showcase: bool,
    pub autopost: bool,
    pub directory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Guard,
    Showcase,
    Autopost,
    Directory,
}

impl Settings {
    fn set(&mut self, setting: Setting, enabled: bool) {
        match setting {
            Setting::Guard => self.guard = enabled,
            Setting::Showcase => self.showcase = enabled,
            Setting::Autopost => self.autopost = enabled,
            Setting::Directory => self.directory = enabled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub scope: Scope,
    pub controller_id: i64,
    pub revision: u64,
    pub connected: bool,
    pub selection: Selection,
    pub settings: Settings,
}

/// Trusted, independently verified current facts, bound to one revision.
/// No delegated management is assumed by this first local policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authority {
    pub scope: Scope,
    pub account_id: i64,
    pub revision: u64,
    pub session_active: bool,
    pub binding_active: bool,
    pub telegram_admin: bool,
    pub official_admin: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    Disconnected,
    ScopeMismatch,
    StaleRevision,
    Unauthorized,
    StaleEvidence,
    Unchanged,
    RevisionExhausted,
    BookUnavailable,
    OutsideSelection,
    BookAuthorityMissing,
    LinkConflict,
    LinkMissing,
}

fn fresh(observed_at: u64, valid_until: u64, now: u64) -> bool {
    observed_at <= now && now < valid_until
}

fn check_authority(
    snapshot: &Snapshot,
    authority: &Authority,
    expected_revision: u64,
    now: u64,
) -> Result<(), Denial> {
    let scope = snapshot.scope;
    if scope.environment == 0
        || scope.bot_id <= 0
        || scope.chat_id >= 0
        || snapshot.controller_id <= 0
        || !snapshot.selection.valid()
    {
        return Err(Denial::Invalid);
    }
    if !snapshot.connected {
        return Err(Denial::Disconnected);
    }
    if scope != authority.scope {
        return Err(Denial::ScopeMismatch);
    }
    if expected_revision != snapshot.revision || authority.revision != snapshot.revision {
        return Err(Denial::StaleRevision);
    }
    if snapshot.controller_id != authority.account_id
        || !authority.session_active
        || !authority.binding_active
        || !authority.telegram_admin
        || (snapshot.selection == Selection::Official && !authority.official_admin)
    {
        return Err(Denial::Unauthorized);
    }
    if !fresh(authority.observed_at, authority.valid_until, now) {
        return Err(Denial::StaleEvidence);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevisionFence {
    pub scope: Scope,
    pub expected: u64,
    pub next: u64,
}

fn fence(snapshot: &Snapshot) -> Result<RevisionFence, Denial> {
    Ok(RevisionFence {
        scope: snapshot.scope,
        expected: snapshot.revision,
        next: snapshot
            .revision
            .checked_add(1)
            .ok_or(Denial::RevisionExhausted)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsPlan {
    pub fence: RevisionFence,
    pub settings: Settings,
}

/// TOR must recheck the authority and perform a compare-and-set write
/// with its audit record. This function only proposes the new values.
pub fn plan_setting(
    snapshot: &Snapshot,
    authority: &Authority,
    expected_revision: u64,
    setting: Setting,
    enabled: bool,
    now: u64,
) -> Result<SettingsPlan, Denial> {
    check_authority(snapshot, authority, expected_revision, now)?;
    let mut settings = snapshot.settings;
    settings.set(setting, enabled);
    if settings == snapshot.settings {
        return Err(Denial::Unchanged);
    }
    Ok(SettingsPlan {
        fence: fence(snapshot)?,
        settings,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Managed,
    PublicSelection,
}

/// Private association. Never serialize this directly into a public card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookLink {
    pub scope: Scope,
    pub book_id: i64,
    pub selection: Selection,
    pub kind: LinkKind,
}

/// Current TOR projection, for exactly one book, account and community.
/// Team membership alone cannot establish can_manage_book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookEvidence {
    pub scope: Scope,
    pub account_id: i64,
    pub revision: u64,
    pub book_id: i64,
    pub selection: Selection,
    pub public_visible: bool,
    pub within_selection: bool,
    pub can_manage_book: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

fn check_book(
    snapshot: &Snapshot,
    authority: &Authority,
    link: BookLink,
    proof: &BookEvidence,
    now: u64,
) -> Result<(), Denial> {
    if link.book_id <= 0 {
        return Err(Denial::Invalid);
    }
    if link.scope != snapshot.scope
        || proof.scope != snapshot.scope
        || proof.account_id != authority.account_id
        || proof.book_id != link.book_id
    {
        return Err(Denial::ScopeMismatch);
    }
    if proof.revision != snapshot.revision {
        return Err(Denial::StaleRevision);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::StaleEvidence);
    }
    if !proof.public_visible {
        return Err(Denial::BookUnavailable);
    }
    if link.selection != snapshot.selection
        || proof.selection != snapshot.selection
        || !snapshot.selection.accepts(link.book_id)
        || !proof.within_selection
    {
        return Err(Denial::OutsideSelection);
    }
    match link.kind {
        LinkKind::Managed if !proof.can_manage_book => Err(Denial::BookAuthorityMissing),
        LinkKind::PublicSelection if snapshot.selection != Selection::Thematic => {
            Err(Denial::OutsideSelection)
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPlan {
    pub fence: RevisionFence,
    pub link: BookLink,
    pub active: bool,
}

/// The existing relation must be read from TOR for this exact scope/book.
/// TOR must enforce uniqueness and recheck all facts in the write transaction.
pub fn plan_link(
    snapshot: &Snapshot,
    authority: &Authority,
    expected_revision: u64,
    proposed: BookLink,
    existing: Option<BookLink>,
    proof: &BookEvidence,
    now: u64,
) -> Result<LinkPlan, Denial> {
    check_authority(snapshot, authority, expected_revision, now)?;
    check_book(snapshot, authority, proposed, proof, now)?;
    if let Some(current) = existing {
        return Err(if current == proposed {
            Denial::Unchanged
        } else {
            Denial::LinkConflict
        });
    }
    Ok(LinkPlan {
        fence: fence(snapshot)?,
        link: proposed,
        active: true,
    })
}

/// Remove a relation even when the book is hidden or no longer manageable.
/// Unlinking one community must not delete the book or any other association.
pub fn plan_unlink(
    snapshot: &Snapshot,
    authority: &Authority,
    expected_revision: u64,
    book_id: i64,
    existing: Option<BookLink>,
    now: u64,
) -> Result<LinkPlan, Denial> {
    check_authority(snapshot, authority, expected_revision, now)?;
    if book_id <= 0 {
        return Err(Denial::Invalid);
    }
    let link = existing.ok_or(Denial::LinkMissing)?;
    if link.scope != snapshot.scope || link.book_id != book_id {
        return Err(Denial::ScopeMismatch);
    }
    Ok(LinkPlan {
        fence: fence(snapshot)?,
        link,
        active: false,
    })
}

/// Advisory revalidation before automation. The actual handoff needs
/// current persisted active relation, revision and per-action live rights.
pub fn revalidate_link(
    snapshot: &Snapshot,
    authority: &Authority,
    job_revision: u64,
    link: BookLink,
    proof: &BookEvidence,
    now: u64,
) -> Result<(), Denial> {
    check_authority(snapshot, authority, job_revision, now)?;
    check_book(snapshot, authority, link, proof, now)
}
