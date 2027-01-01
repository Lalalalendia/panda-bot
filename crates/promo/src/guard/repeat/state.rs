use std::collections::{BTreeMap, BTreeSet};

use super::fingerprint::{Fingerprint, Keys};
use super::{Config, Content, Counts, Facts, Outcome, Problem};
use crate::guard::{Mode, Sender};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Actor {
    User(u64),
    Chat(i64),
}

impl Actor {
    pub fn from_sender(sender: Sender) -> Option<Self> {
        match sender {
            Sender::User(id) if id > 0 => Some(Self::User(id)),
            Sender::Chat(id) if id < 0 => Some(Self::Chat(id)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Record {
    actor: Actor,
    revision: u64,
    published_at: u64,
    revision_at: u64,
    album_id: Option<u64>,
    fingerprint: Option<Fingerprint>,
}

pub(super) struct ChatState {
    pub config: Config,
    pub mode: Mode,
    started: u64,
    keys: Keys,
    records: BTreeMap<i64, Record>,
    expiry: BTreeSet<(u64, i64)>,
    groups: BTreeMap<Fingerprint, BTreeSet<i64>>,
    albums: BTreeMap<u64, i64>,
}

impl ChatState {
    pub fn new(config: Config, mode: Mode, now: u64) -> Self {
        Self {
            config,
            mode,
            started: now,
            keys: Keys::new(),
            records: BTreeMap::new(),
            expiry: BTreeSet::new(),
            groups: BTreeMap::new(),
            albums: BTreeMap::new(),
        }
    }

    pub fn reset(&mut self, now: u64) {
        *self = Self::new(self.config, self.mode, now);
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn idle(&self, now: u64) -> bool {
        self.records.is_empty() && now.saturating_sub(self.started) >= self.config.retention()
    }

    fn remove(&mut self, id: i64) {
        let Some(record) = self.records.remove(&id) else {
            return;
        };
        self.expiry.remove(&(record.published_at, id));
        if let Some(fp) = record.fingerprint {
            if let Some(group) = self.groups.get_mut(&fp) {
                group.remove(&id);
                if group.is_empty() {
                    self.groups.remove(&fp);
                }
            }
        }
        if let Some(album) = record.album_id {
            self.albums.remove(&album);
        }
    }

    pub fn prune(&mut self, now: u64) {
        let Some(cutoff) = now.checked_sub(self.config.retention()) else {
            return;
        };
        while let Some(&(at, id)) = self.expiry.first() {
            if at > cutoff {
                break;
            }
            self.remove(id);
        }
    }

    fn insert(&mut self, id: i64, record: Record) {
        self.records.insert(id, record);
        self.expiry.insert((record.published_at, id));
        if let Some(fp) = record.fingerprint {
            self.groups.entry(fp).or_default().insert(id);
        }
        if let Some(album) = record.album_id {
            self.albums.insert(album, id);
        }
    }

    pub fn record(
        &mut self,
        actor: Actor,
        facts: Facts<'_>,
        excluded: bool,
        capacity: usize,
    ) -> Outcome {
        let id = facts.observation.message.message_id;
        let old = self.records.get(&id).copied();
        if let Some(previous) = old {
            if previous.actor != actor
                || previous.published_at != facts.published_at
                || previous.album_id != facts.album_id
            {
                return Outcome::Unavailable(Problem::Conflict);
            }
            if facts.observation.revision < previous.revision {
                return Outcome::Stale;
            }
        }
        if facts.now - facts.published_at >= self.config.retention() {
            return Outcome::Late;
        }
        let fingerprint = if excluded {
            None
        } else {
            match facts.content {
                Content::Original { text, targets } => {
                    let result = self.keys.fingerprint(text, targets, self.config.min_chars);
                    let Ok(fp) = result else {
                        return Outcome::Unavailable(Problem::Capacity);
                    };
                    fp
                }
                Content::Excluded => None,
                Content::Unsupported => return Outcome::Unavailable(Problem::Coverage),
            }
        };
        let record = Record {
            actor,
            revision: facts.observation.revision,
            published_at: facts.published_at,
            revision_at: facts.revision_at,
            album_id: facts.album_id,
            fingerprint,
        };
        if let Some(previous) = old {
            if previous.revision == record.revision {
                return if previous == record {
                    Outcome::Duplicate
                } else {
                    Outcome::Unavailable(Problem::Conflict)
                };
            }
            if !facts.is_edit || record.revision_at < previous.revision_at {
                return Outcome::Unavailable(Problem::Conflict);
            }
        }
        if facts.now - facts.revision_at > self.config.max_lateness
            || facts.published_at < self.started
        {
            return Outcome::Unavailable(Problem::Coverage);
        }
        if old.is_none() && facts.is_edit {
            return Outcome::Unavailable(Problem::Coverage);
        }
        if facts
            .album_id
            .and_then(|album| self.albums.get(&album))
            .is_some_and(|known| *known != id)
        {
            return Outcome::Unavailable(Problem::Conflict);
        }
        if old.is_none() && self.len() >= capacity {
            return Outcome::Unavailable(Problem::Capacity);
        }
        if old.is_some() {
            self.remove(id);
        }
        self.insert(id, record);
        let Some(fp) = fingerprint else {
            return Outcome::Ignored;
        };
        if facts.revision_at - self.started < self.config.window_seconds {
            return Outcome::WarmingUp;
        }
        self.count(fp, record)
    }

    fn count(&self, fp: Fingerprint, current: Record) -> Outcome {
        let mut same_actor = 0;
        let mut users = BTreeSet::new();
        if let Some(group) = self.groups.get(&fp) {
            for id in group {
                let Some(record) = self.records.get(id) else {
                    return Outcome::Unavailable(Problem::Conflict);
                };
                if record.revision_at > current.revision_at
                    || record.published_at > current.revision_at
                    || current.revision_at - record.published_at >= self.config.window_seconds
                {
                    continue;
                }
                if record.actor == current.actor {
                    same_actor += 1;
                }
                if let Actor::User(user) = record.actor {
                    users.insert(user);
                }
            }
        }
        Outcome::Counted(Counts {
            same_actor,
            distinct_users: users.len(),
            repeated: same_actor >= self.config.repeat_threshold,
            campaign_hint: matches!(current.actor, Actor::User(_))
                && fp.chars >= self.config.campaign_min_chars
                && users.len() >= self.config.campaign_threshold,
        })
    }
}
