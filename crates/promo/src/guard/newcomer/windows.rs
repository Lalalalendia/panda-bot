use crate::guard::policy::Community;
use crate::guard::policy::ListResult;
use crate::guard::{
    filters, ActorStatus, AuthoritySnapshot, Coverage, Evidence, Finding, MessageKind, Mode,
    Observation, Policy, Reason, Sender, Signal,
};

use super::{initial, valid_window, Expiry, Key, Lease, Live, Permissions, Plan, Problem, Purpose};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkWindow {
    pub seconds: u64,
    pub rule_id: u64,
}

/// All options are explicitly selected per community; None is disabled.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Options {
    pub first_message: Option<u64>,
    pub links: Option<LinkWindow>,
    pub media: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub community: Community,
    pub revision: u64,
    pub options: Options,
}

impl Config {
    fn valid(self) -> bool {
        self.community.valid()
            && self.revision > 0
            && self.options.first_message.is_none_or(valid_window)
            && self.options.media.is_none_or(valid_window)
            && self
                .options
                .links
                .is_none_or(|link| link.rule_id > 0 && valid_window(link.seconds))
    }
}

/// Authoritative confirmed membership and writable interval. A correct
/// CAPTCHA callback alone is not admission. No participant TOR account needed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Context {
    pub live: Live,
    pub admitted_at: Option<u64>,
    pub writable_since: Option<u64>,
    /// Complete observed event-time watermark, not a local wall clock.
    pub observed_through: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum First {
    Off,
    Awaiting { until: u64 },
    Satisfied { message: i64 },
    ReviewNoMessage { until: u64 },
    Manual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Publication {
    pub episode: Key,
    pub observation: Observation,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    key: Key,
    config: Config,
    started: u64,
    admitted_at: u64,
    updated_at: u64,
    version: u64,
    first: First,
    closed: bool,
}

impl State {
    pub fn begin(config: Config, context: Context) -> Result<Self, Problem> {
        let live = context.live;
        if !config.valid() {
            return Err(Problem::Config);
        }
        if config.community != live.key.community || config.revision != live.policy_revision {
            return Err(Problem::Scope);
        }
        if !live.current()
            || !live.enabled
            || !live
                .permissions
                .effective
                .contains(Permissions::SEND_MESSAGES)
        {
            return Err(Problem::Authority);
        }
        let admitted_at = context.admitted_at.ok_or(Problem::Authority)?;
        let writable_since = context.writable_since.ok_or(Problem::Authority)?;
        let started = admitted_at.max(writable_since);
        if started == 0 || started > live.now || context.observed_through > live.now {
            return Err(Problem::Clock);
        }
        let first = match config.options.first_message {
            Some(seconds) => First::Awaiting {
                until: started.checked_add(seconds).ok_or(Problem::Clock)?,
            },
            None => First::Off,
        };
        Ok(Self {
            key: live.key,
            config,
            started,
            admitted_at,
            updated_at: live.now,
            version: 1,
            first,
            closed: false,
        })
    }

    pub fn first(self) -> First {
        self.first
    }

    pub fn version(self) -> u64 {
        self.version
    }

    pub fn started(self) -> u64 {
        self.started
    }

    pub fn closed(self) -> bool {
        self.closed
    }

    fn validate(self, context: Context) -> Result<(), Problem> {
        if self.key != context.live.key {
            return Err(Problem::Scope);
        }
        if context.live.now < self.updated_at
            || context.observed_through > context.live.now
            || self.version == u64::MAX
        {
            return Err(Problem::Clock);
        }
        Ok(())
    }

    fn active(self, context: Context) -> bool {
        !self.closed
            && context.live.current()
            && context.live.enabled
            && context.live.policy_revision == self.config.revision
            && context.admitted_at == Some(self.admitted_at)
    }

    fn writable(self, context: Context) -> bool {
        context
            .live
            .permissions
            .effective
            .contains(Permissions::SEND_MESSAGES)
            && context.writable_since.is_some_and(|at| at <= self.started)
    }

    fn change(mut self, context: Context, first: First, closed: bool) -> Self {
        self.first = first;
        self.closed = closed;
        self.updated_at = context.live.now;
        self.version += 1;
        self
    }

    fn pending(self) -> bool {
        matches!(
            self.first,
            First::Awaiting { .. } | First::ReviewNoMessage { .. }
        )
    }

    /// Missing coverage or interrupted ability to write is never a violation.
    /// No kick, mute or spam finding follows from a silent reader.
    pub fn tick(self, context: Context) -> Result<Self, Problem> {
        self.validate(context)?;
        if self.closed {
            return Ok(self);
        }
        if !self.active(context) {
            return Ok(self.change(
                context,
                if self.pending() {
                    First::Manual
                } else {
                    self.first
                },
                true,
            ));
        }
        if self.pending() && !self.writable(context) {
            return Ok(self.change(context, First::Manual, false));
        }
        if let First::Awaiting { until } = self.first {
            if context.live.now >= until && context.observed_through >= until {
                return Ok(self.change(context, First::ReviewNoMessage { until }, false));
            }
        }
        Ok(self)
    }

    /// Source timestamp, not processing time. A late eligible publication
    /// can correct a previous review-only absence result.
    pub fn observe(self, context: Context, event: Publication) -> Result<Self, Problem> {
        self.validate(context)?;
        let message = event.observation.key.message;
        if event.episode != self.key
            || message.scope != self.key.community.scope
            || message.chat_id != self.key.community.chat_id
        {
            return Err(Problem::Scope);
        }
        if event.at > context.live.now {
            return Err(Problem::Clock);
        }
        if !self.active(context) || !self.writable(context) {
            return self.tick(context);
        }
        let until = match self.first {
            First::Awaiting { until } | First::ReviewNoMessage { until } => until,
            _ => return self.tick(context),
        };
        if event.at < self.started
            || event.at >= until
            || event.observation.sender != Sender::User(self.key.user)
            || message.message_id <= 0
            || event.observation.key.revision == 0
            || !matches!(
                event.observation.kind,
                MessageKind::Text
                    | MessageKind::Caption
                    | MessageKind::Forwarded
                    | MessageKind::Album
            )
        {
            return self.tick(context);
        }
        if event.observation.coverage != Coverage::Complete {
            return Ok(self.change(context, First::Manual, false));
        }
        Ok(self.change(
            context,
            First::Satisfied {
                message: message.message_id,
            },
            false,
        ))
    }

    /// Optional finite media-only restriction, bound to the confirmed
    /// admission window. No automatic application over existing restrictions.
    pub fn media(self, context: Context, lease_id: u64) -> Result<Plan, Problem> {
        self.validate(context)?;
        if !self.active(context) {
            return Err(Problem::Authority);
        }
        let seconds = self.config.options.media.ok_or(Problem::Config)?;
        let until = self.started.checked_add(seconds).ok_or(Problem::Clock)?;
        initial(
            context.live,
            Lease {
                id: lease_id,
                purpose: Purpose::NewcomerMedia,
                allowed: Permissions::ALL.without(Permissions::MEDIA),
                expiry: Expiry::Until(until),
            },
        )
    }

    pub fn links(
        self,
        context: Context,
        event: Publication,
        policy: Policy,
        authority: AuthoritySnapshot,
        facts: filters::Facts<'_>,
    ) -> LinkOutcome {
        let o = event.observation;
        let message = o.key.message;
        if self.validate(context).is_err()
            || event.episode != self.key
            || message.scope != self.key.community.scope
            || message.chat_id != self.key.community.chat_id
            || policy.scope != message.scope
            || policy.chat_id != message.chat_id
            || policy.revision != self.config.revision
            || authority.observation != o.key
            || authority.policy_revision != policy.revision
            || facts.observation != o.key
            || facts.policy_revision != policy.revision
            || event.at > context.live.now
        {
            return LinkOutcome::Unavailable;
        }
        if !self.active(context) {
            return if self.closed
                || !context.live.enabled
                || context.live.policy_revision != self.config.revision
            {
                LinkOutcome::Off
            } else {
                LinkOutcome::Unavailable
            };
        }
        let Some(window) = self.config.options.links else {
            return LinkOutcome::Off;
        };
        if !policy.enabled || policy.modes.link_word == Mode::Off {
            return LinkOutcome::Off;
        }
        let Some(until) = self.started.checked_add(window.seconds) else {
            return LinkOutcome::Unavailable;
        };
        if event.at < self.started || event.at >= until || context.live.now >= until {
            return LinkOutcome::Off;
        }
        if authority.actor_status == ActorStatus::Exempt || facts.list == ListResult::Exempt {
            return LinkOutcome::Exempt;
        }
        if !authority.community_verified
            || authority.actor_status != ActorStatus::VerifiedRegularUser
            || o.sender != Sender::User(self.key.user)
            || message.message_id <= 0
            || o.key.revision == 0
            || o.coverage != Coverage::Complete
            || !facts.complete
            || matches!(facts.list, ListResult::Conflict | ListResult::Unavailable)
            || !matches!(
                o.kind,
                MessageKind::Text
                    | MessageKind::Caption
                    | MessageKind::EditedText
                    | MessageKind::EditedCaption
                    | MessageKind::Forwarded
            )
        {
            return LinkOutcome::Unavailable;
        }
        match filters::validated_link_count(facts.text, facts.entities) {
            Ok(0) => LinkOutcome::NoSignal,
            Ok(_) => LinkOutcome::Signal(Signal {
                observation: o.key,
                policy_revision: policy.revision,
                finding: Finding {
                    reason: Reason::ProhibitedLink,
                    evidence: if facts.original && o.kind != MessageKind::Forwarded {
                        Evidence::ExplicitRule(window.rule_id)
                    } else {
                        Evidence::Heuristic
                    },
                },
            }),
            Err(()) => LinkOutcome::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkOutcome {
    Off,
    Exempt,
    Unavailable,
    NoSignal,
    Signal(Signal),
}
