//! Anonymous native voting and quiz rounds (PROMO-BOOK-003/005).
//! All transitions are proposals; TOR must persist them with revision CAS
//! and enqueue each native operation once through Core.

use crate::{
    book_card::{units, valid_text},
    community::{ChatKind, Scope},
};
use std::collections::BTreeSet;

pub const MAX_OPTIONS: usize = 12;
pub const MAX_QUIZ_ROUNDS: u32 = 20;
const MAX_DURATION: u32 = 2_628_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundKey {
    pub scope: Scope,
    pub thread_id: Option<u64>,
    pub session_id: u64,
    pub ordinal: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    TranslationVote,
    Quiz {
        question_id: u64,
        question_revision: u64,
        correct_option: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionText {
    pub id: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub key: RoundKey,
    pub definition_revision: u64,
    pub kind: Kind,
    pub question: String,
    pub options: Vec<OptionText>,
    pub explanation: String,
    pub duration_seconds: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    WrongRound,
    StaleRevision,
    Unauthorized,
    StaleAuthority,
    Disabled,
    PreviewChanged,
    WrongPhase,
    InvalidReceipt,
    InvalidAggregate,
    OldAggregate,
    RevisionExhausted,
}

fn bounded_text(text: &str, max: usize, allow_empty: bool) -> bool {
    valid_text(text)
        && units(text) <= max
        && (allow_empty || !text.trim().is_empty())
        && !text.chars().any(|c| c.is_control() && c != '\n')
}

impl Draft {
    pub fn validate(&self) -> Result<(), Denial> {
        let scope = self.key.scope;
        if scope.environment == 0
            || scope.bot_id <= 0
            || scope.chat_id >= 0
            || self.key.thread_id == Some(0)
            || self.key.session_id == 0
            || self.key.ordinal == 0
            || self.definition_revision == 0
            || !(5..=MAX_DURATION).contains(&self.duration_seconds)
            || !(2..=MAX_OPTIONS).contains(&self.options.len())
            || !bounded_text(&self.question, 300, false)
            || !bounded_text(&self.explanation, 200, true)
        {
            return Err(Denial::Invalid);
        }
        let mut ids = BTreeSet::new();
        let mut texts = BTreeSet::new();
        for option in &self.options {
            if option.id == 0
                || !bounded_text(&option.text, 100, false)
                || !ids.insert(option.id)
                || !texts.insert(option.text.trim().to_lowercase())
            {
                return Err(Denial::Invalid);
            }
        }
        match self.kind {
            Kind::TranslationVote if !self.explanation.is_empty() => Err(Denial::Invalid),
            Kind::Quiz {
                question_id,
                question_revision,
                correct_option,
            } if question_id == 0 || question_revision == 0 || !ids.contains(&correct_option) => {
                Err(Denial::Invalid)
            }
            _ => Ok(()),
        }
    }

    /// The native adapter uses a single anonymous answer, immutable options,
    /// and never exposes the correct answer in callback data.
    pub fn correct_native_index(&self) -> Option<usize> {
        match self.kind {
            Kind::TranslationVote => None,
            Kind::Quiz { correct_option, .. } => self
                .options
                .iter()
                .position(|option| option.id == correct_option),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub scope: Scope,
    pub revision: u64,
    pub connected: bool,
    pub votes_enabled: bool,
    pub quizzes_enabled: bool,
}

/// Independently authenticated TOR/Telegram facts, not callback fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authority {
    pub key: RoundKey,
    pub round_revision: u64,
    pub policy_revision: u64,
    pub actor_id: i64,
    pub can_manage: bool,
    pub can_send_polls: bool,
    pub can_stop_own_poll: bool,
    pub confirmed: bool,
    pub content_permitted: bool,
    pub session_slot_available: bool,
    pub kind: ChatKind,
    pub observed_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Planned,
    Sending,
    Open,
    Closing,
    Closed,
    Cancelled,
    Unknown,
}

/// Receipt from Core for a message actually sent by this bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub poll_id: String,
    pub message_id: u64,
}

impl Receipt {
    fn valid(&self) -> bool {
        self.message_id > 0
            && !self.poll_id.is_empty()
            && self.poll_id.len() <= 256
            && !self.poll_id.chars().any(char::is_control)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    pub sequence: u64,
    pub voters: u64,
    pub options: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    draft: Draft,
    revision: u64,
    phase: Phase,
    receipt: Option<Receipt>,
    totals: Option<Totals>,
}

impl Round {
    pub fn new(draft: Draft) -> Result<Self, Denial> {
        draft.validate()?;
        Ok(Self {
            draft,
            revision: 1,
            phase: Phase::Planned,
            receipt: None,
            totals: None,
        })
    }

    pub(crate) fn definition(&self) -> &Draft {
        &self.draft
    }

    pub fn key(&self) -> RoundKey {
        self.draft.key
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn receipt(&self) -> Option<&Receipt> {
        self.receipt.as_ref()
    }

    pub fn totals(&self) -> Option<&Totals> {
        self.totals.as_ref()
    }

    fn next(&self, phase: Phase) -> Result<Self, Denial> {
        let mut next = self.clone();
        next.revision = self
            .revision
            .checked_add(1)
            .ok_or(Denial::RevisionExhausted)?;
        next.phase = phase;
        Ok(next)
    }

    fn check(&self, policy: Policy, auth: Authority, now: u64) -> Result<(), Denial> {
        if self.key() != auth.key || policy.scope != self.key().scope {
            return Err(Denial::WrongRound);
        }
        if auth.round_revision != self.revision || auth.policy_revision != policy.revision {
            return Err(Denial::StaleRevision);
        }
        if auth.observed_at > now || now >= auth.valid_until {
            return Err(Denial::StaleAuthority);
        }
        if auth.actor_id <= 0 || !auth.can_manage || !auth.confirmed || !policy.connected {
            return Err(Denial::Unauthorized);
        }
        if self.key().thread_id.is_some() && auth.kind != ChatKind::Supergroup {
            return Err(Denial::Invalid);
        }
        Ok(())
    }

    /// Transition and unique native launch intent must commit together.
    /// No strict current-membership eligibility is claimed for native polls.
    pub fn begin(
        &self,
        policy: Policy,
        approved: &Draft,
        auth: Authority,
        now: u64,
    ) -> Result<Self, Denial> {
        self.check(policy, auth, now)?;
        if self.phase != Phase::Planned {
            return Err(Denial::WrongPhase);
        }
        if approved != &self.draft {
            return Err(Denial::PreviewChanged);
        }
        let enabled = match self.draft.kind {
            Kind::TranslationVote => policy.votes_enabled,
            Kind::Quiz { .. } => policy.quizzes_enabled,
        };
        if !enabled {
            return Err(Denial::Disabled);
        }
        if !auth.can_send_polls || !auth.content_permitted || !auth.session_slot_available {
            return Err(Denial::Unauthorized);
        }
        self.next(Phase::Sending)
    }

    pub fn launch_result(
        &self,
        key: RoundKey,
        expected_revision: u64,
        result: LaunchResult<'_>,
    ) -> Result<Self, Denial> {
        self.check_result(key, expected_revision, Phase::Sending)?;
        match result {
            LaunchResult::Published(receipt) if receipt.valid() => {
                let mut next = self.next(Phase::Open)?;
                next.receipt = Some(receipt.clone());
                Ok(next)
            }
            LaunchResult::Published(_) => Err(Denial::InvalidReceipt),
            LaunchResult::Rejected => self.next(Phase::Cancelled),
            LaunchResult::Unknown => self.next(Phase::Unknown),
        }
    }

    fn check_result(&self, key: RoundKey, revision: u64, phase: Phase) -> Result<(), Denial> {
        if key != self.key() {
            return Err(Denial::WrongRound);
        }
        if revision != self.revision {
            return Err(Denial::StaleRevision);
        }
        if self.phase != phase {
            return Err(Denial::WrongPhase);
        }
        Ok(())
    }

    pub fn cancel_planned(
        &self,
        policy: Policy,
        auth: Authority,
        now: u64,
    ) -> Result<Self, Denial> {
        self.check(policy, auth, now)?;
        if self.phase != Phase::Planned {
            return Err(Denial::WrongPhase);
        }
        self.next(Phase::Cancelled)
    }

    /// Disabling new rounds does not itself close an existing native poll.
    /// Closing requires an explicit current grant and a confirmed own receipt.
    pub fn begin_close(&self, policy: Policy, auth: Authority, now: u64) -> Result<Self, Denial> {
        self.check(policy, auth, now)?;
        if self.phase != Phase::Open {
            return Err(Denial::WrongPhase);
        }
        if !auth.can_stop_own_poll || self.receipt.is_none() {
            return Err(Denial::Unauthorized);
        }
        self.next(Phase::Closing)
    }

    pub fn close_failure(
        &self,
        key: RoundKey,
        revision: u64,
        definitely_not_executed: bool,
    ) -> Result<Self, Denial> {
        self.check_result(key, revision, Phase::Closing)?;
        self.next(if definitely_not_executed {
            Phase::Open
        } else {
            Phase::Unknown
        })
    }

    /// Only authoritative native aggregate updates for this own receipt.
    /// sequence is a durable per-round order from the trusted inbox, not
    /// assumed global monotonicity of Telegram update IDs after inactivity.
    pub fn accept_aggregate(&self, update: Aggregate<'_>) -> Result<Self, Denial> {
        if update.key != self.key() || self.receipt.as_ref() != Some(update.receipt) {
            return Err(Denial::InvalidReceipt);
        }
        if !matches!(self.phase, Phase::Open | Phase::Closing | Phase::Unknown)
            || (self.phase == Phase::Unknown && !update.closed)
        {
            return Err(Denial::WrongPhase);
        }
        if update.sequence == 0
            || self
                .totals
                .as_ref()
                .is_some_and(|totals| update.sequence <= totals.sequence)
        {
            return Err(Denial::OldAggregate);
        }
        if update.options.len() != self.draft.options.len()
            || update
                .options
                .iter()
                .try_fold(0_u64, |sum, n| sum.checked_add(*n))
                != Some(update.voters)
        {
            return Err(Denial::InvalidAggregate);
        }
        let mut next = self.next(if update.closed {
            Phase::Closed
        } else {
            self.phase
        })?;
        next.totals = Some(Totals {
            sequence: update.sequence,
            voters: update.voters,
            options: update.options.to_vec(),
        });
        Ok(next)
    }

    /// Final aggregate only; a tie is retained, no automatic translation.
    pub fn winning_options(&self) -> Result<Vec<u64>, Denial> {
        if self.phase != Phase::Closed || self.draft.kind != Kind::TranslationVote {
            return Err(Denial::WrongPhase);
        }
        let totals = self.totals.as_ref().ok_or(Denial::InvalidAggregate)?;
        let max = totals.options.iter().copied().max().unwrap_or(0);
        if max == 0 {
            return Ok(Vec::new());
        }
        Ok(self
            .draft
            .options
            .iter()
            .zip(&totals.options)
            .filter_map(|(option, count)| (*count == max).then_some(option.id))
            .collect())
    }

    /// Anonymous quiz aggregate: no user IDs or individual scores.
    pub fn correct_total(&self) -> Result<u64, Denial> {
        if self.phase != Phase::Closed {
            return Err(Denial::WrongPhase);
        }
        let index = self.draft.correct_native_index().ok_or(Denial::Invalid)?;
        self.totals
            .as_ref()
            .and_then(|totals| totals.options.get(index))
            .copied()
            .ok_or(Denial::InvalidAggregate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchResult<'a> {
    Published(&'a Receipt),
    Rejected,
    Unknown,
}

pub struct Aggregate<'a> {
    pub key: RoundKey,
    pub receipt: &'a Receipt,
    pub sequence: u64,
    pub voters: u64,
    pub options: &'a [u64],
    pub closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuizSession {
    pub current: RoundKey,
    pub revision: u64,
    pub round_limit: u32,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Advance {
    pub expected_revision: u64,
    pub next_revision: u64,
    /// None means the last confirmed round has finished.
    pub next: Option<RoundKey>,
}

/// Persist this CAS and create at most one next planned round in TOR.
/// The next question still needs a separately validated draft and launch.
pub fn plan_advance(
    session: QuizSession,
    expected_revision: u64,
    round: &Round,
    policy: Policy,
    auth: Authority,
    now: u64,
) -> Result<Advance, Denial> {
    round.check(policy, auth, now)?;
    if session.current != round.key() {
        return Err(Denial::WrongRound);
    }
    if expected_revision != session.revision {
        return Err(Denial::StaleRevision);
    }
    if session.cancelled || !policy.quizzes_enabled {
        return Err(Denial::Disabled);
    }
    if !(1..=MAX_QUIZ_ROUNDS).contains(&session.round_limit)
        || session.current.ordinal > session.round_limit
        || !matches!(round.draft.kind, Kind::Quiz { .. })
    {
        return Err(Denial::Invalid);
    }
    if round.phase != Phase::Closed {
        return Err(Denial::WrongPhase);
    }
    let next = (session.current.ordinal < session.round_limit).then_some(RoundKey {
        ordinal: session.current.ordinal + 1,
        ..session.current
    });
    Ok(Advance {
        expected_revision,
        next_revision: expected_revision
            .checked_add(1)
            .ok_or(Denial::RevisionExhausted)?,
        next,
    })
}
