//! Bounded local exact-repeat detection, no text history or sanctions.
mod fingerprint;
mod state;
mod types;

pub use types::*;

use std::collections::BTreeMap;

use super::policy::{Community, ListResult};
use super::{
    ActorStatus, AuthoritySnapshot, Coverage, MessageKind, Mode, Observation, Policy, Sender,
};
use panda_core::Environment;
use state::{Actor, ChatState};

type ChatKey = (bool, i64);

fn key(community: Community) -> ChatKey {
    (
        community.scope.environment == Environment::Production,
        community.chat_id,
    )
}

pub struct RepeatTracker {
    limits: Limits,
    chats: BTreeMap<ChatKey, ChatState>,
    last_now: Option<u64>,
}

impl RepeatTracker {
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

    pub fn record_count(&self) -> usize {
        self.chats.values().map(ChatState::len).sum()
    }

    /// Trusted adapter calls this for disconnect, disable or coverage loss
    /// even if no message arrives. Keys and all local history are dropped.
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

    pub fn maintain(&mut self, now: u64) -> Result<(), Problem> {
        if !self.advance(now) {
            return Err(Problem::Clock);
        }
        self.cleanup(now);
        Ok(())
    }

    pub fn observe(
        &mut self,
        config: Config,
        observation: Observation,
        policy: Policy,
        authority: AuthoritySnapshot,
        facts: Facts<'_>,
    ) -> Outcome {
        let message = observation.key.message;
        let community = Community {
            scope: message.scope,
            chat_id: message.chat_id,
        };
        if !community.valid()
            || community != config.community
            || policy.scope != message.scope
            || policy.chat_id != message.chat_id
            || message.message_id <= 0
            || observation.key.revision == 0
            || policy.revision == 0
            || config.policy_revision != policy.revision
            || authority.policy_revision != policy.revision
            || facts.policy_revision != policy.revision
            || authority.observation != observation.key
            || facts.observation != observation.key
            || !authority.community_verified
        {
            return Outcome::Unavailable(Problem::Scope);
        }
        let now = facts.now;
        if !self.advance(now) {
            return Outcome::Unavailable(Problem::Clock);
        }
        let chat = key(community);
        let mode = policy.modes.repetition;
        if self
            .chats
            .get(&chat)
            .is_some_and(|s| s.config.policy_revision > config.policy_revision)
        {
            return Outcome::Unavailable(Problem::PolicyConflict);
        }
        if !policy.enabled || mode == Mode::Off {
            self.invalidate(community);
            return Outcome::Ignored;
        }
        if !config.valid(self.limits) {
            self.invalidate(community);
            return Outcome::Unavailable(Problem::InvalidConfig);
        }
        if !facts.continuous
            || authority.actor_status == ActorStatus::Uncertain
            || observation.coverage != Coverage::Complete
            || matches!(facts.list, ListResult::Conflict | ListResult::Unavailable)
            || observation.kind == MessageKind::Unsupported
        {
            self.invalidate(community);
            return Outcome::Unavailable(Problem::Coverage);
        }
        if facts.published_at == 0
            || facts.published_at > facts.revision_at
            || facts.revision_at > now
            || (!facts.is_edit && facts.published_at != facts.revision_at)
        {
            self.invalidate(community);
            return Outcome::Unavailable(Problem::Clock);
        }
        if (observation.kind == MessageKind::Album) != facts.album_id.is_some()
            || facts.album_id == Some(0)
            || (matches!(
                observation.kind,
                MessageKind::EditedText | MessageKind::EditedCaption
            ) && !facts.is_edit)
            || (matches!(observation.kind, MessageKind::Text | MessageKind::Caption)
                && facts.is_edit)
        {
            self.invalidate(community);
            return Outcome::Unavailable(Problem::Coverage);
        }
        if observation.kind == MessageKind::Service || matches!(observation.sender, Sender::Bot(_))
        {
            return Outcome::Ignored;
        }
        let Some(actor) = Actor::from_sender(observation.sender) else {
            self.invalidate(community);
            return Outcome::Unavailable(Problem::Coverage);
        };
        let excluded = authority.actor_status == ActorStatus::Exempt
            || facts.approved_publication
            || facts.list == ListResult::Exempt
            || observation.kind == MessageKind::Forwarded
            || matches!(facts.content, Content::Excluded);
        if !self.chats.contains_key(&chat) && self.chats.len() >= self.limits.communities {
            self.cleanup(now);
            if self.chats.len() >= self.limits.communities {
                return Outcome::Unavailable(Problem::Capacity);
            }
        }
        let state = self
            .chats
            .entry(chat)
            .or_insert_with(|| ChatState::new(config, mode, now));
        if state.config != config || state.mode != mode {
            if state.config.policy_revision == config.policy_revision {
                state.reset(now);
                return Outcome::Unavailable(Problem::PolicyConflict);
            }
            *state = ChatState::new(config, mode, now);
        }
        state.prune(now);
        let outcome = state.record(actor, facts, excluded, self.limits.records_per_chat);
        if matches!(outcome, Outcome::Unavailable(_)) {
            state.reset(now);
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
