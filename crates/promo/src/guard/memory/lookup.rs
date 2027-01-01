use std::collections::BTreeMap;

use super::{fresh, Consent, Governance, Kind, Mode, Origin, Problem, Record, Status, MAX_RECORDS};
use crate::guard::policy::{
    authorize, AccessRequest, Capability, Community, Current, Grant, ListResult, Subject,
};

/// Exact event-bound query key, not a free-form Telegram user lookup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VisitKey {
    pub community: Community,
    pub subject: Subject,
    pub episode: u64,
    pub event: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisitKind {
    CurrentMember,
    PendingRequest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Visit {
    pub key: VisitKey,
    pub kind: VisitKind,
    pub policy_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub verified_current: bool,
    pub complete: bool,
    pub local_exemption: ListResult,
    pub can_invite: bool,
    /// The participant can receive a meaningful reason and challenge it.
    pub private_appeal_available: bool,
}

/// The trusted narrow TOR service grant is bound to this exact verified
/// event, recipient policy and global revision. Not a moderator search grant.
#[derive(Clone, Copy)]
pub struct QueryGrant {
    pub key: VisitKey,
    pub policy_revision: u64,
    pub governance_revision: u64,
    pub grant_revision: u64,
    pub epoch: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub verified: bool,
}

/// Authoritative counts of reserved distinct query events. Actual reservation
/// and replay uniqueness are durable adapter responsibilities.
#[derive(Clone, Copy)]
pub struct Rate {
    pub key: VisitKey,
    pub policy_revision: u64,
    pub epoch: u64,
    pub at: u64,
    pub window: u64,
    pub community_count: usize,
    pub community_limit: usize,
    pub subject_count: usize,
    pub subject_limit: usize,
    pub complete: bool,
}

#[derive(Clone, Copy)]
pub struct Permit {
    governance: Governance,
    consent: Consent,
    visit: Visit,
}

/// Call before fetching any subject-specific records. There is deliberately
/// no API taking an arbitrary ID and returning a subject's stored history.
pub fn authorize_lookup(
    governance: Governance,
    consent: Consent,
    visit: Visit,
    grant: QueryGrant,
    rate: Rate,
) -> Result<Permit, Problem> {
    if !governance.active()
        || !consent.valid(governance)
        || consent.mode == Mode::Off
        || (consent.mode == Mode::Strict && !governance.strict_approved)
    {
        return Err(Problem::Disabled);
    }
    let key = visit.key;
    if key.community != consent.current.community
        || key.community.scope != governance.scope
        || !matches!(key.subject, Subject::User(id) if id > 0)
        || key.episode == 0
        || key.event == 0
        || grant.key != key
        || rate.key != key
    {
        return Err(Problem::Scope);
    }
    if visit.policy_revision != consent.current.policy_revision
        || grant.policy_revision != visit.policy_revision
        || rate.policy_revision != visit.policy_revision
        || grant.governance_revision != governance.revision
        || grant.grant_revision != governance.grant_revision
        || grant.epoch != governance.epoch
        || rate.epoch != governance.epoch
    {
        return Err(Problem::Stale);
    }
    if !visit.verified_current
        || !grant.verified
        || !visit.complete
        || !fresh(governance.now, visit.observed_at, visit.valid_until)
        || !fresh(governance.now, grant.observed_at, grant.valid_until)
    {
        return Err(Problem::Authority);
    }
    match visit.local_exemption {
        ListResult::Exempt => return Err(Problem::Disabled),
        ListResult::Conflict | ListResult::Unavailable => return Err(Problem::Coverage),
        ListResult::NoMatch | ListResult::DenyRule => {}
    }
    if !rate.complete
        || rate.at != governance.now
        || !(1..=86400).contains(&rate.window)
        || !(1..=1024).contains(&rate.community_limit)
        || !(1..=16).contains(&rate.subject_limit)
    {
        return Err(Problem::Coverage);
    }
    if rate.community_count >= rate.community_limit || rate.subject_count >= rate.subject_limit {
        return Err(Problem::RateLimit);
    }
    Ok(Permit {
        governance,
        consent,
        visit,
    })
}

/// Central-internal bounded, complete read for one authorized visit.
/// The version and epoch are current database watermarks, not cache age.
#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    pub key: VisitKey,
    pub policy_revision: u64,
    pub governance_revision: u64,
    pub epoch: u64,
    pub version: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
    pub origins: &'a [Origin<'a>],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    NoSignal,
    Inform(Kind),
    AdditionalCheck(Kind),
    Review(Kind),
    /// A proposal for this one pending admission; never a ban or command.
    DeclineCandidate(Kind),
}

