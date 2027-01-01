use crate::guard::policy::Community;
use crate::guard::{Mode, Policy};

pub const MAX_FACTS: usize = 4096;
pub const MAX_PERIOD: u64 = 86400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub community: Community,
    pub policy_revision: u64,
    pub window: u64,
    pub join_threshold: usize,
    pub request_threshold: usize,
    pub violation_threshold: usize,
    pub campaign_threshold: usize,
    /// Ratio to comparable historical counts, not a population-wide score.
    pub baseline_ratio: usize,
    pub confirm_after: u64,
    pub incident_ttl: u64,
    pub cooldown: u64,
    pub allow_enhanced: bool,
    pub allow_manual: bool,
}

impl Config {
    pub(super) fn valid(self) -> bool {
        self.community.valid()
            && self.policy_revision > 0
            && (1..=MAX_PERIOD).contains(&self.window)
            && [
                self.join_threshold,
                self.request_threshold,
                self.violation_threshold,
                self.campaign_threshold,
            ]
            .into_iter()
            .all(|n| (2..=MAX_FACTS).contains(&n))
            && (2..=16).contains(&self.baseline_ratio)
            && (1..self.incident_ttl).contains(&self.confirm_after)
            && self.confirm_after <= self.window
            && self.incident_ttl <= MAX_PERIOD
            && (1..=MAX_PERIOD).contains(&self.cooldown)
    }
}

/// One stable identifier per canonical request, membership episode,
/// reviewed incident, or campaign. Requests and joins are separate facts.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Request,
    Join,
    ConfirmedViolation,
    Campaign,
    /// Delivery errors, pending challenges, ordinary traffic, etc.
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fact {
    pub community: Community,
    pub policy_revision: u64,
    pub kind: Kind,
    pub id: u64,
    /// User identity for requests/joins/confirmed local violations.
    /// Campaigns are anonymous aggregate hints (user_id = 0).
    pub user_id: u64,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Baseline {
    pub community: Community,
    pub policy_revision: u64,
    pub window: u64,
    pub end: u64,
    pub expected_joins: usize,
    pub expected_requests: usize,
    pub comparable: bool,
}

#[derive(Clone, Copy)]
pub struct Window<'a> {
    pub start: u64,
    pub end: u64,
    pub complete: bool,
    pub facts: &'a [Fact],
    pub baseline: Option<Baseline>,
}

/// Authoritative policy and current bot capabilities, not a Telegram update.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Context {
    pub policy: Policy,
    pub now: u64,
    pub connected: bool,
    pub verified: bool,
    /// Ability to apply the already-approved newcomer-only checks.
    pub can_enhance: bool,
}

impl Context {
    pub(super) fn matches(self, config: Config) -> bool {
        self.policy.scope == config.community.scope
            && self.policy.chat_id == config.community.chat_id
            && self.policy.revision == config.policy_revision
            && self.verified
    }

    pub(super) fn enabled(self) -> bool {
        self.connected && self.policy.enabled && self.policy.modes.raid != Mode::Off
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Normal,
    Suspected {
        incident: u64,
        since: u64,
        strong_since: Option<u64>,
        until: u64,
    },
    Enhanced {
        incident: u64,
        until: u64,
    },
    Recovery {
        incident: u64,
        until: u64,
    },
    ManualPause {
        incident: u64,
        until: u64,
    },
    ManualEnhanced {
        incident: u64,
        until: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    pub community: Community,
    pub policy_revision: u64,
    /// Monotonic compare-and-swap version maintained by TOR.
    pub version: u64,
    pub updated_at: u64,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Config,
    Scope,
    State,
    Clock,
    Coverage,
    Capacity,
    Conflict,
    Authority,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub requests: usize,
    pub joins: usize,
    pub violating_users: usize,
    pub campaigns: usize,
    pub burst: bool,
    pub abnormal: bool,
    pub corroborated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Disabled,
    Unavailable(Problem),
    Quiet,
    Alert,
    StrongEvidence,
}

/// Pure transition proposal; never a durable state change or sanction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Evaluation {
    pub status: Status,
    pub counts: Counts,
    pub next: Option<State>,
    pub notify: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Manual {
    Pause { until: u64 },
    Enhance { until: u64 },
    End,
}
