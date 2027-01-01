use crate::guard::policy::{Community, Current, ListResult};
use crate::guard::{Evidence, Finding, Mode, Reason, Sender};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window {
    pub seconds: u64,
    pub max_events: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Windows {
    pub burst: Window,
    pub sustained: Window,
}

impl Windows {
    pub(super) fn valid(self, capacity: usize) -> bool {
        self.burst.seconds > 0
            && self.burst.seconds < self.sustained.seconds
            && self.sustained.seconds <= 86400
            && self.burst.max_events > 0
            && self.burst.max_events <= self.sustained.max_events
            && self.sustained.max_events < capacity
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Categories {
    pub publications: Option<Windows>,
    pub edits: Option<Windows>,
    pub commands: Option<Windows>,
    pub callbacks: Option<Windows>,
}

impl Categories {
    fn all(self) -> [Option<Windows>; 4] {
        [self.publications, self.edits, self.commands, self.callbacks]
    }

    pub(super) fn longest(self) -> u64 {
        self.all()
            .into_iter()
            .flatten()
            .map(|w| w.sustained.seconds)
            .max()
            .unwrap_or_default()
    }

    pub(super) fn valid(self, capacity: usize) -> bool {
        self.longest() > 0
            && self
                .all()
                .into_iter()
                .flatten()
                .all(|w| w.valid(capacity))
    }

    pub(super) fn windows(self, category: Category) -> Option<Windows> {
        match category {
            Category::Publication => self.publications,
            Category::Edit => self.edits,
            Category::Command => self.commands,
            Category::Callback => self.callbacks,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub community: Community,
    pub policy_revision: u64,
    pub mode: Mode,
    pub categories: Categories,
    pub max_lateness: u64,
}

impl Config {
    pub(super) fn retention(self) -> u64 {
        self.categories.longest() + self.max_lateness
    }

    pub(super) fn valid(self, limits: Limits) -> bool {
        self.community.valid()
            && self.policy_revision > 0
            && self.categories.valid(limits.events_per_community)
            && self.max_lateness <= self.categories.longest()
    }
}

/// Explicit resource budgets, not moderation thresholds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub communities: usize,
    pub events_per_community: usize,
    pub album_members: usize,
}

impl Limits {
    pub(super) fn valid(self) -> bool {
        (1..=256).contains(&self.communities)
            && (2..=4096).contains(&self.events_per_community)
            && (1..=32).contains(&self.album_members)
            && self.communities * self.events_per_community <= 131072
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Category {
    Publication,
    Edit,
    Command,
    Callback,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    Post { message_id: i64 },
    AlbumItem { message_id: i64, album_id: u64 },
    Edit { message_id: i64, revision: u64 },
    Command { message_id: i64 },
    Callback { action_id: u64 },
    Service,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Identity {
    Message(i64),
    Edit(i64, u64),
    Callback(u64),
}

impl Activity {
    pub(super) fn identity(self) -> Option<(Identity, Category)> {
        match self {
            Self::Post { message_id } if message_id > 0 => {
                Some((Identity::Message(message_id), Category::Publication))
            }
            Self::AlbumItem {
                message_id,
                album_id,
            } if message_id > 0 && album_id > 0 => {
                Some((Identity::Message(message_id), Category::Publication))
            }
            Self::Edit {
                message_id,
                revision,
            } if message_id > 0 && revision > 0 => {
                Some((Identity::Edit(message_id, revision), Category::Edit))
            }
            Self::Command { message_id } if message_id > 0 => {
                Some((Identity::Message(message_id), Category::Command))
            }
            Self::Callback { action_id } if action_id > 0 => {
                Some((Identity::Callback(action_id), Category::Callback))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Event {
    pub community: Community,
    pub policy_revision: u64,
    pub sender: Sender,
    pub activity: Activity,
    /// Source event time in seconds, not delivery time.
    pub at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Eligibility {
    Eligible,
    Exempt,
    Unknown,
}

/// Trusted adapter facts. A gap must be reported before counting resumes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Context {
    pub current: Current,
    pub eligibility: Eligibility,
    pub list: ListResult,
    pub continuous: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    InvalidConfig,
    Scope,
    Clock,
    Uncertain,
    CoverageGap,
    Capacity,
    ConflictingEvent,
    PolicyConflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Counts {
    pub category: Category,
    pub burst: usize,
    pub sustained: usize,
    pub burst_exceeded: bool,
    pub sustained_exceeded: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Ignored,
    Duplicate,
    AlbumMember,
    WarmingUp,
    Late,
    Unavailable(Problem),
    Counted(Counts),
}

impl Outcome {
    /// A signal, never proof of spam or permission to apply a sanction.
    pub fn finding(self) -> Option<Finding> {
        match self {
            Self::Counted(c) if c.burst_exceeded || c.sustained_exceeded => Some(Finding {
                reason: Reason::RateExceeded,
                evidence: Evidence::Heuristic,
            }),
            _ => None,
        }
    }
}