/// Internal queue fence. No record ID, source community, reporter, evidence
/// reference, cross-chat count or history appears in the outcome projection.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Decision {
    key: VisitKey,
    kind: VisitKind,
    policy_revision: u64,
    governance_revision: u64,
    grant_revision: u64,
    epoch: u64,
    snapshot_version: u64,
    outcome: Outcome,
}

impl Decision {
    pub fn outcome(self) -> Outcome {
        self.outcome
    }
}

/// Deduplicate sources without constructing a reputation score. Any
/// conflicting duplicate or unresolved origin prevents a strict decision.
pub fn evaluate(permit: Permit, snapshot: Snapshot<'_>) -> Result<Decision, Problem> {
    let g = permit.governance;
    let v = permit.visit;
    if snapshot.key != v.key
        || snapshot.policy_revision != v.policy_revision
        || snapshot.governance_revision != g.revision
        || snapshot.epoch != g.epoch
        || snapshot.version == 0
    {
        return Err(Problem::Stale);
    }
    if !snapshot.complete || !fresh(g.now, snapshot.observed_at, snapshot.valid_until) {
        return Err(Problem::Coverage);
    }
    if snapshot.origins.len() > MAX_RECORDS {
        return Err(Problem::Capacity);
    }
    let mut records: BTreeMap<u64, &Record> = BTreeMap::new();
    let mut incidents = BTreeMap::new();
    let mut selected = None;
    for origin in snapshot.origins {
        if !origin.matches(g, v.key.community, v.key.subject) {
            return Err(Problem::Scope);
        }
        let record = origin.record;
        if let Some(previous) = records.insert(record.id, record) {
            if previous != record {
                return Err(Problem::Conflict);
            }
        }
        // Check every origin, including repeated rows: a current dispute
        // or source opt-out must not be hidden by a preceding usable row.
        if record.status == Status::Revoked || g.now >= record.expires_at {
            continue;
        }
        if !origin.usable(g) {
            return Err(Problem::Coverage);
        }
        let kind = origin.kind();
        if let Some(previous) = incidents.insert(record.incident, kind) {
            if previous != kind {
                return Err(Problem::Conflict);
            }
        }
        // Mixed categories require review rather than silently choosing a
        // more severe category. The projection still contains no counts.
        if selected.is_some_and(|previous| previous != kind) {
            return Err(Problem::Conflict);
        }
        selected = Some(kind);
    }
    let outcome = match (permit.consent.mode, selected) {
        (_, None) => Outcome::NoSignal,
        (Mode::Off, Some(_)) => return Err(Problem::Disabled),
        (Mode::Inform, Some(kind)) => Outcome::Inform(kind),
        (Mode::Enhanced, Some(kind)) => Outcome::AdditionalCheck(kind),
        (Mode::Strict, Some(kind))
            if v.kind == VisitKind::PendingRequest
                && v.can_invite
                && v.private_appeal_available =>
        {
            Outcome::DeclineCandidate(kind)
        }
        (Mode::Strict, Some(kind)) => Outcome::Review(kind),
    };
    Ok(Decision {
        key: v.key,
        kind: v.kind,
        policy_revision: v.policy_revision,
        governance_revision: g.revision,
        grant_revision: g.grant_revision,
        epoch: g.epoch,
        snapshot_version: snapshot.version,
        outcome,
    })
}

/// Re-evaluate the exact visit with a freshly authorized permit and current
/// complete snapshot before a queued proposal is considered. Any revision,
/// epoch, snapshot or result change invalidates the old proposal.
/// This is still NOT execution authority; TOR fences the durable action.
pub fn recheck_decline(
    queued: Decision,
    permit: Permit,
    snapshot: Snapshot<'_>,
) -> Result<(), Problem> {
    if !matches!(queued.outcome, Outcome::DeclineCandidate(_)) {
        return Err(Problem::Authority);
    }
    let current = evaluate(permit, snapshot)?;
    if current != queued {
        return Err(Problem::Stale);
    }
    Ok(())
}

/// Current authorized moderator receives only a minimal scoped outcome.
pub fn moderator_notice(
    permit: Permit,
    snapshot: Snapshot<'_>,
    request: AccessRequest,
    grant: Grant<'_>,
    current: Current,
) -> Result<Outcome, Problem> {
    if current != permit.consent.current
        || request.capability != Capability::ReviewShared
        || request.actor == permit.visit.key.subject
    {
        return Err(Problem::Authority);
    }
    authorize(request, grant, current).map_err(|_| Problem::Authority)?;
    Ok(evaluate(permit, snapshot)?.outcome())
}
