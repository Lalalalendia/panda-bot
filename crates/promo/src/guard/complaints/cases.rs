use super::types::*;
use crate::guard::policy::{AccessRequest, Current, Grant, Subject};

#[derive(Clone, Copy)]
struct Report {
    id: u64,
    reporter: u64,
    category: Category,
    withdrawn: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Decision {
    pub id: u64,
    pub reason_id: u64,
    pub reviewer: Subject,
    pub policy_revision: u64,
    pub at: u64,
}

/// Constructed only by an authorized resolution of a verified case.
#[derive(Clone, Copy)]
pub struct Confirmed {
    pub(super) case_id: u64,
    pub(super) object: Object,
    pub(super) revision: u64,
    pub(super) subject: Subject,
    pub(super) kind: Violation,
    pub(super) decision: Decision,
}

#[derive(Clone, Copy)]
pub enum Resolution {
    Reject,
    Confirm {
        evidence: ReviewEvidence,
        kind: Violation,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReviewView {
    pub case_id: u64,
    pub version: u64,
    pub object: Object,
    pub source: Source,
    pub status: Status,
    pub active_reports: usize,
    pub decision: Option<Decision>,
    pub source_change: Option<Decision>,
}

/// Pure per-case value; no public reporter list or raw evidence.
#[derive(Clone)]
pub struct Case {
    id: u64,
    config: Config,
    object: Object,
    source: Source,
    version: u64,
    updated_at: u64,
    status: Status,
    reports: Vec<Report>,
    decision: Option<Decision>,
    confirmed: Option<Confirmed>,
    source_change: Option<Decision>,
}

impl Case {
    pub fn create(
        id: u64,
        config: Config,
        current: Current,
        submission: Submission,
        rate: Rate,
    ) -> Result<Self, Problem> {
        if id == 0 || !submission.object.valid() || submission.object.community != config.community
        {
            return Err(Problem::Scope);
        }
        let empty = Self {
            id,
            config,
            object: submission.object,
            source: submission.source,
            version: 0,
            updated_at: current.now,
            status: Status::New,
            reports: Vec::new(),
            decision: None,
            confirmed: None,
            source_change: None,
        };
        empty.submit(current, submission, rate)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    fn check(&self, current: Current) -> Result<(), Problem> {
        if self.config.community != current.community
            || self.config.policy_revision != current.policy_revision
        {
            return Err(Problem::Scope);
        }
        if current.now < self.updated_at || self.version == u64::MAX {
            return Err(Problem::Stale);
        }
        Ok(())
    }

    fn open(&self) -> bool {
        matches!(self.status, Status::New | Status::Review)
    }

    fn changed(&self, current: Current) -> Self {
        let mut next = self.clone();
        next.version += 1;
        next.updated_at = current.now;
        next
    }

    /// Duplicate submission is idempotent; another reporter is not another
    /// case or another confirmed violation. TOR must CAS both case and rate.
    pub fn submit(
        &self,
        current: Current,
        submission: Submission,
        rate: Rate,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        self.config.check(current)?;
        let reporter = submission.participant.check(current)?;
        if submission.object != self.object
            || !submission.source.valid(self.object)
            || submission.id == 0
        {
            return Err(Problem::Scope);
        }
        if submission.source.author() == Some(Subject::User(reporter))
            || self.source.author() == Some(Subject::User(reporter))
        {
            return Err(Problem::Authority);
        }
        if self.reports.iter().any(|r| {
            r.id == submission.id && (r.reporter != reporter || r.category != submission.category)
        }) {
            return Err(Problem::Conflict);
        }
        if submission.source != self.source {
            // Edited/deleted or newly verified evidence cannot silently replace
            // the pinned source. A moderator must independently reconcile it.
            return Err(Problem::Conflict);
        }
        if self
            .reports
            .iter()
            .any(|r| r.reporter == reporter && r.category == submission.category)
        {
            return Ok(self.clone());
        }
        if !self.open() {
            return Err(Problem::Closed);
        }
        self.config.rate(reporter, current, rate)?;
        if self.reports.len() >= MAX_REPORTS {
            return Err(Problem::Capacity);
        }
        let mut next = self.changed(current);
        next.reports.push(Report {
            id: submission.id,
            reporter,
            category: submission.category,
            withdrawn: false,
        });
        Ok(next)
    }

    pub fn withdraw(
        &self,
        current: Current,
        participant: Participant,
        category: Category,
    ) -> Result<Self, Problem> {
        self.check(current)?;
        let reporter = participant.check(current)?;
        let index = self
            .reports
            .iter()
            .position(|r| r.reporter == reporter && r.category == category)
            .ok_or(Problem::NotFound)?;
        if self.reports[index].withdrawn {
            return Ok(self.clone());
        }
        if !self.open() {
            return Err(Problem::Closed);
        }
        let mut next = self.changed(current);
        next.reports[index].withdrawn = true;
        if next.reports.iter().all(|r| r.withdrawn) {
            next.status = Status::Withdrawn;
        }
        Ok(next)
    }

    /// A participant receives only the status of their own submission.
    /// No reporter identity, evidence, count or sanction detail.
    pub fn reporter_status(
        &self,
        current: Current,
        participant: Participant,
        category: Category,
    ) -> Result<ReporterStatus, Problem> {
        self.check(current)?;
        let reporter = participant.check(current)?;
        let report = self
            .reports
            .iter()
            .find(|r| r.reporter == reporter && r.category == category)
            .ok_or(Problem::NotFound)?;
        Ok(if report.withdrawn {
            ReporterStatus::Withdrawn
        } else {
            match self.status {
                Status::New => ReporterStatus::Received,
                Status::Review => ReporterStatus::UnderReview,
                Status::Resolved | Status::Rejected => ReporterStatus::Completed,
                Status::Withdrawn => ReporterStatus::Withdrawn,
            }
        })
    }

    fn authorize_review(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<Subject, Problem> {
        self.check(current)?;
        let actor = reviewer(current, request, grant)?;
        if self.source.author() == Some(actor)
            || self
                .reports
                .iter()
                .any(|r| Subject::User(r.reporter) == actor)
        {
            return Err(Problem::Authority);
        }
        Ok(actor)
    }

    pub fn view(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<ReviewView, Problem> {
        self.authorize_review(current, request, grant)?;
        Ok(ReviewView {
            case_id: self.id,
            version: self.version,
            object: self.object,
            source: self.source,
            status: self.status,
            active_reports: self.reports.iter().filter(|r| !r.withdrawn).count(),
            decision: self.decision,
            source_change: self.source_change,
        })
    }

    pub fn start_review(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<Self, Problem> {
        self.authorize_review(current, request, grant)?;
        if self.status == Status::Review {
            return Ok(self.clone());
        }
        if self.status != Status::New {
            return Err(Problem::Closed);
        }
        let mut next = self.changed(current);
        next.status = Status::Review;
        Ok(next)
    }

    /// Explicit source reconciliation, never an update from another report.
    /// TOR retains the previous version and evidence reference in audit.
    pub fn reconcile_source(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        change: Decision,
        evidence: ReviewEvidence,
    ) -> Result<Self, Problem> {
        let actor = self.authorize_review(current, request, grant)?;
        if self.status != Status::Review {
            return Err(Problem::Closed);
        }
        if change.id == 0
            || change.reason_id == 0
            || change.reviewer != actor
            || change.policy_revision != current.policy_revision
            || change.at != current.now
            || !evidence.verified(self.object, current)
        {
            return Err(Problem::Coverage);
        }
        let Some(author) = evidence.source.author() else {
            return Err(Problem::Coverage);
        };
        if author == actor
            || self.source.author().is_some_and(|old| old != author)
            || self
                .reports
                .iter()
                .any(|r| Subject::User(r.reporter) == author)
        {
            return Err(Problem::Conflict);
        }
        if let (Source::Observed { revision: old, .. }, Source::Observed { revision: new, .. }) =
            (self.source, evidence.source)
        {
            if new < old {
                return Err(Problem::Stale);
            }
        }
        if self.source == evidence.source {
            return Ok(self.clone());
        }
        let mut next = self.changed(current);
        next.source = evidence.source;
        next.source_change = Some(change);
        Ok(next)
    }

    /// No decision by vote/count. Confirming requires independent current
    /// evidence matching the pinned object/revision and an explicit reason.
    pub fn resolve(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
        decision: Decision,
        resolution: Resolution,
    ) -> Result<Self, Problem> {
        let actor = self.authorize_review(current, request, grant)?;
        if self.status != Status::Review {
            return Err(Problem::Closed);
        }
        if decision.id == 0
            || decision.reason_id == 0
            || decision.reviewer != actor
            || decision.policy_revision != current.policy_revision
            || decision.at != current.now
        {
            return Err(Problem::Conflict);
        }
        let mut next = self.changed(current);
        next.decision = Some(decision);
        match resolution {
            Resolution::Reject => next.status = Status::Rejected,
            Resolution::Confirm { evidence, kind } => {
                let source = evidence.source;
                if !current.enabled
                    || source != self.source
                    || !evidence.verified(self.object, current)
                {
                    return Err(Problem::Coverage);
                }
                let Source::Observed {
                    revision, author, ..
                } = source
                else {
                    return Err(Problem::Coverage);
                };
                next.status = Status::Resolved;
                next.confirmed = Some(Confirmed {
                    case_id: self.id,
                    object: self.object,
                    revision,
                    subject: author,
                    kind,
                    decision,
                });
            }
        }
        Ok(next)
    }

    /// Internal evidence projection for independent central review. No reporter
    /// identities leave the case. The committed case and evidence are loaded by TOR.
    pub(in crate::guard) fn memory_proof(
        &self,
        current: Current,
        central_reviewer: Subject,
        evidence: ReviewEvidence,
    ) -> Option<crate::guard::memory::Proof> {
        use crate::guard::memory::{Kind, Proof};
        let proof = self.confirmed?;
        if self.check(current).is_err()
            || self.status != Status::Resolved
            || !current.enabled
            || !evidence.verified(self.object, current)
            || evidence.source != self.source
            || !matches!(proof.subject, Subject::User(id) if id > 0)
            || central_reviewer == proof.subject
            || central_reviewer == proof.decision.reviewer
            || self
                .source_change
                .is_some_and(|change| change.reviewer == central_reviewer)
            || self
                .reports
                .iter()
                .any(|r| Subject::User(r.reporter) == central_reviewer)
        {
            return None;
        }
        let kind = match proof.kind {
            Violation::Spam => Kind::Spam,
            Violation::Scam => Kind::Scam,
            Violation::Raid => Kind::Raid,
            Violation::Harassment | Violation::Other => return None,
        };
        Some(Proof {
            community: self.object.community,
            case_id: proof.case_id,
            message_id: self.object.message_id,
            object_revision: proof.revision,
            decision_id: proof.decision.id,
            subject: proof.subject,
            reviewer: proof.decision.reviewer,
            confirmed_at: proof.decision.at,
            policy_revision: proof.decision.policy_revision,
            kind,
        })
    }

    /// Only a current authorized reviewer may obtain the local confirmation.
    /// It is not a sanction, and must be fetched from the committed case.
    pub fn confirmation(
        &self,
        current: Current,
        request: AccessRequest,
        grant: Grant<'_>,
    ) -> Result<Confirmed, Problem> {
        self.authorize_review(current, request, grant)?;
        self.confirmed.ok_or(Problem::NotFound)
    }
}
