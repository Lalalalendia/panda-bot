use super::{fresh, CentralGrant, Consent, Governance, Kind, Privilege, Problem, Proof};
use crate::guard::complaints::{Case, ReviewEvidence};
use crate::guard::policy::{Community, Subject};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Confirmed,
    Disputed,
    Revoked,
}

/// Current authoritative source audit check. A local ban, CAPTCHA, raw
/// report, repeated-content hint or raid aggregate is not a confirmation.
#[derive(Clone, Copy)]
pub struct SourceFacts {
    pub evidence: ReviewEvidence,
    pub source_decision: u64,
    pub incident: u64,
    pub current_unrevoked: bool,
    pub independent_of_all_sanction_authors: bool,
    pub no_pending_dispute: bool,
    pub individual_abuse_verified: bool,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Record {
    pub(super) id: u64,
    pub(super) version: u64,
    pub(super) epoch: u64,
    pub(super) proof: Proof,
    pub(super) incident: u64,
    pub(super) governance_revision: u64,
    pub(super) confirmed_by: Subject,
    pub(super) expires_at: u64,
    pub(super) updated_at: u64,
    pub(super) status: Status,
    pub(super) last_reason: u64,
    pub(super) last_reviewer: Subject,
}

/// Minimal tombstone proposal. The adapter must unlink it from the subject
/// and purge protected material and all derived caches under retention rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Erasure {
    pub opaque_id: u64,
    pub expected_version: u64,
    pub invalidation_epoch: u64,
}

impl Record {
    /// Separate central confirmation, never an automatic promotion of a
    /// local warning. Requires the independently verified committed case.
    pub fn confirm(
        id: u64,
        governance: Governance,
        source: Consent,
        reviewer: CentralGrant<'_>,
        case: &Case,
        facts: SourceFacts,
        reason_id: u64,
    ) -> Result<Self, Problem> {
        if !governance.active() || !source.valid(governance) || !source.publish {
            return Err(Problem::Disabled);
        }
        if !reviewer.permits(governance, Privilege::Review)
            || !facts.independent_of_all_sanction_authors
        {
            return Err(Problem::Authority);
        }
        if id == 0
            || reason_id == 0
            || facts.incident == 0
            || !facts.current_unrevoked
            || !facts.no_pending_dispute
            || !facts.individual_abuse_verified
            || !fresh(
                governance.now,
                facts.evidence.observed_at,
                facts.evidence.valid_until,
            )
        {
            return Err(Problem::Coverage);
        }
        let proof = case
            .memory_proof(source.current, reviewer.actor, facts.evidence)
            .ok_or(Problem::Coverage)?;
        if proof.decision_id != facts.source_decision
            || proof.community != source.current.community
            || proof.confirmed_at > governance.now
            || facts.expires_at <= governance.now
            || facts.expires_at - proof.confirmed_at > governance.retention
        {
            return Err(Problem::Conflict);
        }
        Ok(Self {
            id,
            version: 1,
            epoch: governance.epoch,
            proof,
            incident: facts.incident,
            governance_revision: governance.revision,
            confirmed_by: reviewer.actor,
            expires_at: facts.expires_at,
            updated_at: governance.now,
            status: Status::Confirmed,
            last_reason: reason_id,
            last_reviewer: reviewer.actor,
        })
    }

    pub fn version(self) -> u64 {
        self.version
    }

    pub fn status(self) -> Status {
        self.status
    }

    fn check_change(self, governance: Governance) -> Result<(), Problem> {
        if !governance.valid() || self.proof.community.scope != governance.scope {
            return Err(Problem::Scope);
        }
        if self.version == u64::MAX
            || governance.now < self.updated_at
            || governance.epoch <= self.epoch
        {
            return Err(Problem::Stale);
        }
        Ok(())
    }

    /// Dispute/revoke remains available even when sharing is switched off.
    /// Reconsideration requires a fresh independent central confirmation.
    pub fn invalidate(
        mut self,
        governance: Governance,
        reviewer: CentralGrant<'_>,
        status: Status,
        reason_id: u64,
    ) -> Result<Self, Problem> {
        self.check_change(governance)?;
        if !reviewer.permits(governance, Privilege::Revoke)
            || reviewer.actor == self.proof.subject
            || reason_id == 0
        {
            return Err(Problem::Authority);
        }
        if !matches!(
            (self.status, status),
            (Status::Confirmed, Status::Disputed | Status::Revoked)
                | (Status::Disputed, Status::Revoked)
        ) {
            return Err(Problem::Conflict);
        }
        self.version += 1;
        self.epoch = governance.epoch;
        self.updated_at = governance.now;
        self.status = status;
        self.last_reason = reason_id;
        self.last_reviewer = reviewer.actor;
        Ok(self)
    }

