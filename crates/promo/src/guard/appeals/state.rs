use super::recovery::RecoveryState;
use super::types::*;
use crate::guard::policy::{authorize, AccessRequest, Capability, Current, Grant};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Material {
    inbox_id: u64,
    statement_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnView {
    pub case_id: u64,
    pub measure: Measure,
    pub original_reason: u64,
    pub phase: OwnPhase,
    pub result_reason: Option<u64>,
    pub recovery: super::recovery::OwnRecovery,
    pub central_review_needed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReviewView {
    pub appeal_id: u64,
    pub version: u64,
    pub original: Original,
    pub phase: Phase,
    pub statements: [Option<u64>; MAX_CLARIFICATIONS + 1],
    pub recovery: RecoveryState,
}

/// Offline proposal. TOR owns the unique original-decision key, private handle
/// lookup, rate reservation, durable version CAS and immutable audit.
#[derive(Clone, Copy)]
pub struct Appeal {
    pub(super) id: u64,
    pub(super) original: Original,
    handle: Handle,
    pub(super) version: u64,
    pub(super) updated_at: u64,
    phase: Phase,
    materials: [Option<Material>; MAX_CLARIFICATIONS + 1],
    rounds: usize,
    pub(super) recovery: RecoveryState,
}

impl Appeal {
    pub fn file(
        id: u64,
        original: Original,
        current: Current,
        appellant: Appellant,
        filing: Filing,
        rate: Rate,
    ) -> Result<Self, Problem> {
        if id == 0
            || !original.valid()
            || filing.handle.0 == [0; 16]
            || filing.inbox_id == 0
            || filing.statement_id == Some(0)
            || original.policy_revision > current.policy_revision
            || original.issued_at > current.now
        {
            return Err(Problem::Config);
        }
        appellant.check(original, current)?;
        if current.now >= original.appeal_until {
            return Err(Problem::Expired);
        }
        rate.check(original, current)?;
        let mut materials = [None; MAX_CLARIFICATIONS + 1];
        materials[0] = Some(Material {
            inbox_id: filing.inbox_id,
            statement_id: filing.statement_id,
        });
        Ok(Self {
            id,
            original,
            handle: filing.handle,
            version: 1,
            updated_at: current.now,
            phase: Phase::New,
            materials,
            rounds: 0,
            recovery: RecoveryState::NotRequired,
        })
    }

    pub fn version(self) -> u64 {
        self.version
    }

    pub(super) fn check(self, current: Current) -> Result<(), Problem> {
        if current.community != self.original.community || current.policy_revision == 0 {
            return Err(Problem::Scope);
        }
        if !current.connected {
            return Err(Problem::Authority);
        }
        if current.now < self.updated_at || self.version == u64::MAX {
            return Err(Problem::Stale);
        }
        Ok(())
    }

    pub(super) fn changed(mut self, current: Current) -> Self {
        self.version += 1;
        self.updated_at = current.now;
        self
    }

    fn authenticate(
        self,
        current: Current,
        appellant: Appellant,
        handle: Handle,
    ) -> Result<(), Problem> {
        self.check(current)?;
        appellant.check(self.original, current)?;
        if self.handle != handle {
            return Err(Problem::Authority);
        }
        Ok(())
    }

    /// The unique existing appeal is returned only to the same authenticated
    /// subject; even a new inbox ID must not create another appeal.
    pub fn replay(
        self,
        current: Current,
        appellant: Appellant,
        filing: Filing,
    ) -> Result<Self, Problem> {
        self.authenticate(current, appellant, filing.handle)?;
        if filing.inbox_id == 0 || filing.statement_id == Some(0) {
            return Err(Problem::Config);
        }
        if self
            .materials
            .iter()
            .flatten()
            .any(|m| m.inbox_id == filing.inbox_id && m.statement_id != filing.statement_id)
        {
            return Err(Problem::Conflict);
        }
        Ok(self)
    }

    pub fn own_view(
        self,
        current: Current,
        appellant: Appellant,
        handle: Handle,
    ) -> Result<OwnView, Problem> {
        self.authenticate(current, appellant, handle)?;
        let (phase, reason) = match self.phase {
            Phase::New => (OwnPhase::Received, None),
            Phase::Review => (OwnPhase::UnderReview, None),
            Phase::Clarification { reason_id } => {
                (OwnPhase::ClarificationRequested, Some(reason_id))
            }
            Phase::Decided(d) => (
                match d.verdict {
                    Verdict::Uphold => OwnPhase::Upheld,
                    Verdict::Amend => OwnPhase::AmendmentAccepted,
                    Verdict::Revoke => OwnPhase::Revoked,
                },
                Some(d.reason_id),
            ),
        };
        Ok(OwnView {
            case_id: self.original.case_id,
            measure: self.original.measure,
            original_reason: self.original.reason_id,
            phase,
            result_reason: reason,
            recovery: self.recovery.own_view(),
            central_review_needed: self.original.shared_derived,
        })
    }

    pub fn review_view(
        self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<ReviewView, Problem> {
        self.check(current)?;
        if request.capability != Capability::ReviewAppeals || request.actor == self.original.subject
        {
            return Err(Problem::Authority);
        }
        authorize(request, grant, current).map_err(Problem::Access)?;
        Ok(ReviewView {
            appeal_id: self.id,
            version: self.version,
            original: self.original,
            phase: self.phase,
            statements: self.materials.map(|m| m.and_then(|m| m.statement_id)),
            recovery: self.recovery,
        })
    }

    pub fn begin(
        mut self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: ReviewFacts,
        independence: Independence,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        review_access(self.original, current, request, grant, facts, independence)?;
        if self.phase == Phase::Review {
            return Ok(self);
        }
        if self.phase != Phase::New {
            return Err(Problem::WrongPhase);
        }
        self.phase = Phase::Review;
        Ok(self.changed(current))
    }

    pub fn clarify(
        mut self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: ReviewFacts,
        independence: Independence,
        reason_id: u64,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        review_access(self.original, current, request, grant, facts, independence)?;
        if self.phase != Phase::Review || reason_id == 0 {
            return Err(Problem::WrongPhase);
        }
        if self.rounds >= MAX_CLARIFICATIONS {
            return Err(Problem::Capacity);
        }
        self.phase = Phase::Clarification { reason_id };
        Ok(self.changed(current))
    }

    pub fn answer(
        mut self,
        current: Current,
        appellant: Appellant,
        filing: Filing,
        rate: Rate,
        clarification_version: u64,
    ) -> Result<Self, Problem> {
        self.authenticate(current, appellant, filing.handle)?;
        if filing.inbox_id == 0 || filing.statement_id.is_none_or(|id| id == 0) {
            return Err(Problem::Config);
        }
        if let Some(old) = self
            .materials
            .iter()
            .flatten()
            .find(|m| m.inbox_id == filing.inbox_id)
        {
            return if old.statement_id == filing.statement_id {
                Ok(self)
            } else {
                Err(Problem::Conflict)
            };
        }
        if !matches!(self.phase, Phase::Clarification { .. }) {
            return Err(Problem::WrongPhase);
        }
        if clarification_version != self.version {
            return Err(Problem::Stale);
        }
        if self.rounds >= MAX_CLARIFICATIONS {
            return Err(Problem::Capacity);
        }
        rate.check(self.original, current)?;
        self.rounds += 1;
        self.materials[self.rounds] = Some(Material {
            inbox_id: filing.inbox_id,
            statement_id: filing.statement_id,
        });
        self.phase = Phase::Review;
        Ok(self.changed(current))
    }

    pub fn resolve(
        mut self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: ReviewFacts,
        decision: Decision,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        review_access(
            self.original,
            current,
            request,
            grant,
            facts,
            decision.independence,
        )?;
        if let Phase::Decided(old) = self.phase {
            return if old == decision {
                Ok(self)
            } else {
                Err(Problem::Closed)
            };
        }
        if self.phase != Phase::Review {
            return Err(Problem::WrongPhase);
        }
        if decision.id == 0
            || decision.id == self.original.decision_id
            || decision.reason_id == 0
            || decision.actor != request.actor
            || decision.policy_revision != current.policy_revision
            || decision.at != current.now
        {
            return Err(Problem::Conflict);
        }
        if decision.verdict != Verdict::Revoke && facts.evidence != Evidence::Available {
            return Err(Problem::Coverage);
        }
        self.phase = Phase::Decided(decision);
        self.recovery = match decision.verdict {
            Verdict::Uphold => RecoveryState::NotRequired,
            Verdict::Amend => RecoveryState::Manual,
            Verdict::Revoke => RecoveryState::Pending,
        };
        Ok(self.changed(current))
    }

    /// Internal correlation only. No central record identity is exposed to
    /// the appellant. TOR supplies the exact committed decision-use linkage.
    pub(in crate::guard) fn shared_case(self) -> Option<(u64, Original)> {
        self.original
            .shared_derived
            .then_some((self.id, self.original))
    }

    pub(super) fn revoked(self) -> Result<Decision, Problem> {
        match self.phase {
            Phase::Decided(d) if d.verdict == Verdict::Revoke => Ok(d),
            _ => Err(Problem::WrongPhase),
        }
    }
}
