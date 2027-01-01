use super::{
    admission, Callback, Config, Contact, Decision, Delivery, Flow, Handle, Key, Live, Membership,
    Problem, Receipt, Round, Status, Verdict, Verify, MAX_ATTEMPTS,
};

/// A proposed durable value; fields are private to prevent untrusted creation.
/// TOR owns version CAS, serialization, callback IDs, audit and effects.
#[derive(Clone, Copy)]
pub struct Session {
    key: Key,
    config: Config,
    version: u64,
    updated_at: u64,
    deadline: u64,
    contact: Contact,
    restriction: Option<u64>,
    round: Round,
    rounds: [Option<Handle>; MAX_ATTEMPTS as usize],
    callbacks: [u64; MAX_ATTEMPTS as usize],
    attempts: u8,
    message: Option<i64>,
    status: Status,
}

impl Session {
    pub fn create(config: Config, live: Live, round: Round) -> Result<Self, Problem> {
        if !config.valid() || !round.valid(config.kind) {
            return Err(Problem::Config);
        }
        if config.revision != live.policy_revision
            || admission::plan(live) != admission::Admission::Challenge
        {
            return Err(Problem::Authority);
        }
        let deadline = live.contact.limit(
            live.now
                .checked_add(config.timeout)
                .ok_or(Problem::Config)?,
        );
        let mut rounds = [None; MAX_ATTEMPTS as usize];
        rounds[0] = Some(round.handle);
        Ok(Self {
            key: live.key,
            config,
            version: 1,
            updated_at: live.now,
            deadline,
            contact: live.contact,
            restriction: match live.membership {
                Membership::RestrictedOwned(id) => Some(id),
                _ => None,
            },
            round,
            rounds,
            callbacks: [0; MAX_ATTEMPTS as usize],
            attempts: 0,
            message: None,
            status: Status::Created,
        })
    }

    pub fn key(self) -> Key {
        self.key
    }

    pub fn status(self) -> Status {
        self.status
    }

    pub fn restriction_id(self) -> Option<u64> {
        self.restriction
    }

    pub fn policy_revision(self) -> u64 {
        self.config.revision
    }

    pub fn updated_at(self) -> u64 {
        self.updated_at
    }

    pub fn version(self) -> u64 {
        self.version
    }

    pub fn attempts_left(self) -> u8 {
        self.config.attempts - self.attempts
    }

    pub fn deadline(self) -> u64 {
        self.deadline
    }

    pub fn round(self) -> Round {
        self.round
    }

    fn validate(self, live: Live) -> Result<(), Problem> {
        if live.key != self.key {
            return Err(Problem::Scope);
        }
        if live.now < self.updated_at || self.version == u64::MAX {
            return Err(Problem::Stale);
        }
        Ok(())
    }

    fn changed(mut self, now: u64, status: Status) -> Self {
        self.version += 1;
        self.updated_at = now;
        self.status = status;
        self
    }

    fn matching_membership(self, live: Live) -> bool {
        match self.key.flow {
            Flow::Request => live.membership == Membership::Pending && live.can_invite,
            Flow::Member => {
                self.restriction
                    .is_some_and(|id| live.membership == Membership::RestrictedOwned(id))
                    && live.can_restrict
                    && live.supergroup
            }
        }
    }

    fn active(self, live: Live) -> bool {
        live.fresh()
            && live.enabled
            && live.continuous
            && !live.uncertain_lists()
            && !live.exempt()
            && live.policy_revision == self.config.revision
            && self.matching_membership(live)
            && live.contact == self.contact
            && live.contact_valid()
    }

    fn stop_status(self, live: Live) -> Status {
        if live.fresh()
            && self.key.flow == Flow::Request
            && live.membership == Membership::ExternalApproval
            && !matches!(self.status, Status::Acting { .. })
        {
            Status::ExternalApproval
        } else if live.fresh()
            && self.restriction.is_none()
            && (!live.enabled || live.policy_revision != self.config.revision || live.exempt())
            && !matches!(self.status, Status::Acting { .. })
        {
            Status::Cancelled
        } else {
            Status::Manual
        }
    }

    fn expired_status(self) -> Status {
        match self.key.flow {
            Flow::Request => Status::Decided(Decision::DeclineRequest),
            Flow::Member => Status::Decided(Decision::ReviewFailure),
        }
    }

    /// Periodic tick or authority change. An undelivered challenge can never
    /// be classified as a failed participant. Unknown external effects are
    /// not reissued; reconciliation is manual.
    pub fn reconcile(self, live: Live) -> Result<Self, Problem> {
        self.validate(live)?;
        if matches!(
            self.status,
            Status::Confirmed(_) | Status::ExternalApproval | Status::Cancelled | Status::Manual
        ) {
            return Ok(self);
        }
        if !self.active(live) {
            return Ok(self.changed(live.now, self.stop_status(live)));
        }
        if live.now < self.deadline {
            return Ok(self);
        }
        let status = match self.status {
            Status::Pending => self.expired_status(),
            Status::Created | Status::Retry | Status::Acting { .. } => Status::Manual,
            Status::Decided(_) => Status::Manual,
            _ => return Ok(self),
        };
        Ok(self.changed(live.now, status))
    }

