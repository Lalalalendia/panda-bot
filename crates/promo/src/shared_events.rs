//! PART-003: common event definition, independent participant consent.
//! Native rounds remain local to each Telegram chat and use BOOK-003/005.

use crate::{
    community::Scope,
    partnerships::{authorize_pair, Current, Manager, Offer, PairProof, Party, Purpose},
    polls::{self, Draft, Phase as RoundPhase, Round},
};
use std::collections::BTreeSet;

pub const MAX_COMMUNITIES: usize = 16;
const MAX_DURATION: u64 = 31 * 86400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Vote,
    Quiz,
    Contest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Definition {
    pub id: u64,
    pub revision: u64,
    pub organizer: Party,
    pub kind: Kind,
    /// Immutable approved rules/question bank reference in TOR.
    pub rules_revision: u64,
    pub starts_at: u64,
    pub ends_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Draft,
    Proposed,
    Approved,
    Scheduled,
    Running,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub definition: Definition,
    pub state_revision: u64,
    pub phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongScope,
    Unauthorized,
    Stale,
    WrongPhase,
    OutsideWindow,
    Insufficient,
    Duplicate,
    Incompatible,
    OverLimit,
    Poll(polls::Denial),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Participant {
    pub definition: Definition,
    pub party: Party,
    pub current: Current,
    pub approval: Manager,
    pub thread_id: Option<u64>,
    pub not_withdrawn: bool,
    /// Organizer's own participation does not require a self-offer.
    pub partnership: Option<(Offer, PairProof)>,
}

impl Definition {
    fn valid(self) -> bool {
        self.id > 0
            && self.revision > 0
            && self.rules_revision > 0
            && self.organizer.valid()
            && self.starts_at < self.ends_at
            && self.ends_at - self.starts_at <= MAX_DURATION
    }
}

fn permits(definition: Definition, participant: &Participant, now: u64) -> bool {
    if participant.definition != definition
        || participant.current.party != participant.party
        || !participant.current.valid(now)
        || !participant.approval.permits(participant.party, now)
        || !participant.not_withdrawn
        || participant.thread_id == Some(0)
    {
        return false;
    }
    if participant.party == definition.organizer {
        return participant.partnership.is_none();
    }
    participant.party.distinct(definition.organizer)
        && participant.partnership.is_some_and(|(offer, proof)| {
            offer.purpose == Purpose::Events
                && ((offer.from == definition.organizer && offer.to == participant.party)
                    || (offer.to == definition.organizer && offer.from == participant.party))
                && authorize_pair(offer, proof, now).is_ok()
        })
}

fn approved(
    definition: Definition,
    participants: &[Participant],
    now: u64,
) -> Result<usize, Denial> {
    if participants.len() > MAX_COMMUNITIES {
        return Err(Denial::OverLimit);
    }
    let mut ids = BTreeSet::new();
    let mut chats = BTreeSet::new();
    let mut count = 0;
    for participant in participants {
        if !ids.insert(participant.party.id) || !chats.insert(participant.party.scope.chat_id) {
            return Err(Denial::Duplicate);
        }
        count += usize::from(permits(definition, participant, now));
    }
    Ok(count)
}

/// Exact event CAS; approving/scheduling requires two current consenting
/// communities, but unapproved invitees are not silently approved.
/// After launch, cancellation stops only future proposals.
pub fn advance(
    event: Event,
    expected: Event,
    next: Phase,
    organizer: Manager,
    participants: &[Participant],
    now: u64,
) -> Result<Event, Denial> {
    if !event.definition.valid() || event.state_revision == 0 {
        return Err(Denial::Invalid);
    }
    if event != expected {
        return Err(Denial::Stale);
    }
    if !organizer.permits(event.definition.organizer, now) {
        return Err(Denial::Unauthorized);
    }
    let before_start = now < event.definition.starts_at;
    let running = !before_start && now < event.definition.ends_at;
    match (event.phase, next) {
        (Phase::Draft, Phase::Proposed) if before_start => {}
        (Phase::Proposed, Phase::Approved) | (Phase::Approved, Phase::Scheduled)
            if before_start =>
        {
            if approved(event.definition, participants, now)? < 2 {
                return Err(Denial::Insufficient);
            }
        }
        (Phase::Scheduled, Phase::Running) if running => {
            if approved(event.definition, participants, now)? < 2 {
                return Err(Denial::Insufficient);
            }
        }
        (Phase::Running, Phase::Completed) if now >= event.definition.ends_at => {}
        (old, Phase::Cancelled) if !matches!(old, Phase::Completed | Phase::Cancelled) => {}
        _ => return Err(Denial::WrongPhase),
    }
    Ok(Event {
        phase: next,
        state_revision: event.state_revision.checked_add(1).ok_or(Denial::Invalid)?,
        ..event
    })
}

/// Every local launch rechecks the participant's current exact approval.
/// No cross-chat atomicity and no launch after revocation or event expiry.
pub fn local_round(
    event: Event,
    participant: &Participant,
    draft: Draft,
    approved_draft: &Draft,
    now: u64,
) -> Result<Round, Denial> {
    let definition = event.definition;
    if !definition.valid() || event.state_revision == 0 {
        return Err(Denial::Invalid);
    }
    if event.phase != Phase::Running {
        return Err(Denial::WrongPhase);
    }
    if now < definition.starts_at
        || now >= definition.ends_at
        || now
            .checked_add(u64::from(draft.duration_seconds))
            .is_none_or(|end| end > definition.ends_at)
    {
        return Err(Denial::OutsideWindow);
    }
    if !permits(definition, participant, now) {
        return Err(Denial::Unauthorized);
    }
    if &draft != approved_draft {
        return Err(Denial::Stale);
    }
    if draft.key.scope != participant.party.scope
        || draft.key.thread_id != participant.thread_id
        || draft.key.session_id != definition.id
        || draft.definition_revision != definition.rules_revision
    {
        return Err(Denial::WrongScope);
    }
    match (definition.kind, draft.kind) {
        (Kind::Vote, polls::Kind::TranslationVote) | (Kind::Quiz, polls::Kind::Quiz { .. }) => {}
        _ => return Err(Denial::Invalid),
    }
    Round::new(draft).map_err(Denial::Poll)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundPlacement {
    pub scope: Scope,
    pub thread_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    pub completed_placements: usize,
    pub unavailable_placements: usize,
    pub votes: Option<u64>,
    pub options: Option<Vec<u64>>,
}

/// Only closed, canonical local rounds of the exact approved definition.
/// Counts are votes, not unique cross-community persons. Missing or
/// unfinished local rounds remain unavailable. Result release requires the
/// organizer's approved aggregate ACL from TOR; no participant identities.
pub fn aggregate(
    event: Event,
    approved_draft: &Draft,
    expected: &[RoundPlacement],
    rounds: &[&Round],
    release_approved: bool,
) -> Result<Totals, Denial> {
    if !release_approved {
        return Err(Denial::Unauthorized);
    }
    let definition = event.definition;
    if !matches!(
        event.phase,
        Phase::Running | Phase::Completed | Phase::Cancelled
    ) {
        return Err(Denial::WrongPhase);
    }
    if !definition.valid()
        || event.state_revision == 0
        || approved_draft.validate().is_err()
        || approved_draft.key.session_id != definition.id
        || approved_draft.definition_revision != definition.rules_revision
        || expected.len() < 2
        || expected.len() > MAX_COMMUNITIES
        || rounds.len() > expected.len()
    {
        return Err(Denial::Invalid);
    }
    match (definition.kind, approved_draft.kind) {
        (Kind::Vote, polls::Kind::TranslationVote) | (Kind::Quiz, polls::Kind::Quiz { .. }) => {}
        _ => return Err(Denial::Invalid),
    }
    let mut chats = BTreeSet::new();
    for placement in expected {
        if !crate::audience::valid_scope(placement.scope)
            || placement.scope.environment != definition.organizer.scope.environment
            || !chats.insert(placement.scope.chat_id)
        {
            return Err(Denial::Invalid);
        }
    }
    let mut seen = BTreeSet::new();
    let mut receipts = BTreeSet::new();
    let mut result = Totals {
        completed_placements: 0,
        unavailable_placements: expected.len(),
        votes: None,
        options: None,
    };
    let mut votes = 0_u64;
    let mut options = vec![0_u64; approved_draft.options.len()];
    for &round in rounds {
        let key = round.key();
        let draft = round.definition();
        if !expected.contains(&RoundPlacement {
            scope: key.scope,
            thread_id: key.thread_id,
        }) || key.session_id != definition.id
            || key.ordinal != approved_draft.key.ordinal
        {
            return Err(Denial::WrongScope);
        }
        if !seen.insert(key.scope.chat_id) {
            return Err(Denial::Duplicate);
        }
        if draft.definition_revision != approved_draft.definition_revision
            || draft.kind != approved_draft.kind
            || draft.question != approved_draft.question
            || draft.options != approved_draft.options
            || draft.explanation != approved_draft.explanation
            || draft.duration_seconds != approved_draft.duration_seconds
        {
            return Err(Denial::Incompatible);
        }
        if round.phase() != RoundPhase::Closed {
            continue;
        }
        let receipt = round.receipt().ok_or(Denial::Incompatible)?;
        if !receipts.insert(receipt.poll_id.as_str()) {
            return Err(Denial::Duplicate);
        }
        let totals = round.totals().ok_or(Denial::Incompatible)?;
        votes = votes.checked_add(totals.voters).ok_or(Denial::OverLimit)?;
        for (sum, count) in options.iter_mut().zip(&totals.options) {
            *sum = sum.checked_add(*count).ok_or(Denial::OverLimit)?;
        }
        result.completed_placements += 1;
        result.unavailable_placements -= 1;
    }
    if result.completed_placements > 0 {
        result.votes = Some(votes);
        result.options = Some(options);
    }
    Ok(result)
}

/// Manual contest result reference, no payment or automatic prize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContestResult {
    pub definition: Definition,
    pub result_revision: u64,
    pub public_result_id: u64,
}

pub fn contest_result(
    event: Event,
    organizer: Manager,
    result: ContestResult,
    now: u64,
) -> Result<ContestResult, Denial> {
    if !event.definition.valid() || event.state_revision == 0 {
        return Err(Denial::Invalid);
    }
    if event.definition.kind != Kind::Contest
        || event.phase != Phase::Completed
        || now < event.definition.ends_at
    {
        return Err(Denial::WrongPhase);
    }
    if !organizer.permits(event.definition.organizer, now) {
        return Err(Denial::Unauthorized);
    }
    if result.definition != event.definition
        || result.result_revision == 0
        || result.public_result_id == 0
    {
        return Err(Denial::WrongScope);
    }
    Ok(result)
}
