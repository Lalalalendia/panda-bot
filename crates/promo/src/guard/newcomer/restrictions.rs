use std::collections::BTreeSet;

use crate::guard::captcha;
use crate::guard::policy::MemberState;

use super::{
    Expiry, Individual, Key, Live, Permissions, Problem, Snapshot, MAX_LEASES, MAX_WINDOW,
};

const MIN_REMAINING: u64 = 30;
const MAX_REMAINING: u64 = 366 * 86400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    Captcha,
    NewcomerMedia,
    Moderation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lease {
    pub id: u64,
    pub purpose: Purpose,
    /// Restrict by intersection only; never grant a permission.
    pub allowed: Permissions,
    pub expiry: Expiry,
}

#[derive(Clone, Copy)]
pub struct Ledger<'a> {
    pub key: Key,
    /// Current authoritative policy revision; original grants are audited separately.
    pub policy_revision: u64,
    pub version: u64,
    pub baseline: Snapshot,
    pub applied: Snapshot,
    pub leases: &'a [Lease],
}

#[derive(Clone, Copy)]
pub enum Release<'a> {
    Expired,
    PassedCaptcha(&'a captcha::Session),
    Disabled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mutation {
    None,
    Apply(Individual),
    /// Restore the verified regular baseline; no all-true wire payload here.
    ReleaseToBaseline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Plan {
    pub key: Key,
    pub policy_revision: u64,
    pub expected_version: Option<u64>,
    pub lease_id: u64,
    pub desired: Snapshot,
    pub mutation: Mutation,
    /// Recompute before this deadline, never blindly release all permissions.
    pub next_reconcile: Option<u64>,
}

fn finite(until: u64, now: u64) -> bool {
    let remaining = until.saturating_sub(now);
    remaining > MIN_REMAINING && remaining <= MAX_REMAINING
}

fn valid_lease(lease: Lease) -> bool {
    lease.id > 0
        && lease.allowed != Permissions::ALL
        && !matches!(lease.expiry, Expiry::Until(0))
        && match lease.purpose {
            Purpose::Captcha => {
                matches!(lease.expiry, Expiry::Until(_))
                    && lease.allowed == Permissions::ALL.without(Permissions::CONTENT)
            }
            Purpose::NewcomerMedia => {
                matches!(lease.expiry, Expiry::Until(_))
                    && lease.allowed == Permissions::ALL.without(Permissions::MEDIA)
            }
            Purpose::Moderation => true,
        }
}

/// The native restriction has one expiry only. Use the latest finite deadline
/// to avoid dropping a longer active sanction, and reconcile at the earliest.
/// If the deadlines differ, production needs a durable scheduler.
fn compose(baseline: Snapshot, leases: impl Iterator<Item = Lease>) -> (Snapshot, Option<u64>) {
    let mut allowed = Permissions::ALL;
    let mut earliest: Option<u64> = None;
    let mut latest = 0;
    let mut indefinite = false;
    let mut any = false;
    for lease in leases {
        any = true;
        allowed = allowed.intersect(lease.allowed);
        match lease.expiry {
            Expiry::Until(until) => {
                earliest = Some(earliest.map_or(until, |previous| previous.min(until)));
                latest = latest.max(until);
            }
            Expiry::Indefinite => indefinite = true,
        }
    }
    let individual = any.then_some(Individual {
        allowed: baseline.effective.intersect(allowed),
        expiry: if indefinite {
            Expiry::Indefinite
        } else {
            Expiry::Until(latest)
        },
    });
    let desired = Snapshot {
        defaults: baseline.defaults,
        individual,
        effective: baseline.effective.intersect(allowed),
    };
    (desired, earliest)
}

/// Only a candidate for a first owned restriction. Capture the complete
/// baseline before handoff; do not mutate an already restricted member.
pub fn initial(live: Live, lease: Lease) -> Result<Plan, Problem> {
    if !live.current()
        || !live.enabled
        || !live.supergroup
        || !live.can_restrict
        || live.membership != MemberState::Regular
    {
        return Err(Problem::Authority);
    }
    if !valid_lease(lease) || lease.purpose == Purpose::Moderation {
        return Err(Problem::Config);
    }
    let Expiry::Until(until) = lease.expiry else {
        return Err(Problem::UnsafeDuration);
    };
    if !finite(until, live.now) || until - live.now > MAX_WINDOW {
        return Err(Problem::UnsafeDuration);
    }
    let (desired, next_reconcile) = compose(live.permissions, std::iter::once(lease));
    if desired.effective == live.permissions.effective {
        return Err(Problem::Manual);
    }
    let individual = desired.individual.ok_or(Problem::Conflict)?;
    Ok(Plan {
        key: live.key,
        policy_revision: live.policy_revision,
        expected_version: None,
        lease_id: lease.id,
        desired,
        mutation: Mutation::Apply(individual),
        next_reconcile,
    })
}

fn validate_ledger(live: Live, ledger: Ledger<'_>) -> Result<(), Problem> {
    if ledger.key != live.key || ledger.policy_revision != live.policy_revision {
        return Err(Problem::Scope);
    }
    if !live.current() || !live.supergroup || !live.can_restrict {
        return Err(Problem::Authority);
    }
    if ledger.version == 0
        || ledger.version == u64::MAX
        || ledger.leases.is_empty()
        || !ledger.baseline.valid()
        || ledger.baseline.individual.is_some()
        || !ledger.applied.valid()
        || live.permissions.defaults != ledger.baseline.defaults
    {
        return Err(Problem::Conflict);
    }
    if ledger.leases.len() > MAX_LEASES {
        return Err(Problem::Capacity);
    }
    let mut ids = BTreeSet::new();
    if ledger
        .leases
        .iter()
        .any(|lease| !valid_lease(*lease) || !ids.insert(lease.id))
    {
        return Err(Problem::Conflict);
    }
    if compose(ledger.baseline, ledger.leases.iter().copied()).0 != ledger.applied {
        return Err(Problem::Conflict);
    }
    Ok(())
}

fn eligible(live: Live, lease: Lease, cause: Release<'_>) -> bool {
    if lease.purpose == Purpose::Moderation {
        return false;
    }
    match cause {
        Release::Expired => matches!(lease.expiry, Expiry::Until(until) if until <= live.now),
        Release::Disabled => !live.enabled,
        Release::PassedCaptcha(session) => {
            let key = session.key();
            live.enabled
                && lease.purpose == Purpose::Captcha
                && session.restriction_id() == Some(lease.id)
                && key.flow == captcha::Flow::Member
                && key.community == live.key.community
                && key.user == live.key.user
                && key.episode == live.key.episode
                && session.policy_revision() == live.policy_revision
                && session.status() == captcha::Status::Decided(captcha::Decision::ReviewRestore)
                && live.now >= session.updated_at()
                && live.now - session.updated_at() <= 30
                && live.now < session.deadline()
        }
    }
}

/// Compute a release proposal for one owned CAPTCHA/newcomer lease only.
/// No direct Telegram call, no automatic release of a moderation sanction.
pub fn release(
    live: Live,
    ledger: Ledger<'_>,
    id: u64,
    cause: Release<'_>,
) -> Result<Plan, Problem> {
    validate_ledger(live, ledger)?;
    let lease = ledger
        .leases
        .iter()
        .find(|lease| lease.id == id)
        .ok_or(Problem::Conflict)?;
    if !eligible(live, *lease, cause) {
        return Err(Problem::Authority);
    }
    let remaining = ledger.leases.iter().copied().filter(|lease| lease.id != id);
    // Other expired rows need an independent authoritative reconciliation.
    if remaining
        .clone()
        .any(|lease| matches!(lease.expiry, Expiry::Until(until) if until <= live.now))
    {
        return Err(Problem::Manual);
    }
    let (desired, next_reconcile) = compose(ledger.baseline, remaining);
    let currently_owned = live.membership == MemberState::Restricted
        && live.owned_version == Some(ledger.version)
        && live.permissions == ledger.applied;
    // The native restriction may already have expired: no mutation if exact
    // regular baseline is observed and no remaining sanction exists.
    let already_regular = live.membership == MemberState::Regular
        && live.permissions == desired
        && desired.individual.is_none();
    if !currently_owned && !already_regular {
        return Err(Problem::Conflict);
    }
    let mutation = if live.permissions == desired {
        Mutation::None
    } else {
        match desired.individual {
            None => Mutation::ReleaseToBaseline,
            Some(i) => {
                if !matches!(i.expiry, Expiry::Until(until) if finite(until, live.now)) {
                    return Err(Problem::UnsafeDuration);
                }
                Mutation::Apply(i)
            }
        }
    };
    Ok(Plan {
        key: live.key,
        policy_revision: live.policy_revision,
        expected_version: Some(ledger.version),
        lease_id: id,
        desired,
        mutation,
        next_reconcile,
    })
}
