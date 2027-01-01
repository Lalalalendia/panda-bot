use super::{Community, Current, Subject};

pub const MAX_LIST_ENTRIES: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    Captcha,
    Admission,
    Newcomer,
    Spam,
    Flood,
    Scam,
    Repetition,
    LinksAndWords,
    Raid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListEffect {
    Allow,
    Deny,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListEntry {
    pub community: Community,
    pub subject: Subject,
    pub check: Check,
    pub effect: ListEffect,
    pub entry_id: u64,
    pub revision: u64,
    pub reason_id: u64,
    pub active_from: u64,
    pub expires_at: Option<u64>,
    pub revoked: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ListSnapshot<'a> {
    pub community: Community,
    pub policy_revision: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub complete: bool,
    pub entries: &'a [ListEntry],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListResult {
    NoMatch,
    Exempt,
    DenyRule,
    Conflict,
    Unavailable,
}

/// A local list result affects only the requested check. It grants no operator
/// privileges and cannot create or remove a sanction.
pub fn evaluate_list(
    subject: Subject,
    check: Check,
    snapshot: ListSnapshot<'_>,
    current: Current,
) -> ListResult {
    if !current.community.valid()
        || !current.connected
        || !current.enabled
        || !subject.valid()
        || current.policy_revision == 0
        || snapshot.community != current.community
        || snapshot.policy_revision != current.policy_revision
        || !snapshot.complete
        || snapshot.observed_at > current.now
        || current.now >= snapshot.valid_until
        || snapshot.entries.len() > MAX_LIST_ENTRIES
    {
        return ListResult::Unavailable;
    }
    let mut allow = false;
    let mut deny = false;
    for entry in snapshot.entries {
        if entry.community != current.community
            || !entry.subject.valid()
            || entry.entry_id == 0
            || entry.revision == 0
            || entry.reason_id == 0
            || entry
                .expires_at
                .is_some_and(|end| end <= entry.active_from)
        {
            return ListResult::Unavailable;
        }
        if entry.revoked
            || entry.active_from > current.now
            || entry.expires_at.is_some_and(|end| end <= current.now)
            || entry.subject != subject
            || entry.check != check
        {
            continue;
        }
        match entry.effect {
            ListEffect::Allow => allow = true,
            ListEffect::Deny => deny = true,
        }
    }
    match (allow, deny) {
        (true, true) => ListResult::Conflict,
        (true, false) => ListResult::Exempt,
        (false, true) => ListResult::DenyRule,
        (false, false) => ListResult::NoMatch,
    }
}
