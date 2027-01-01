use super::{Flow, Live, Membership};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Admission {
    Challenge,
    RestrictFirst,
    ExternalApproval,
    Exempt,
    Manual,
    Disabled,
}

/// Eligibility proposal only. The caller must durably record any restriction,
/// including its prior permissions, and verify its receipt before challenge.
pub fn plan(live: Live) -> Admission {
    if !live.fresh() || !live.continuous || live.uncertain_lists() {
        return Admission::Manual;
    }
    if !live.enabled {
        return Admission::Disabled;
    }
    if live.membership == Membership::Administrator || live.exempt() {
        return Admission::Exempt;
    }
    match (live.key.flow, live.membership) {
        (Flow::Request, Membership::ExternalApproval) => Admission::ExternalApproval,
        (Flow::Request, Membership::Pending)
            if live.can_invite && live.contact_valid() =>
        {
            Admission::Challenge
        }
        (Flow::Member, Membership::Regular)
            if live.supergroup && live.can_restrict && live.contact_valid() =>
        {
            Admission::RestrictFirst
        }
        (Flow::Member, Membership::RestrictedOwned(id))
            if id > 0 && live.supergroup && live.can_restrict
                && live.contact_valid() =>
        {
            Admission::Challenge
        }
        _ => Admission::Manual,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Native {
    QueueBefore(u64),
    Manual,
}

/// Only propose the native queue fallback for an authenticated current query
/// owned by this bot. No automatic approve/decline, assignment or network call.
pub fn native_queue(live: Live, query: u64, received_at: u64) -> Native {
    let Some(deadline) = received_at.checked_add(10) else {
        return Native::Manual;
    };
    if live.fresh()
        && live.key.flow == Flow::Request
        && live.membership == Membership::Pending
        && live.can_invite
        && query > 0
        && received_at <= live.now
        && live.now < deadline
    {
        Native::QueueBefore(deadline)
    } else {
        Native::Manual
    }
}