    pub fn delivery(
        mut self,
        live: Live,
        handle: Handle,
        delivery: Delivery,
    ) -> Result<Self, Problem> {
        self.validate(live)?;
        if self.status != Status::Created {
            return Err(Problem::WrongPhase);
        }
        if handle != self.round.handle {
            return Err(Problem::InvalidRound);
        }
        if !self.active(live) {
            return Ok(self.changed(live.now, self.stop_status(live)));
        }
        if live.now >= self.deadline {
            return Ok(self.changed(live.now, Status::Manual));
        }
        if let Delivery::Confirmed { message } = delivery {
            if message > 0 {
                self.message = Some(message);
                return Ok(self.changed(live.now, Status::Pending));
            }
        }
        Ok(self.changed(live.now, Status::Manual))
    }

    pub fn answer(
        mut self,
        live: Live,
        answer: Callback,
        verifier: &impl Verify,
    ) -> Result<Self, Problem> {
        self.validate(live)?;
        if answer.key != self.key || answer.actor != self.key.user || answer.contact != self.contact
        {
            return Err(Problem::Scope);
        }
        if answer.inbox_id == 0 {
            return Err(Problem::InvalidCallback);
        }
        if self.callbacks.contains(&answer.inbox_id) {
            return Err(Problem::Duplicate);
        }
        if self.status != Status::Pending {
            return Err(Problem::WrongPhase);
        }
        if answer.handle != self.round.handle
            || answer.choice >= self.round.choices
            || self.message != Some(answer.message)
        {
            return Err(Problem::InvalidCallback);
        }
        if !self.active(live) {
            return Ok(self.changed(live.now, self.stop_status(live)));
        }
        if live.now >= self.deadline {
            return Ok(self.changed(live.now, self.expired_status()));
        }
        let verdict = verifier.check(self.key, self.round, answer.choice);
        if verdict == Verdict::Unavailable {
            return Ok(self.changed(live.now, Status::Manual));
        }
        self.callbacks[usize::from(self.attempts)] = answer.inbox_id;
        self.attempts += 1;
        let status = if verdict == Verdict::Correct {
            Status::Decided(match self.key.flow {
                Flow::Request => Decision::ApproveRequest,
                Flow::Member => Decision::ReviewRestore,
            })
        } else if self.attempts_left() == 0 {
            self.expired_status()
        } else {
            Status::Retry
        };
        Ok(self.changed(live.now, status))
    }

    /// New round must have a fresh handle and confirmed delivery. It cannot
    /// extend the original deadline, recycle an earlier handle or reset attempts.
    pub fn retry(mut self, live: Live, round: Round) -> Result<Self, Problem> {
        self.validate(live)?;
        if self.status != Status::Retry {
            return Err(Problem::WrongPhase);
        }
        if !self.active(live) {
            return Ok(self.changed(live.now, self.stop_status(live)));
        }
        if live.now >= self.deadline {
            return Ok(self.changed(live.now, Status::Manual));
        }
        if !round.valid(self.config.kind) || self.rounds.contains(&Some(round.handle)) {
            return Err(Problem::InvalidRound);
        }
        self.rounds[usize::from(self.attempts)] = Some(round.handle);
        self.round = round;
        self.message = None;
        Ok(self.changed(live.now, Status::Created))
    }

    /// Reserve exactly one attempt before the external action, after fresh
    /// rights and episode checks. Member restoration/failure remains manual.
    pub fn handoff(self, live: Live, attempt: u64) -> Result<Self, Problem> {
        self.validate(live)?;
        let Status::Decided(decision) = self.status else {
            return Err(Problem::WrongPhase);
        };
        if !self.active(live) {
            return Ok(self.changed(live.now, self.stop_status(live)));
        }
        if attempt == 0
            || !matches!(
                decision,
                Decision::ApproveRequest | Decision::DeclineRequest
            )
        {
            return Err(Problem::Authority);
        }
        // A pass cannot approve after its deadline. A decline is only
        // eligible while the exact pending request and contact remain current.
        if live.now - self.updated_at > 30
            || (decision == Decision::ApproveRequest && live.now >= self.deadline)
        {
            return Ok(self.changed(live.now, Status::Manual));
        }
        Ok(self.changed(live.now, Status::Acting { decision, attempt }))
    }

    pub fn receipt(self, live: Live, attempt: u64, result: Receipt) -> Result<Self, Problem> {
        self.validate(live)?;
        let Status::Acting {
            decision,
            attempt: expected,
        } = self.status
        else {
            return Err(Problem::WrongPhase);
        };
        if attempt != expected {
            return Err(Problem::Stale);
        }
        // Authoritative receipt may arrive after membership changed. If
        // the policy/episode observation is uncertain, reconcile manually.
        let status = if live.fresh()
            && live.policy_revision == self.config.revision
            && result == Receipt::Confirmed
        {
            Status::Confirmed(decision)
        } else {
            Status::Manual
        };
        Ok(self.changed(live.now, status))
    }
}
