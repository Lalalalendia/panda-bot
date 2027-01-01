use super::{Config, Context, Phase, Problem, State, MAX_PERIOD};

impl Phase {
    pub(super) fn incident(self) -> Option<u64> {
        match self {
            Self::Normal => None,
            Self::Suspected { incident, .. }
            | Self::Enhanced { incident, .. }
            | Self::Recovery { incident, .. }
            | Self::ManualPause { incident, .. }
            | Self::ManualEnhanced { incident, .. } => Some(incident),
        }
    }

    pub(super) fn expires(self) -> Option<u64> {
        match self {
            Self::Normal => None,
            Self::Suspected { until, .. }
            | Self::Enhanced { until, .. }
            | Self::Recovery { until, .. }
            | Self::ManualPause { until, .. }
            | Self::ManualEnhanced { until, .. } => Some(until),
        }
    }

    pub(super) fn enhanced(self) -> bool {
        matches!(self, Self::Enhanced { .. } | Self::ManualEnhanced { .. })
    }
}

pub(super) fn validate(config: Config, context: Context, state: State) -> Result<(), Problem> {
    if !config.valid() {
        return Err(Problem::Config);
    }
    if !context.matches(config) || state.community != config.community {
        return Err(Problem::Scope);
    }
    if state.version == 0
        || state.version == u64::MAX
        || state.policy_revision == 0
        || state.policy_revision > config.policy_revision
    {
        return Err(Problem::State);
    }
    if state.updated_at > context.now || context.now > u64::MAX - MAX_PERIOD {
        return Err(Problem::Clock);
    }
    if state
        .phase
        .incident()
        .is_some_and(|id| id == 0 || id > state.version)
        || state
            .phase
            .expires()
            .is_some_and(|until| until <= state.updated_at || until - state.updated_at > MAX_PERIOD)
    {
        return Err(Problem::State);
    }
    if let Phase::Suspected {
        since,
        strong_since,
        until,
        ..
    } = state.phase
    {
        if since > state.updated_at
            || until - since > MAX_PERIOD
            || strong_since.is_some_and(|strong| strong < since || strong > state.updated_at)
        {
            return Err(Problem::State);
        }
    }
    Ok(())
}

pub(super) fn transition(state: State, config: Config, now: u64, phase: Phase) -> State {
    State {
        community: state.community,
        policy_revision: config.policy_revision,
        version: state.version + 1,
        updated_at: now,
        phase,
    }
}

pub(super) fn recover(state: State, config: Config, now: u64) -> State {
    let phase = state
        .phase
        .incident()
        .map_or(Phase::Normal, |incident| Phase::Recovery {
            incident,
            until: now + config.cooldown,
        });
    transition(state, config, now, phase)
}

pub(super) fn expired(state: State, config: Config, now: u64) -> Option<State> {
    if state.phase.expires().is_none_or(|until| now < until) {
        return None;
    }
    Some(if matches!(state.phase, Phase::Recovery { .. }) {
        transition(state, config, now, Phase::Normal)
    } else {
        recover(state, config, now)
    })
}
