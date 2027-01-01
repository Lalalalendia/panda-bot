use crate::guard::policy::{Community, Current, ListResult};
use crate::guard::{
    coordinator, filters, flood, repeat, scam, spam, ActorStatus, AuthoritySnapshot, Coverage,
    DecisionKey, MessageKey, MessageKind, Observation, ObservationKey, Policy, Sender,
};

use super::types::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RevisionState {
    Current,
    AlreadyProcessed,
    Superseded,
}

/// Current canonical revision read from TOR, not derived from update_id,
/// message_id, edit_date or an in-memory counter.
#[derive(Clone, Copy)]
pub struct Revision {
    pub row: RowKey,
    pub message_id: i64,
    pub sender: Sender,
    pub revision: u64,
    pub published_at: u64,
    pub revision_at: u64,
    pub observed_at: u64,
    pub valid_until: u64,
    pub state: RevisionState,
}

#[derive(Clone, Copy)]
pub struct Lists {
    pub flood: ListResult,
    pub repetition: ListResult,
    pub scam: ListResult,
    pub links: ListResult,
    pub spam: ListResult,
}

/// All authorization, applicability and rules come from a fresh trusted
/// TOR/Telegram read, correlated to the claimed row and binding.
pub struct Evaluation<'a> {
    pub binding: Binding,
    pub row: RowKey,
    pub current: Current,
    pub policy: Policy,
    pub authority: AuthoritySnapshot,
    pub observed_at: u64,
    pub valid_until: u64,
    pub continuous: bool,
    pub lists: Lists,
    pub approved_publication: bool,
    pub verified_handle: Option<&'a str>,
    pub scam_incident: Option<scam::Incident>,
    pub flood: Option<flood::Config>,
    pub repeat: Option<repeat::Config>,
    pub scam: Option<&'a scam::Rules>,
    pub filters: Option<&'a filters::Rules>,
    pub spam: Option<&'a spam::Rules>,
    pub newcomer_links_required: bool,
}

/// Durable proposal key includes the actual bot and binding generation.
/// Update replay and logical decision identity are intentionally separate.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct LogicalKey {
    pub partition: Partition,
    pub decision: DecisionKey,
}

pub struct Proposal {
    pub row: RowKey,
    pub key: LogicalKey,
    pub result: coordinator::Coordinated,
}

/// One processor for one verified binding. It must not be shared across
/// bot replacements or environments. A lost commit/lease resets both trackers.
pub struct Processor {
    partition: Partition,
    flood: flood::FloodTracker,
    repeat: repeat::RepeatTracker,
}

impl Processor {
    pub fn new(
        partition: Partition,
        flood_limits: flood::Limits,
        repeat_limits: repeat::Limits,
    ) -> Result<Self, Problem> {
        if !partition.valid() {
            return Err(Problem::Binding);
        }
        Ok(Self {
            partition,
            flood: flood::FloodTracker::new(flood_limits).map_err(|_| Problem::Coverage)?,
            repeat: repeat::RepeatTracker::new(repeat_limits).map_err(|_| Problem::Coverage)?,
        })
    }

    fn community(&self) -> Community {
        Community {
            scope: self.partition.endpoint.scope,
            chat_id: self.partition.chat_id,
        }
    }

    /// The caller must invoke this on claim loss, failed/unknown commit,
    /// pause, disconnect or gap; the next binding requires a new processor.
    pub fn invalidate(&mut self) {
        let community = self.community();
        self.flood.invalidate(community);
        self.repeat.invalidate(community);
    }

