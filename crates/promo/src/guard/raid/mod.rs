//! Bounded community-level incident proposals. No Telegram mutation.
mod counts;
mod machine;
mod types;

pub use types::*;

use super::policy::{authorize, AccessRequest, Capability, Current, Grant, Role};
use super::Mode;
use machine::{expired, recover, transition, validate};

fn evaluation(status: Status, counts: Counts, next: Option<State>, notify: bool) -> Evaluation {
    Evaluation {
        status,
        counts,
        next,
        notify,
    }
}

/// Pure computation from the latest authoritative window and stored incident.
/// The caller atomically persists the transition using the old version and
/// emits a deduplicated notification. No per-message RaidPattern is emitted.
pub fn evaluate(config: Config, context: Context, state: State, window: Window<'_>) -> Evaluation {
    let empty = Counts::default();
    if let Err(problem) = validate(config, context, state) {
        return evaluation(Status::Unavailable(problem), empty, None, false);
    }
    if state.policy_revision != config.policy_revision {
        return evaluation(
            Status::Unavailable(Problem::State),
            empty,
            Some(recover(state, config, context.now)),
            false,
        );
    }
    if let Some(next) = expired(state, config, context.now) {
        return evaluation(Status::Quiet, empty, Some(next), false);
    }
    if !context.enabled() {
        let next = if matches!(state.phase, Phase::Normal | Phase::Recovery { .. }) {
            None
        } else {
            Some(recover(state, config, context.now))
        };
        return evaluation(Status::Disabled, empty, next, false);
    }
    if state.phase.enhanced()
        && (!config.allow_enhanced
            || !context.can_enhance
            || (matches!(state.phase, Phase::Enhanced { .. })
                && context.policy.modes.raid != Mode::Automatic)
            || (matches!(state.phase, Phase::ManualEnhanced { .. }) && !config.allow_manual))
    {
        return evaluation(
            Status::Unavailable(Problem::Authority),
            empty,
            Some(recover(state, config, context.now)),
            false,
        );
    }
    let counts = match counts::measure(config, window, context.now) {
        Ok(counts) => counts,
        Err(problem) => {
            // Missing coverage must stop automatic strengthening and reset
            // suspicion continuity. A finite manual pause is unaffected.
            let next = if matches!(state.phase, Phase::Suspected { .. }) || state.phase.enhanced() {
                Some(recover(state, config, context.now))
            } else {
                None
            };
            return evaluation(Status::Unavailable(problem), empty, next, false);
        }
    };
    let alert = counts.burst
        || counts.violating_users >= config.violation_threshold
        || counts.campaigns >= config.campaign_threshold;
    let status = if counts.corroborated {
        Status::StrongEvidence
    } else if alert {
        Status::Alert
    } else {
        Status::Quiet
    };
    let now = context.now;
    let next = match state.phase {
        Phase::Normal if alert => Some(transition(
            state,
            config,
            now,
            Phase::Suspected {
                incident: state.version + 1,
                since: now,
                strong_since: counts.corroborated.then_some(now),
                until: now + config.incident_ttl,
            },
        )),
        Phase::Suspected { .. } if !alert => Some(recover(state, config, now)),
        Phase::Suspected {
            incident,
            since,
            strong_since,
            until,
        } => {
            let confirmed = strong_since.is_some_and(|start| {
                now - start >= config.confirm_after && now - start <= config.window
            });
            if counts.corroborated
                && confirmed
                && context.policy.modes.raid == Mode::Automatic
                && config.allow_enhanced
                && context.can_enhance
            {
                Some(transition(
                    state,
                    config,
                    now,
                    Phase::Enhanced { incident, until },
                ))
            } else {
                let next_strong = if counts.corroborated {
                    Some(
                        strong_since
                            .filter(|start| now - *start <= config.window)
                            .unwrap_or(now),
                    )
                } else {
                    None
                };
                if next_strong != strong_since {
                    Some(transition(
                        state,
                        config,
                        now,
                        Phase::Suspected {
                            incident,
                            since,
                            strong_since: next_strong,
                            until,
                        },
                    ))
                } else {
                    None
                }
            }
        }
        Phase::Enhanced { .. } if !counts.corroborated => Some(recover(state, config, now)),
        _ => None,
    };
    let notify = matches!(state.phase, Phase::Normal)
        && next.is_some_and(|next| matches!(next.phase, Phase::Suspected { .. }));
    evaluation(status, counts, next, notify)
}

/// Owner-only explicit manual override of newcomer verification, not chat
/// permissions or admission denial. The returned state requires durable CAS.
pub fn manual(
    config: Config,
    context: Context,
    state: State,
    current: Current,
    request: AccessRequest,
    grant: Grant<'_>,
    command: Manual,
) -> Result<State, Problem> {
    validate(config, context, state)?;
    if state.policy_revision != config.policy_revision
        || current.community != config.community
        || current.policy_revision != config.policy_revision
        || current.now != context.now
        || request.capability != Capability::Configure
        || grant.role != Role::Owner
        || !config.allow_manual
        || !context.enabled()
        || !current.enabled
        || context.policy.modes.raid == Mode::Observe
    {
        return Err(Problem::Authority);
    }
    authorize(request, grant, current).map_err(|_| Problem::Authority)?;
    let now = context.now;
    if command == Manual::End {
        return Ok(recover(state, config, now));
    }
    let until = match command {
        Manual::Pause { until } | Manual::Enhance { until } => until,
        Manual::End => return Err(Problem::State),
    };
    if until <= now || until - now > config.incident_ttl {
        return Err(Problem::Clock);
    }
    if matches!(command, Manual::Enhance { .. }) && (!config.allow_enhanced || !context.can_enhance)
    {
        return Err(Problem::Authority);
    }
    let incident = state.phase.incident().unwrap_or(state.version + 1);
    let phase = match command {
        Manual::Pause { .. } => Phase::ManualPause { incident, until },
        Manual::Enhance { .. } => Phase::ManualEnhanced { incident, until },
        Manual::End => return Err(Problem::State),
    };
    Ok(transition(state, config, now, phase))
}

#[cfg(test)]
mod tests;
