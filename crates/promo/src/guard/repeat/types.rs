use crate::guard::policy::{Community, ListResult};
use crate::guard::{Evidence, Finding, ObservationKey, Reason};

pub const MAX_TEXT_BYTES: usize = 16384;
pub const MAX_TARGETS: usize = 16;
pub const MAX_TARGET_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub community: Community,
    pub policy_revision: u64,
    pub window_seconds: u64,
    pub max_lateness: u64,
    pub min_chars: usize,
    pub campaign_min_chars: usize,
    /// Includes the current logical publication. At least three.
    pub repeat_threshold: usize,
    pub campaign_threshold: usize,
}

impl Config {
    pub(super) fn retention(self) -> u64 {
        self.window_seconds + self.max_lateness
    }

    pub(super) fn valid(self, limits: Limits) -> bool {
        self.community.valid()
            && self.policy_revision > 0
            && (1..=86400).contains(&self.window_seconds)
            && self.max_lateness <= self.window_seconds
            && (8..=MAX_TEXT_BYTES).contains(&self.min_chars)
            && (self.min_chars..=MAX_TEXT_BYTES).contains(&self.campaign_min_chars)
            && (3..=limits.records_per_chat).contains(&self.repeat_threshold)
            && (3..=limits.records_per_chat).contains(&self.campaign_threshold)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub communities: usize,
    pub records_per_chat: usize,
}

impl Limits {
    pub(super) fn valid(self) -> bool {
        (1..=256).contains(&self.communities)
            && (3..=4096).contains(&self.records_per_chat)
            && self.communities * self.records_per_chat <= 131072
    }
}

/// No Debug implementation: the input can contain confidential text.
#[derive(Clone, Copy)]
pub enum Content<'a> {
    /// Targets are exact, validated entity values in stable order.
    Original {
        text: &'a str,
        targets: &'a [&'a str],
    },
    /// Approved cards, commands, quotes and other explicitly excluded content.
    Excluded,
    Unsupported,
}

#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub observation: ObservationKey,
    pub policy_revision: u64,
    pub published_at: u64,
    pub revision_at: u64,
    pub now: u64,
    pub is_edit: bool,
    /// Complete canonical album only, with a stable representative message ID.
    pub album_id: Option<u64>,
    pub content: Content<'a>,
    pub list: ListResult,
    pub approved_publication: bool,
    pub continuous: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    InvalidConfig,
    Scope,
    Clock,
    Coverage,
    Capacity,
    Conflict,
    PolicyConflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Counts {
    pub same_actor: usize,
    pub distinct_users: usize,
    pub repeated: bool,
    /// A local coordination hint, not a raid verdict or individual violation.
    pub campaign_hint: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Ignored,
    Duplicate,
    Stale,
    Late,
    WarmingUp,
    Unavailable(Problem),
    Counted(Counts),
}

impl Outcome {
    pub fn finding(self) -> Option<Finding> {
        match self {
            Self::Counted(c) if c.repeated => Some(Finding {
                reason: Reason::RepeatedContent,
                evidence: Evidence::Heuristic,
            }),
            _ => None,
        }
    }
}
