use crate::guard::policy::{
    authorize, AccessError, AccessRequest, Capability, Community, Current, Grant, Subject,
};

pub const MAX_REPORTS: usize = 64;
pub const MAX_REPORT_WINDOW: u64 = 86400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub community: Community,
    pub message_id: i64,
}

impl Object {
    pub(super) fn valid(self) -> bool {
        self.community.valid() && self.message_id > 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    Spam,
    Scam,
    Harassment,
    Other,
}

/// Evidence is an opaque reference to a protected minimal snapshot in TOR.
/// No raw message text, reporter claims or guessed target identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Unverified,
    Observed {
        object: Object,
        revision: u64,
        author: Subject,
        evidence_id: u64,
    },
}

impl Source {
    pub(super) fn valid(self, object: Object) -> bool {
        match self {
            Self::Unverified => true,
            Self::Observed {
                object: observed,
                revision,
                author,
                evidence_id,
            } => object == observed && revision > 0 && author.valid() && evidence_id > 0,
        }
    }

    pub(super) fn author(self) -> Option<Subject> {
        match self {
            Self::Observed { author, .. } => Some(author),
            Self::Unverified => None,
        }
    }
}

/// Current, independent evidence read, not a reporter's claim.
#[derive(Clone, Copy)]
pub struct ReviewEvidence {
    pub source: Source,
    pub policy_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
}

impl ReviewEvidence {
    pub(super) fn verified(self, object: Object, current: Current) -> bool {
        self.complete
            && self.policy_revision == current.policy_revision
            && self.observed_at <= current.now
            && current.now < self.valid_until
            && matches!(self.source, Source::Observed { .. })
            && self.source.valid(object)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Membership {
    Current,
    /// Independently verified past membership, valid for this exact report context.
    VerifiedPast,
    Unverified,
}

#[derive(Clone, Copy)]
pub struct Participant {
    pub community: Community,
    pub actor: Subject,
    pub policy_revision: u64,
    pub verified: bool,
    pub membership: Membership,
    pub observed_at: u64,
    pub valid_until: u64,
}

impl Participant {
    pub(super) fn check(self, current: Current) -> Result<u64, Problem> {
        if self.community != current.community {
            return Err(Problem::Scope);
        }
        let Subject::User(id) = self.actor else {
            return Err(Problem::Authority);
        };
        if !current.community.valid()
            || !current.connected
            || current.policy_revision == 0
            || self.policy_revision != current.policy_revision
            || !self.verified
            || id == 0
            || self.membership == Membership::Unverified
            || self.observed_at > current.now
            || current.now >= self.valid_until
        {
            return Err(Problem::Authority);
        }
        Ok(id)
    }
}

/// A complete authoritative count of accepted submissions by this reporter
/// across all objects in the community, for the current rolling window.
#[derive(Clone, Copy)]
pub struct Rate {
    pub community: Community,
    pub reporter: u64,
    pub policy_revision: u64,
    pub at: u64,
    pub window: u64,
    pub accepted: usize,
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub community: Community,
    pub policy_revision: u64,
    pub rate_window: u64,
    pub rate_limit: usize,
}

impl Config {
    pub(super) fn check(self, current: Current) -> Result<(), Problem> {
        if self.community != current.community || self.policy_revision != current.policy_revision {
            return Err(Problem::Scope);
        }
        if !(1..=MAX_REPORT_WINDOW).contains(&self.rate_window)
            || !(1..=MAX_REPORTS).contains(&self.rate_limit)
        {
            return Err(Problem::Config);
        }
        if !current.enabled || !current.connected {
            return Err(Problem::Authority);
        }
        Ok(())
    }

    pub(super) fn rate(self, reporter: u64, current: Current, rate: Rate) -> Result<(), Problem> {
        if rate.community != self.community
            || rate.reporter != reporter
            || rate.policy_revision != self.policy_revision
            || rate.at != current.now
            || rate.window != self.rate_window
            || !rate.complete
        {
            return Err(Problem::Coverage);
        }
        if rate.accepted >= self.rate_limit {
            return Err(Problem::RateLimit);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Submission {
    pub id: u64,
    pub object: Object,
    pub category: Category,
    pub source: Source,
    pub participant: Participant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    New,
    Review,
    Resolved,
    Rejected,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReporterStatus {
    Received,
    UnderReview,
    Completed,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Violation {
    Spam,
    Scam,
    Raid,
    Harassment,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Access(AccessError),
    Scope,
    Authority,
    Coverage,
    Config,
    RateLimit,
    Capacity,
    Conflict,
    Stale,
    Closed,
    NotFound,
}

pub(super) fn reviewer(
    current: Current,
    request: AccessRequest,
    grant: Grant<'_>,
) -> Result<Subject, Problem> {
    if request.capability != Capability::ReviewReports {
        return Err(Problem::Authority);
    }
    authorize(request, grant, current).map_err(Problem::Access)?;
    Ok(request.actor)
}
