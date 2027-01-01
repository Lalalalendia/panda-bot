use crate::guard::policy::{
    authorize, AccessError, AccessRequest, Capability, Community, Current, Grant, Role, Subject,
};

pub const MAX_WINDOW: u64 = 365 * 86400;
pub const MAX_CLARIFICATIONS: usize = 3;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Handle(pub [u8; 16]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Measure {
    Warning,
    Delete,
    Kick,
    Mute { sanction_id: u64 },
    Ban { sanction_id: u64 },
}

/// Immutable local decision snapshot, obtained from committed TOR audit.
/// A shared-derived measure is still a local decision, never the source record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Original {
    pub community: Community,
    pub case_id: u64,
    pub decision_id: u64,
    pub revision: u64,
    pub subject: Subject,
    pub author: Subject,
    pub reason_id: u64,
    pub policy_revision: u64,
    pub issued_at: u64,
    pub appeal_until: u64,
    pub measure: Measure,
    pub shared_derived: bool,
}

impl Original {
    pub(super) fn valid(self) -> bool {
        self.community.valid()
            && matches!(self.subject, Subject::User(id) if id > 0)
            && matches!(self.author, Subject::User(id) if id > 0)
            && self.subject != self.author
            && self.case_id > 0
            && self.decision_id > 0
            && self.revision > 0
            && self.reason_id > 0
            && self.policy_revision > 0
            && self.appeal_until > self.issued_at
            && self.appeal_until - self.issued_at <= MAX_WINDOW
            && !matches!(
                self.measure,
                Measure::Mute { sanction_id: 0 } | Measure::Ban { sanction_id: 0 }
            )
    }
}

/// Verified private Promo session, not a token or a user-supplied actor.
/// The sanctioned user need not currently belong to the community.
#[derive(Clone, Copy)]
pub struct Appellant {
    pub community: Community,
    pub actor: Subject,
    pub policy_revision: u64,
    pub verified_private: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

impl Appellant {
    pub(super) fn check(self, original: Original, current: Current) -> Result<(), Problem> {
        if self.community != original.community || current.community != original.community {
            return Err(Problem::Scope);
        }
        if !current.connected
            || self.actor != original.subject
            || self.policy_revision != current.policy_revision
            || current.policy_revision == 0
            || !self.verified_private
            || self.observed_at > current.now
            || current.now >= self.valid_until
        {
            return Err(Problem::Authority);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Filing {
    pub handle: Handle,
    pub inbox_id: u64,
    /// Optional protected statement reference. No raw text in this model.
    pub statement_id: Option<u64>,
}

#[derive(Clone, Copy)]
pub struct Rate {
    pub community: Community,
    pub actor: Subject,
    pub policy_revision: u64,
    pub at: u64,
    pub window: u64,
    pub accepted: usize,
    pub limit: usize,
    pub complete: bool,
}

impl Rate {
    pub(super) fn check(self, original: Original, current: Current) -> Result<(), Problem> {
        if self.community != original.community
            || self.actor != original.subject
            || self.policy_revision != current.policy_revision
            || self.at != current.now
            || !self.complete
            || !(1..=86400).contains(&self.window)
            || !(1..=64).contains(&self.limit)
        {
            return Err(Problem::Coverage);
        }
        if self.accepted >= self.limit {
            return Err(Problem::RateLimit);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence {
    Available,
    Missing,
    Deleted,
    Disputed,
}

/// Current read of the original immutable record and protected evidence.
/// The durable adapter must also fence against a superseding decision.
#[derive(Clone, Copy)]
pub struct ReviewFacts {
    pub original: Original,
    pub policy_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
    pub evidence: Evidence,
    pub independent_reviewer_available: bool,
}

impl ReviewFacts {
    pub(super) fn check(self, original: Original, current: Current) -> Result<(), Problem> {
        if self.original != original
            || current.community != original.community
            || self.policy_revision != current.policy_revision
        {
            return Err(Problem::Stale);
        }
        if !self.complete || self.observed_at > current.now || current.now >= self.valid_until {
            return Err(Problem::Coverage);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Independence {
    Independent,
    /// Explicit owner fallback with recorded reason, never silent self-review.
    OwnerFallback {
        reason_id: u64,
    },
}

pub(super) fn review_access(
    original: Original,
    current: Current,
    request: AccessRequest,
    grant: Grant<'_>,
    facts: ReviewFacts,
    independence: Independence,
) -> Result<(), Problem> {
    facts.check(original, current)?;
    if request.capability != Capability::ReviewAppeals || request.actor == original.subject {
        return Err(Problem::Authority);
    }
    authorize(request, grant, current).map_err(Problem::Access)?;
    match independence {
        Independence::Independent if request.actor != original.author => Ok(()),
        Independence::OwnerFallback { reason_id }
            if request.actor == original.author
                && grant.role == Role::Owner
                && !facts.independent_reviewer_available
                && reason_id > 0 =>
        {
            Ok(())
        }
        _ => Err(Problem::Conflict),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    Uphold,
    Amend,
    Revoke,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Decision {
    pub id: u64,
    pub reason_id: u64,
    pub actor: Subject,
    pub policy_revision: u64,
    pub at: u64,
    pub verdict: Verdict,
    pub independence: Independence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    New,
    Review,
    Clarification { reason_id: u64 },
    Decided(Decision),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Access(AccessError),
    Scope,
    Authority,
    Coverage,
    Config,
    RateLimit,
    Conflict,
    Stale,
    Expired,
    Closed,
    Capacity,
    WrongPhase,
    Manual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnPhase {
    Received,
    UnderReview,
    ClarificationRequested,
    Upheld,
    AmendmentAccepted,
    Revoked,
}
