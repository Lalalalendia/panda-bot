use super::{Appeal, Measure, Problem};
use crate::guard::complaints::{Correction, CorrectionKind, WarningLedger};
use crate::guard::policy::{
    authorize, validate_intent, AccessRequest, Action, ActionError, Capability, Current,
    ExistingSanction, Grant, Intent, MemberState, SanctionKind, TargetFacts,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryKind {
    UnbanOnlyIfBanned,
    ReviewMuteBaseline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryState {
    NotRequired,
    Pending,
    Manual,
    LocalCorrected,
    CancelledBeforeDispatch,
    NotRestorable,
    Awaiting { attempt: u64, kind: RecoveryKind },
    Confirmed { attempt: u64, kind: RecoveryKind },
    Unknown { attempt: u64, kind: RecoveryKind },
    Rejected { attempt: u64, kind: RecoveryKind },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnRecovery {
    NotRequired,
    Pending,
    ManualReview,
    WarningCorrected,
    CancelledBeforeDispatch,
    NotRestorable,
    ExternalConfirmed,
    ExternalUnknown,
    ExternalRejected,
}

impl RecoveryState {
    pub(super) fn own_view(self) -> OwnRecovery {
        match self {
            Self::NotRequired => OwnRecovery::NotRequired,
            Self::Pending | Self::Awaiting { .. } => OwnRecovery::Pending,
            Self::Manual => OwnRecovery::ManualReview,
            Self::LocalCorrected => OwnRecovery::WarningCorrected,
            Self::CancelledBeforeDispatch => OwnRecovery::CancelledBeforeDispatch,
            Self::NotRestorable => OwnRecovery::NotRestorable,
            Self::Confirmed { .. } => OwnRecovery::ExternalConfirmed,
            Self::Unknown { .. } => OwnRecovery::ExternalUnknown,
            Self::Rejected { .. } => OwnRecovery::ExternalRejected,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginalEffect {
    Pending,
    InFlight,
    Confirmed,
    CancelledBeforeDispatch,
    Unknown,
}

/// Latest authoritative original-effect and ownership snapshot. An equal
/// Telegram member status is not evidence that Panda owns a restriction.
#[derive(Clone, Copy)]
pub struct EffectFacts {
    pub decision_id: u64,
    pub original_revision: u64,
    pub policy_revision: u64,
    pub target: TargetFacts,
    pub effect: OriginalEffect,
    pub complete: bool,
    pub ownership_verified: bool,
    pub other_active_restriction: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Plan {
    CancelOriginalIntent,
    RecordCancelled,
    NotRestorable,
    Review(RecoveryKind),
    Manual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Receipt {
    Confirmed,
    Rejected,
    Unknown,
}

impl Appeal {
    /// Proposes an atomic update of both the appeal and the local warning ledger.
    /// Requires an independent current ReviewReports delegation in addition to
    /// the already recorded appeal decision. Caller commits both versions or neither.
    pub fn correct_warning(
        mut self,
        ledger: &WarningLedger,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<(Self, WarningLedger), Problem> {
        self.check(current)?;
        let decision = self.revoked()?;
        if self.original.measure != Measure::Warning
            || self.recovery != RecoveryState::Pending
            || request.capability != Capability::ReviewReports
            || request.actor != decision.actor
            || decision.policy_revision != current.policy_revision
            || ledger.appeal_scope() != (self.original.community, self.original.subject)
        {
            return Err(Problem::Conflict);
        }
        authorize(
            AccessRequest {
                capability: Capability::ReviewAppeals,
                ..request
            },
            grant,
            current,
        )
        .map_err(Problem::Access)?;
        let (history, _) = ledger
            .review(current, request, grant)
            .map_err(|_| Problem::Authority)?;
        let warning = history
            .iter()
            .find(|w| w.decision_id == self.original.decision_id)
            .ok_or(Problem::Conflict)?;
        if warning.case_id != self.original.case_id
            || warning.issued_by != self.original.author
            || warning.reason_id != self.original.reason_id
            || warning.issued_at != self.original.issued_at
            || warning.policy_revision != self.original.policy_revision
            || warning.correction.is_some()
        {
            return Err(Problem::Conflict);
        }
        let corrected = ledger
            .correct(
                current,
                request,
                grant,
                self.original.decision_id,
                Correction {
                    kind: CorrectionKind::Revoked,
                    reviewer: request.actor,
                    reason_id: decision.reason_id,
                    at: current.now,
                    policy_revision: current.policy_revision,
                },
            )
            .map_err(|_| Problem::Manual)?;
        self.recovery = RecoveryState::LocalCorrected;
        Ok((self.changed(current), corrected))
    }

    /// No external execution. Every possible restoration remains a review
    /// proposal, fenced by the exact original sanction and current target.
    pub fn plan_recovery(
        self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: EffectFacts,
    ) -> Result<Plan, Problem> {
        self.check(current)?;
        self.revoked()?;
        if self.recovery != RecoveryState::Pending || self.original.measure == Measure::Warning {
            return Err(Problem::WrongPhase);
        }
        if request.capability != Capability::Restore || request.actor == self.original.subject {
            return Err(Problem::Authority);
        }
        authorize(request, grant, current).map_err(Problem::Access)?;
        let target = facts.target;
        if facts.decision_id != self.original.decision_id
            || facts.original_revision != self.original.revision
            || facts.policy_revision != current.policy_revision
            || target.community != self.original.community
            || target.subject != self.original.subject
            || target.revision == 0
            || target.observed_at > current.now
            || current.now >= target.valid_until
            || !facts.complete
        {
            return Err(Problem::Stale);
        }
        match facts.effect {
            OriginalEffect::Pending => return Ok(Plan::CancelOriginalIntent),
            OriginalEffect::CancelledBeforeDispatch => return Ok(Plan::RecordCancelled),
            OriginalEffect::Unknown | OriginalEffect::InFlight => return Ok(Plan::Manual),
            OriginalEffect::Confirmed => {}
        }
        let (sanction_id, kind, review, expected_state) = match self.original.measure {
            Measure::Delete | Measure::Kick => return Ok(Plan::NotRestorable),
            Measure::Ban { sanction_id } => (
                sanction_id,
                SanctionKind::Ban,
                RecoveryKind::UnbanOnlyIfBanned,
                MemberState::Banned,
            ),
            Measure::Mute { sanction_id } => (
                sanction_id,
                SanctionKind::Mute,
                RecoveryKind::ReviewMuteBaseline,
                MemberState::Restricted,
            ),
            Measure::Warning => return Err(Problem::WrongPhase),
        };
        if !facts.ownership_verified
            || facts.other_active_restriction
            || target.state != expected_state
            || target.existing
                != (ExistingSanction::Local {
                    id: sanction_id,
                    kind,
                })
        {
            return Ok(Plan::Manual);
        }
        let intent = Intent {
            access: request,
            case_id: self.original.case_id,
            intent_id: self.id,
            reason_id: self.revoked()?.reason_id,
            target: self.original.subject,
            target_revision: target.revision,
            action: Action::Restore { sanction_id, kind },
        };
        match validate_intent(intent, grant, current, target) {
            Err(ActionError::ManualOnly) => Ok(Plan::Review(review)),
            _ => Ok(Plan::Manual),
        }
    }

    /// Record cancellation only from a confirmed durable outbox cancellation,
    /// not from a cancellation proposal. Delete/kick cannot be reversed here.
    pub fn settle_without_restoration(
        mut self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: EffectFacts,
    ) -> Result<Self, Problem> {
        self.recovery = match self.plan_recovery(current, request, grant, facts)? {
            Plan::RecordCancelled => RecoveryState::CancelledBeforeDispatch,
            Plan::NotRestorable => RecoveryState::NotRestorable,
            Plan::Manual => RecoveryState::Manual,
            _ => return Err(Problem::WrongPhase),
        };
        Ok(self.changed(current))
    }

    /// Record an already reserved manual recovery attempt. This does not
    /// authorize dispatch or construct a Telegram request. TOR must persist
    /// an audited human-approved action, exact generation and baseline.
    pub fn record_manual_attempt(
        mut self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        facts: EffectFacts,
        attempt: u64,
    ) -> Result<Self, Problem> {
        if attempt == 0 {
            return Err(Problem::Config);
        }
        let Plan::Review(kind) = self.plan_recovery(current, request, grant, facts)? else {
            return Err(Problem::Manual);
        };
        self.recovery = RecoveryState::Awaiting { attempt, kind };
        Ok(self.changed(current))
    }

    /// Correlated receipt from a trusted durable action ledger. A successful
    /// unban is not a rejoin; a successful mute recovery is not a promise of
    /// any particular current permissions. Unknown/rejected is not retried.
    pub fn record_receipt(
        mut self,
        current: Current,
        attempt: u64,
        receipt: Receipt,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        let (expected, kind) = match self.recovery {
            RecoveryState::Awaiting { attempt, kind } => (attempt, kind),
            RecoveryState::Confirmed { attempt: old, .. }
                if old == attempt && receipt == Receipt::Confirmed =>
            {
                return Ok(self)
            }
            RecoveryState::Rejected { attempt: old, .. }
                if old == attempt && receipt == Receipt::Rejected =>
            {
                return Ok(self)
            }
            RecoveryState::Unknown { attempt: old, .. }
                if old == attempt && receipt == Receipt::Unknown =>
            {
                return Ok(self)
            }
            _ => return Err(Problem::WrongPhase),
        };
        if expected != attempt {
            return Err(Problem::Conflict);
        }
        self.recovery = match receipt {
            Receipt::Confirmed => RecoveryState::Confirmed { attempt, kind },
            Receipt::Rejected => RecoveryState::Rejected { attempt, kind },
            Receipt::Unknown => RecoveryState::Unknown { attempt, kind },
        };
        Ok(self.changed(current))
    }
}
