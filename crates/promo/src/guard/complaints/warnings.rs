use super::{reviewer, Confirmed, Object, Participant, Problem, Violation};
use crate::guard::policy::{
    authorize, AccessRequest, Capability, Community, Current, Grant, Subject,
};

pub const MAX_WARNINGS: usize = 256;
pub const MAX_LIFETIME: u64 = 365 * 86400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Measure {
    ReviewMute,
    ReviewTemporaryBan,
    ReviewOther,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Threshold {
    pub count: usize,
    pub next: Measure,
}

#[derive(Clone, Copy)]
pub struct WarningPolicy<'a> {
    pub community: Community,
    pub revision: u64,
    pub allowed: &'a [Violation],
    pub lifetime: u64,
    pub threshold: Option<Threshold>,
}

impl WarningPolicy<'_> {
    fn valid(self, current: Current) -> bool {
        self.community == current.community
            && self.revision == current.policy_revision
            && !self.allowed.is_empty()
            && self.allowed.len() <= 5
            && (1..=MAX_LIFETIME).contains(&self.lifetime)
            && self
                .threshold
                .is_none_or(|t| (2..=MAX_WARNINGS).contains(&t.count))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CorrectionKind {
    Revoked,
    Reconsidered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Correction {
    pub kind: CorrectionKind,
    pub reviewer: Subject,
    pub reason_id: u64,
    pub at: u64,
    pub policy_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WarningState {
    Active,
    Expired,
    Revoked,
    Reconsidered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Warning {
    pub decision_id: u64,
    pub case_id: u64,
    pub object: Object,
    pub object_revision: u64,
    pub reason_id: u64,
    pub kind: Violation,
    pub policy_revision: u64,
    pub issued_at: u64,
    pub expires_at: u64,
    pub issued_by: Subject,
    pub correction: Option<Correction>,
}

impl Warning {
    pub fn state(self, now: u64) -> WarningState {
        match self.correction.map(|c| c.kind) {
            Some(CorrectionKind::Revoked) => WarningState::Revoked,
            Some(CorrectionKind::Reconsidered) => WarningState::Reconsidered,
            None if now >= self.expires_at => WarningState::Expired,
            None => WarningState::Active,
        }
    }

    fn active(self, now: u64) -> bool {
        self.issued_at <= now && self.state(now) == WarningState::Active
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Pending,
    InFlight,
    Confirmed,
    Unknown,
    Cancelled,
}

/// This is a review reservation, never a permission to execute a sanction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reservation {
    pub decision_id: u64,
    pub policy_revision: u64,
    pub threshold: Threshold,
    pub effect: Effect,
    pub needs_review: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Summary {
    pub active: usize,
    pub current_policy: usize,
    pub reservation: Option<Reservation>,
}

/// Pure per-community, per-user ledger. Durable TOR storage is authoritative.
/// No global reputation, raw text, external calls or implicit policy defaults.
#[derive(Clone)]
pub struct WarningLedger {
    community: Community,
    subject: Subject,
    version: u64,
    updated_at: u64,
    warnings: Vec<Warning>,
    reservation: Option<Reservation>,
}

impl WarningLedger {
    pub fn new(community: Community, subject: Subject, now: u64) -> Result<Self, Problem> {
        if !community.valid() || !matches!(subject, Subject::User(id) if id > 0) {
            return Err(Problem::Scope);
        }
        Ok(Self {
            community,
            subject,
            version: 0,
            updated_at: now,
            warnings: Vec::new(),
            reservation: None,
        })
    }

    pub(in crate::guard) fn appeal_scope(&self) -> (Community, Subject) {
        (self.community, self.subject)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    fn check(&self, current: Current) -> Result<(), Problem> {
        if current.community != self.community || current.policy_revision == 0 {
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

    fn changed(&self, current: Current) -> Self {
        let mut next = self.clone();
        next.version += 1;
        next.updated_at = current.now;
        next
    }

    fn count(&self, now: u64, revision: Option<u64>) -> usize {
        self.warnings
            .iter()
            .filter(|w| w.active(now) && revision.is_none_or(|r| w.policy_revision == r))
            .count()
    }

    fn summary(&self, current: Current) -> Summary {
        Summary {
            active: self.count(current.now, None),
            current_policy: self.count(current.now, Some(current.policy_revision)),
            reservation: self.reservation,
        }
    }

    pub fn own_count(&self, current: Current, participant: Participant) -> Result<usize, Problem> {
        self.check(current)?;
        if Subject::User(participant.check(current)?) != self.subject {
            return Err(Problem::Authority);
        }
        Ok(self.count(current.now, None))
    }

    pub fn review(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<(&[Warning], Summary), Problem> {
        self.check(current)?;
        let actor = reviewer(current, request, grant)?;
        if actor == self.subject {
            return Err(Problem::Authority);
        }
        Ok((&self.warnings, self.summary(current)))
    }

    /// The caller loads the latest committed, unrevoked confirmation and
    /// atomically commits the new ledger version with the notification intent.
    pub fn issue(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        proof: Confirmed,
        policy: WarningPolicy<'_>,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        if request.capability != Capability::Warn || request.actor == self.subject {
            return Err(Problem::Authority);
        }
        authorize(request, grant, current).map_err(Problem::Access)?;
        if !policy.valid(current) || !policy.allowed.contains(&proof.kind) {
            return Err(Problem::Config);
        }
        if proof.object.community != self.community
            || proof.subject != self.subject
            || proof.decision.policy_revision != current.policy_revision
            || proof.decision.at > current.now
            || proof.decision.reviewer == self.subject
        {
            return Err(Problem::Scope);
        }
        if let Some(old) = self
            .warnings
            .iter()
            .find(|w| w.decision_id == proof.decision.id || w.object == proof.object)
        {
            return if old.decision_id == proof.decision.id
                && old.object == proof.object
                && old.case_id == proof.case_id
                && old.object_revision == proof.revision
                && old.reason_id == proof.decision.reason_id
                && old.kind == proof.kind
                && old.policy_revision == proof.decision.policy_revision
            {
                Ok(self.clone())
            } else {
                Err(Problem::Conflict)
            };
        }
        if self.warnings.len() >= MAX_WARNINGS {
            return Err(Problem::Capacity);
        }
        let expires_at = current
            .now
            .checked_add(policy.lifetime)
            .ok_or(Problem::Config)?;
        let before = self.count(current.now, Some(current.policy_revision));
        let mut next = self.changed(current);
        next.reconcile_reservation(current);
        next.warnings.push(Warning {
            decision_id: proof.decision.id,
            case_id: proof.case_id,
            object: proof.object,
            object_revision: proof.revision,
            reason_id: proof.decision.reason_id,
            kind: proof.kind,
            policy_revision: current.policy_revision,
            issued_at: current.now,
            expires_at,
            issued_by: request.actor,
            correction: None,
        });
        if let Some(threshold) = policy.threshold {
            if before < threshold.count
                && before + 1 >= threshold.count
                && next
                    .reservation
                    .is_none_or(|r| r.effect == Effect::Cancelled)
            {
                next.reservation = Some(Reservation {
                    decision_id: proof.decision.id,
                    policy_revision: current.policy_revision,
                    threshold,
                    effect: Effect::Pending,
                    needs_review: false,
                });
            }
        }
        Ok(next)
    }

    /// Keep history; a correction never deletes or silently reissues a warning.
    pub fn correct(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        decision_id: u64,
        correction: Correction,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        let actor = reviewer(current, request, grant)?;
        if actor == self.subject
            || correction.reviewer != actor
            || correction.reason_id == 0
            || correction.at != current.now
            || correction.policy_revision != current.policy_revision
        {
            return Err(Problem::Authority);
        }
        let index = self
            .warnings
            .iter()
            .position(|w| w.decision_id == decision_id)
            .ok_or(Problem::NotFound)?;
        if let Some(old) = self.warnings[index].correction {
            return if old == correction {
                Ok(self.clone())
            } else {
                Err(Problem::Conflict)
            };
        }
        let mut next = self.changed(current);
        next.warnings[index].correction = Some(correction);
        next.reconcile_reservation(current);
        Ok(next)
    }

    fn reconcile_reservation(&mut self, current: Current) {
        let Some(mut r) = self.reservation else {
            return;
        };
        let trigger_active = self
            .warnings
            .iter()
            .any(|w| w.decision_id == r.decision_id && w.active(current.now));
        if !current.enabled
            || current.policy_revision != r.policy_revision
            || !trigger_active
            || self.count(current.now, Some(r.policy_revision)) < r.threshold.count
        {
            match r.effect {
                Effect::Pending => r.effect = Effect::Cancelled,
                Effect::InFlight | Effect::Confirmed | Effect::Unknown => r.needs_review = true,
                Effect::Cancelled => {}
            }
        }
        self.reservation = Some(r);
    }

    pub fn tick(&self, current: Current) -> Result<Self, Problem> {
        self.check(current)?;
        let mut next = self.clone();
        next.reconcile_reservation(current);
        if next.reservation != self.reservation {
            next.version += 1;
            next.updated_at = current.now;
        }
        Ok(next)
    }

    /// Record the correlated authoritative action state, not a command.
    /// No retries or new action IDs from an ambiguous external result.
    pub fn record_effect(
        &self,
        current: Current,
        decision_id: u64,
        effect: Effect,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        let mut next = self.tick(current)?;
        let mut r = next.reservation.ok_or(Problem::NotFound)?;
        if r.decision_id != decision_id {
            return Err(Problem::Conflict);
        }
        if r.effect == effect {
            return Ok(next);
        }
        if !matches!(
            (r.effect, effect),
            (Effect::Pending, Effect::InFlight)
                | (Effect::InFlight, Effect::Confirmed | Effect::Unknown)
        ) {
            return Err(Problem::Conflict);
        }
        r.effect = effect;
        if effect == Effect::Unknown {
            r.needs_review = true;
        }
        next.reservation = Some(r);
        next.version = self.version + 1;
        next.updated_at = current.now;
        Ok(next)
    }
}
