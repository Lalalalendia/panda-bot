//! Bounded local flood detection. No network, persistence or sanction execution.
mod state;
mod types;

pub use types::*;

use std::collections::BTreeMap;

use crate::guard::policy::{Community, ListResult};
use crate::guard::{Mode, Sender};
use panda_core::Environment;
use state::{Actor, ChatState};

type ChatKey = (bool, i64);

fn key(community: Community) -> ChatKey {
    (
        community.scope.environment == Environment::Production,
        community.chat_id,
    )
}

pub struct FloodTracker {
    limits: Limits,
    chats: BTreeMap<ChatKey, ChatState>,
    last_now: Option<u64>,
}

impl FloodTracker {
    pub fn new(limits: Limits) -> Result<Self, Problem> {
        if !limits.valid() {
            return Err(Problem::InvalidConfig);
        }
        Ok(Self {
            limits,
            chats: BTreeMap::new(),
            last_now: None,
        })
    }

    pub fn community_count(&self) -> usize {
        self.chats.len()
    }

    pub fn event_count(&self) -> usize {
        self.chats.values().map(ChatState::len).sum()
    }

    /// Drop state after disconnect, binding/coverage change or uncertain
    /// authoritative commit. No stale history may survive a lost fence.
    pub fn invalidate(&mut self, community: Community) {
        if community.valid() {
            self.chats.remove(&key(community));
        }
    }

    fn advance(&mut self, now: u64) -> bool {
        if self.last_now.is_some_and(|last| now < last) {
            return false;
        }
        self.last_now = Some(now);
        true
    }

    fn cleanup(&mut self, now: u64) {
        self.chats.retain(|_, state| {
            state.prune(now);
            !state.idle(now)
        });
    }

    /// The caller should run this periodically even if no messages arrive.
    pub fn maintain(&mut self, now: u64) -> Result<(), Problem> {
        if !self.advance(now) {
            return Err(Problem::Clock);
        }
        self.cleanup(now);
        Ok(())
    }

    pub fn observe(&mut self, config: Config, event: Event, context: Context) -> Outcome {
        let current = context.current;
        let now = current.now;
        if !config.community.valid()
            || current.community != config.community
            || event.community != config.community
            || config.policy_revision == 0
            || config.policy_revision != current.policy_revision
            || config.policy_revision != event.policy_revision
        {
            return Outcome::Unavailable(Problem::Scope);
        }
        if !self.advance(now) {
            return Outcome::Unavailable(Problem::Clock);
        }
        let chat = key(config.community);
        if self
            .chats
            .get(&chat)
            .is_some_and(|s| s.config.policy_revision > config.policy_revision)
        {
            return Outcome::Unavailable(Problem::PolicyConflict);
        }
        if !current.connected {
            self.chats.remove(&chat);
            return Outcome::Unavailable(Problem::Scope);
        }
        if !current.enabled || config.mode == Mode::Off {
            self.chats.remove(&chat);
            return Outcome::Ignored;
        }
        if !config.valid(self.limits) {
            self.chats.remove(&chat);
            return Outcome::Unavailable(Problem::InvalidConfig);
        }
        if !context.continuous {
            self.chats.remove(&chat);
            return Outcome::Unavailable(Problem::CoverageGap);
        }
        if context.eligibility == Eligibility::Exempt
            || context.list == ListResult::Exempt
            || event.activity == Activity::Service
            || matches!(event.sender, Sender::Bot(_))
        {
            return Outcome::Ignored;
        }
        if context.eligibility != Eligibility::Eligible
            || matches!(context.list, ListResult::Conflict | ListResult::Unavailable)
        {
            self.chats.remove(&chat);
            return Outcome::Unavailable(Problem::Uncertain);
        }
        let Some(actor) = Actor::from_sender(event.sender) else {
            return Outcome::Unavailable(Problem::Uncertain);
        };
        let Some((id, category)) = event.activity.identity() else {
            return Outcome::Unavailable(Problem::Uncertain);
        };
        if config.categories.windows(category).is_none() {
            return Outcome::Ignored;
        }
        if event.at > now {
            return Outcome::Unavailable(Problem::Clock);
        }
        if !self.chats.contains_key(&chat) && self.chats.len() >= self.limits.communities {
            self.cleanup(now);
            if self.chats.len() >= self.limits.communities {
                return Outcome::Unavailable(Problem::Capacity);
            }
        }
        let state = self
            .chats
            .entry(chat)
            .or_insert_with(|| ChatState::new(config, now));
        if state.config != config {
            if state.config.policy_revision == config.policy_revision {
                state.reset(now);
                return Outcome::Unavailable(Problem::PolicyConflict);
            }
            *state = ChatState::new(config, now);
        }
        state.prune(now);
        if let Some(replay) = state.replay(id, actor, event) {
            if matches!(replay, Outcome::Unavailable(_)) {
                state.reset(now);
            }
            return replay;
        }
        if now - event.at > config.max_lateness || event.at < state.started {
            if now - event.at > config.max_lateness && now - event.at < config.retention() {
                state.reset(now);
            }
            return Outcome::Late;
        }
        state.touched = now;
        if state.len() >= self.limits.events_per_community {
            state.reset(now);
            return Outcome::Unavailable(Problem::Capacity);
        }
        let outcome = state.insert(actor, event, id, category, self.limits.album_members);
        if matches!(outcome, Outcome::Unavailable(_)) {
            state.reset(now);
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