    /// An upheld central review can reactivate only a disputed record, with
    /// a new version/epoch and no extension of the original retention limit.
    /// A revoked record is final. No silent renewal or replacement source.
    pub fn reconsider(
        self,
        governance: Governance,
        source: Consent,
        reviewer: CentralGrant<'_>,
        case: &Case,
        facts: SourceFacts,
        reason_id: u64,
    ) -> Result<Self, Problem> {
        self.check_change(governance)?;
        if self.status != Status::Disputed
            || reviewer.actor == self.confirmed_by
            || reviewer.actor == self.last_reviewer
        {
            return Err(Problem::Conflict);
        }
        let mut next = Self::confirm(
            self.id, governance, source, reviewer, case, facts, reason_id,
        )?;
        if next.proof != self.proof
            || next.incident != self.incident
            || next.expires_at > self.expires_at
        {
            return Err(Problem::Conflict);
        }
        next.version = self.version + 1;
        Ok(next)
    }

    /// The central reviewer pauses only the record actually used for the
    /// committed local appeal. A local moderator cannot invalidate a source
    /// merely by presenting a user ID or an unrelated appeal.
    pub fn pause_on_appeal(
        self,
        governance: Governance,
        reviewer: CentralGrant<'_>,
        appeal: crate::guard::appeals::Appeal,
        link: AppealLink,
        reason_id: u64,
    ) -> Result<Self, Problem> {
        let (appeal_id, original) = appeal.shared_case().ok_or(Problem::Conflict)?;
        if !link.complete
            || !fresh(governance.now, link.observed_at, link.valid_until)
            || link.record_id != self.id
            || link.record_version != self.version
            || link.epoch != governance.epoch
            || link.appeal_id != appeal_id
            || link.community != original.community
            || link.decision_id != original.decision_id
            || link.decision_revision != original.revision
            || link.subject != original.subject
            || original.community == self.proof.community
            || original.community.scope != governance.scope
            || original.subject != self.proof.subject
        {
            return Err(Problem::Conflict);
        }
        self.invalidate(governance, reviewer, Status::Disputed, reason_id)
    }

    pub fn erase(
        self,
        governance: Governance,
        reviewer: CentralGrant<'_>,
    ) -> Result<Erasure, Problem> {
        self.check_change(governance)?;
        if !reviewer.permits(governance, Privilege::Erase) {
            return Err(Problem::Authority);
        }
        Ok(Erasure {
            opaque_id: self.id,
            expected_version: self.version,
            invalidation_epoch: governance.epoch,
        })
    }
}

/// Authoritative exact decision-use linkage, never constructed from a
/// user-supplied case number. The adapter fences the committed appeal.
#[derive(Clone, Copy)]
pub struct AppealLink {
    pub record_id: u64,
    pub record_version: u64,
    pub epoch: u64,
    pub appeal_id: u64,
    pub community: Community,
    pub subject: Subject,
    pub decision_id: u64,
    pub decision_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
}

/// Fresh origin validity from the authoritative ledger, supplied only inside
/// TOR. Never transport records or this struct to another community.
#[derive(Clone, Copy)]
pub struct Origin<'a> {
    pub record: &'a Record,
    pub source: Consent,
    pub version: u64,
    pub source_decision: u64,
    pub epoch: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
    pub evidence_available: bool,
    pub dispute_pending: bool,
    pub current_unrevoked: bool,
}

impl Origin<'_> {
    pub(super) fn matches(
        self,
        governance: Governance,
        community: Community,
        subject: Subject,
    ) -> bool {
        let r = self.record;
        r.proof.community == self.source.current.community
            && r.proof.community != community
            && r.proof.community.scope == community.scope
            && r.proof.subject == subject
            && r.version == self.version
            && r.proof.decision_id == self.source_decision
            && r.epoch <= self.epoch
            && self.epoch == governance.epoch
            && r.governance_revision == governance.revision
            && r.updated_at <= governance.now
            && self.complete
            && fresh(governance.now, self.observed_at, self.valid_until)
    }

    pub(super) fn usable(self, governance: Governance) -> bool {
        self.record.status == Status::Confirmed
            && governance.now < self.record.expires_at
            && self.record.expires_at - self.record.proof.confirmed_at <= governance.retention
            && self.source.valid(governance)
            && self.source.publish
            && self.source.current.policy_revision == self.record.proof.policy_revision
            && self.evidence_available
            && !self.dispute_pending
            && self.current_unrevoked
    }

    pub(super) fn kind(self) -> Kind {
        self.record.proof.kind
    }
}
