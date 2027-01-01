use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included};

use super::{Activity, Category, Config, Counts, Event, Identity, Outcome, Problem, Windows};
use crate::guard::Sender;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Actor {
    User(u64),
    Chat(i64),
}

impl Actor {
    pub(super) fn from_sender(sender: Sender) -> Option<Self> {
        match sender {
            Sender::User(id) if id > 0 => Some(Self::User(id)),
            Sender::Chat(id) if id < 0 => Some(Self::Chat(id)),
            _ => None,
        }
    }
}

type Stream = (Actor, Category);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Record {
    actor: Actor,
    activity: Activity,
    at: u64,
    counted: Option<Category>,
}

#[derive(Clone, Copy, Debug)]
struct Album {
    actor: Actor,
    members: usize,
}

pub(super) struct ChatState {
    pub config: Config,
    pub started: u64,
    pub touched: u64,
    seen: BTreeMap<Identity, Record>,
    expiry: BTreeSet<(u64, Identity)>,
    streams: BTreeMap<Stream, BTreeMap<u64, usize>>,
    albums: BTreeMap<u64, Album>,
}

impl ChatState {
    pub fn new(config: Config, now: u64) -> Self {
        Self {
            config,
            started: now,
            touched: now,
            seen: BTreeMap::new(),
            expiry: BTreeSet::new(),
            streams: BTreeMap::new(),
            albums: BTreeMap::new(),
        }
    }

    pub fn reset(&mut self, now: u64) {
        *self = Self::new(self.config, now);
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn idle(&self, now: u64) -> bool {
        self.seen.is_empty() && now.saturating_sub(self.touched) >= self.config.retention()
    }

    pub fn prune(&mut self, now: u64) {
        let Some(cutoff) = now.checked_sub(self.config.retention()) else {
            return;
        };
        while self.expiry.first().is_some_and(|(at, _)| *at <= cutoff) {
            let Some((_, id)) = self.expiry.pop_first() else {
                break;
            };
            let Some(record) = self.seen.remove(&id) else {
                continue;
            };
            if let Some(category) = record.counted {
                let key = (record.actor, category);
                if let Some(times) = self.streams.get_mut(&key) {
                    if let Some(count) = times.get_mut(&record.at) {
                        *count -= 1;
                        if *count == 0 {
                            times.remove(&record.at);
                        }
                    }
                    if times.is_empty() {
                        self.streams.remove(&key);
                    }
                }
            }
            if let Activity::AlbumItem { album_id, .. } = record.activity {
                if let Some(album) = self.albums.get_mut(&album_id) {
                    album.members -= 1;
                    if album.members == 0 {
                        self.albums.remove(&album_id);
                    }
                }
            }
        }
    }

    pub fn replay(&self, id: Identity, actor: Actor, event: Event) -> Option<Outcome> {
        self.seen.get(&id).map(|r| {
            if r.actor == actor && r.activity == event.activity && r.at == event.at {
                Outcome::Duplicate
            } else {
                Outcome::Unavailable(Problem::ConflictingEvent)
            }
        })
    }

    pub fn insert(
        &mut self,
        actor: Actor,
        event: Event,
        id: Identity,
        category: Category,
        album_capacity: usize,
    ) -> Outcome {
        let counted = if let Activity::AlbumItem { album_id, .. } = event.activity {
            if let Some(album) = self.albums.get_mut(&album_id) {
                if album.actor != actor {
                    return Outcome::Unavailable(Problem::ConflictingEvent);
                }
                if album.members >= album_capacity {
                    return Outcome::Unavailable(Problem::Capacity);
                }
                album.members += 1;
                None
            } else {
                self.albums.insert(album_id, Album { actor, members: 1 });
                Some(category)
            }
        } else {
            Some(category)
        };
        self.seen.insert(
            id,
            Record {
                actor,
                activity: event.activity,
                at: event.at,
                counted,
            },
        );
        self.expiry.insert((event.at, id));
        if let Some(category) = counted {
            *self
                .streams
                .entry((actor, category))
                .or_default()
                .entry(event.at)
                .or_default() += 1;
        }
        if event.at.saturating_sub(self.started) < self.config.categories.longest() {
            return Outcome::WarmingUp;
        }
        let Some(category) = counted else {
            return Outcome::AlbumMember;
        };
        let Some(windows) = self.config.categories.windows(category) else {
            return Outcome::Ignored;
        };
        Outcome::Counted(self.counts(actor, category, event.at, windows))
    }

    fn counts(&self, actor: Actor, category: Category, at: u64, windows: Windows) -> Counts {
        let times = self.streams.get(&(actor, category));
        let count = |seconds| {
            times.map_or(0, |times| match at.checked_sub(seconds) {
                Some(start) => times
                    .range((Excluded(start), Included(at)))
                    .map(|(_, n)| n)
                    .sum(),
                None => times.range(..=at).map(|(_, n)| n).sum(),
            })
        };
        let burst = count(windows.burst.seconds);
        let sustained = count(windows.sustained.seconds);
        Counts {
            category,
            burst,
            sustained,
            burst_exceeded: burst > windows.burst.max_events,
            sustained_exceeded: sustained > windows.sustained.max_events,
        }
    }
}