    fn check(
        &self,
        decoded: &Decoded,
        revision: Revision,
        context: &Evaluation<'_>,
    ) -> Result<Observation, Problem> {
        context.binding.check()?;
        if self.partition != context.binding.partition
            || decoded.key.partition != self.partition
            || context.row != decoded.key
            || revision.row != decoded.key
        {
            return Err(Problem::Binding);
        }
        let Event::Message(message) = &decoded.event else {
            return Err(Problem::Coverage);
        };
        let now = context.binding.now;
        if now >= decoded.valid_until
            || context.current.now != now
            || revision.observed_at > now
            || now >= revision.valid_until
            || context.observed_at > now
            || now >= context.valid_until
            || revision.valid_until - revision.observed_at > 60
            || context.valid_until - context.observed_at > 60
            || !context.current.connected
            || context.current.community != self.community()
            || context.current.policy_revision != context.policy.revision
            || context.current.grant_revision == 0
            || context.current.enabled != context.policy.enabled
            || context.policy.scope != self.partition.endpoint.scope
            || context.policy.chat_id != self.partition.chat_id
            || context.policy.revision == 0
        {
            return Err(Problem::Stale);
        }
        if revision.message_id != message.id
            || revision.sender != message.sender
            || revision.revision == 0
            || revision.published_at != message.published_at
            || revision.revision_at != message.revision_at
        {
            return Err(Problem::Revision);
        }
        match revision.state {
            RevisionState::AlreadyProcessed => return Err(Problem::Replay),
            RevisionState::Superseded => return Err(Problem::Superseded),
            RevisionState::Current => {}
        }
        let observation = Observation {
            key: ObservationKey {
                message: MessageKey {
                    scope: self.partition.endpoint.scope,
                    chat_id: self.partition.chat_id,
                    message_id: message.id,
                },
                update_id: decoded.key.update_id,
                revision: revision.revision,
            },
            sender: message.sender,
            kind: message.kind,
            coverage: if message.complete && context.continuous {
                Coverage::Complete
            } else {
                Coverage::Partial
            },
        };
        if context.authority.observation != observation.key
            || context.authority.policy_revision != context.policy.revision
            || !context.authority.community_verified
        {
            return Err(Problem::Revision);
        }
        Ok(observation)
    }

    fn flood(
        &mut self,
        message: &Message,
        observation: Observation,
        c: &Evaluation<'_>,
    ) -> Option<coordinator::Bound<flood::Outcome>> {
        let community = self.community();
        let Some(config) = c.flood.filter(|config| config.mode == c.policy.modes.flood) else {
            self.flood.invalidate(community);
            return None;
        };
        if matches!(message.kind, MessageKind::Album | MessageKind::Unsupported) {
            self.flood.invalidate(community);
            return None;
        }
        let activity = if message.kind == MessageKind::Service {
            flood::Activity::Service
        } else if message.is_edit {
            flood::Activity::Edit {
                message_id: message.id,
                revision: observation.key.revision,
            }
        } else if message.is_command {
            flood::Activity::Command {
                message_id: message.id,
            }
        } else {
            flood::Activity::Post {
                message_id: message.id,
            }
        };
        let eligibility = match c.authority.actor_status {
            ActorStatus::Exempt => flood::Eligibility::Exempt,
            ActorStatus::VerifiedRegularUser if matches!(message.sender, Sender::User(_)) => {
                flood::Eligibility::Eligible
            }
            _ => flood::Eligibility::Unknown,
        };
        let value = self.flood.observe(
            config,
            flood::Event {
                community,
                policy_revision: c.policy.revision,
                sender: message.sender,
                activity,
                at: message.revision_at,
            },
            flood::Context {
                current: c.current,
                eligibility,
                list: c.lists.flood,
                continuous: c.continuous,
            },
        );
        Some(bound(observation, c.policy, value))
    }

    fn repetition(
        &mut self,
        message: &Message,
        observation: Observation,
        c: &Evaluation<'_>,
        targets: &[&str],
        links_complete: bool,
    ) -> Option<coordinator::Bound<repeat::Outcome>> {
        let community = self.community();
        let Some(config) = c.repeat else {
            self.repeat.invalidate(community);
            return None;
        };
        if matches!(message.kind, MessageKind::Album | MessageKind::Unsupported) {
            self.repeat.invalidate(community);
            return None;
        }
        let content = if message.is_command
            || message.provenance == Provenance::QuotedOrForwarded
            || c.approved_publication
        {
            repeat::Content::Excluded
        } else if message.complete && links_complete && message.provenance == Provenance::Original {
            repeat::Content::Original {
                text: &message.text,
                targets,
            }
        } else {
            repeat::Content::Unsupported
        };
        let value = self.repeat.observe(
            config,
            observation,
            c.policy,
            c.authority,
            repeat::Facts {
                observation: observation.key,
                policy_revision: c.policy.revision,
                published_at: message.published_at,
                revision_at: message.revision_at,
                now: c.current.now,
                is_edit: message.is_edit,
                album_id: None,
                content,
                list: c.lists.repetition,
                approved_publication: c.approved_publication,
                continuous: c.continuous,
            },
        );
        Some(bound(observation, c.policy, value))
    }

    /// Actual parsing-to-detector path. No network or durable writes.
    /// The caller commits Proposal.row + LogicalKey and effects in TOR,
    /// then acknowledges the claim. On uncertain commit invalidate state;
    /// replay must read the previously committed decision instead of rerunning.
    pub fn evaluate(
        &mut self,
        decoded: &Decoded,
        revision: Revision,
        c: Evaluation<'_>,
    ) -> Result<Proposal, Problem> {
        let observation = self.check(decoded, revision, &c)?;
        let Event::Message(message) = &decoded.event else {
            return Err(Problem::Coverage);
        };
        let entities = message.entities();
        let spans = filters::link_spans(&message.text, &entities);
        let links_complete = filters::validated_link_count(&message.text, &entities).is_ok();
        let mut targets = Vec::new();
        let mut scam_links = Vec::new();
        if let Ok(spans) = spans {
            for span in spans {
                let displayed_url = message.text.get(span.start..span.end).filter(|s| {
                    scam::address::Address::parse(s).is_some() || scam::address::host(s).is_some()
                });
                targets.push(span.target);
                scam_links.push(scam::Link {
                    target: span.target,
                    displayed_url,
                });
            }
        }
        if !c.policy.enabled || !c.continuous {
            self.invalidate();
        }
        let flood = self.flood(message, observation, &c);
        let repetition = self.repetition(message, observation, &c, &targets, links_complete);
        let original = message.provenance == Provenance::Original;
        let links = c.filters.map(|rules| {
            filters::assess(
                rules,
                observation,
                c.policy,
                c.authority,
                filters::Facts {
                    observation: observation.key,
                    policy_revision: c.policy.revision,
                    text: &message.text,
                    entities: &entities,
                    list: c.lists.links,
                    complete: message.complete,
                    original,
                },
            )
        });
        let scam = c.scam.map(|rules| {
            scam::assess(
                rules,
                observation,
                c.policy,
                c.authority,
                scam::Facts {
                    observation: observation.key,
                    policy_revision: c.policy.revision,
                    links: &scam_links,
                    origin: match message.provenance {
                        Provenance::Original => scam::Origin::Original,
                        Provenance::QuotedOrForwarded => scam::Origin::QuotedOrForwarded,
                        Provenance::Unknown => scam::Origin::Unknown,
                    },
                    list: c.lists.scam,
                    approved_publication: c.approved_publication,
                    complete: message.complete,
                    current_handle: c.verified_handle,
                    incident: c.scam_incident,
                    now: c.current.now,
                },
            )
        });
        let spam = c.spam.map(|rules| coordinator::SpamInput {
            rules,
            facts: spam::Facts {
                observation: observation.key,
                policy_revision: c.policy.revision,
                text: &message.text,
                link_entities: targets.len(),
                origin: match message.provenance {
                    Provenance::Original => spam::Origin::Original,
                    Provenance::QuotedOrForwarded => spam::Origin::QuotedOrForwarded,
                    Provenance::Unknown => spam::Origin::Unknown,
                },
                list: c.lists.spam,
                approved_publication: c.approved_publication,
                complete: message.complete && links_complete,
            },
        });
        let result = coordinator::coordinate(
            observation,
            c.policy,
            c.authority,
            coordinator::Inputs {
                flood,
                repetition,
                scam: scam
                    .as_ref()
                    .map(|value| bound(observation, c.policy, value)),
                links: links
                    .as_ref()
                    .map(|value| bound(observation, c.policy, value)),
                spam,
                newcomer_links_required: c.newcomer_links_required,
                newcomer_links: None,
            },
        );
        Ok(Proposal {
            row: decoded.key,
            key: LogicalKey {
                partition: self.partition,
                decision: result.decision.key,
            },
            result,
        })
    }
}

fn bound<T>(observation: Observation, policy: Policy, value: T) -> coordinator::Bound<T> {
    coordinator::Bound {
        observation: observation.key,
        policy_revision: policy.revision,
        value,
    }
}
