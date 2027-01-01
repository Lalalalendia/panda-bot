use super::*;
use crate::guard::policy::{Community, Rights, Subject, TelegramStatus};
use crate::guard::{Modes, Policy};
use panda_core::{Environment, Profile, Scope};

fn fixture() -> (Config, Context, State) {
    let scope = Scope {
        profile: Profile::Promo,
        environment: Environment::Test,
    };
    let community = Community {
        scope,
        chat_id: -100,
    };
    let config = Config {
        community,
        policy_revision: 1,
        window: 20,
        join_threshold: 3,
        request_threshold: 3,
        violation_threshold: 2,
        campaign_threshold: 2,
        baseline_ratio: 2,
        confirm_after: 4,
        incident_ttl: 30,
        cooldown: 10,
        allow_enhanced: true,
        allow_manual: true,
    };
    let context = Context {
        policy: Policy {
            scope,
            chat_id: -100,
            revision: 1,
            enabled: true,
            modes: Modes {
                raid: Mode::Automatic,
                ..Modes::default()
            },
        },
        now: 100,
        connected: true,
        verified: true,
        can_enhance: true,
    };
    let state = State {
        community,
        policy_revision: 1,
        version: 1,
        updated_at: 90,
        phase: Phase::Normal,
    };
    (config, context, state)
}

fn fact(c: Config, kind: Kind, id: u64, user_id: u64) -> Fact {
    Fact {
        community: c.community,
        policy_revision: c.policy_revision,
        kind,
        id,
        user_id,
        at: 99,
    }
}

fn joins(c: Config) -> Vec<Fact> {
    (1..=3).map(|id| fact(c, Kind::Join, id, id)).collect()
}

fn strong(c: Config) -> Vec<Fact> {
    let mut facts = joins(c);
    facts.extend([
        fact(c, Kind::ConfirmedViolation, 4, 1),
        fact(c, Kind::ConfirmedViolation, 5, 2),
        fact(c, Kind::Campaign, 6, 0),
        fact(c, Kind::Campaign, 7, 0),
    ]);
    facts
}

fn window<'a>(c: Config, now: u64, facts: &'a [Fact]) -> Window<'a> {
    Window {
        start: now - c.window,
        end: now,
        complete: true,
        facts,
        baseline: Some(Baseline {
            community: c.community,
            policy_revision: c.policy_revision,
            window: c.window,
            end: 80,
            expected_joins: 1,
            expected_requests: 1,
            comparable: true,
        }),
    }
}

fn step(c: Config, ctx: Context, s: State, facts: &[Fact]) -> Evaluation {
    evaluate(c, ctx, s, window(c, ctx.now, facts))
}

fn next(result: Evaluation) -> Result<State, Problem> {
    result.next.ok_or(Problem::State)
}

#[test]
fn popular_book_launch_only_alerts_once() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let facts = joins(c);
    let first = step(c, ctx, s, &facts);
    assert_eq!(first.status, Status::Alert);
    assert!(first.counts.abnormal && !first.counts.corroborated);
    assert!(first.notify);
    let s = next(first)?;
    ctx.now = 105;
    let again = step(c, ctx, s, &facts);
    assert_eq!(again.next, None);
    assert!(!again.notify);
    Ok(())
}

#[test]
fn requests_are_not_joins_and_repeated_delivery_is_not_new_episode() {
    let (c, ctx, s) = fixture();
    let f = fact(c, Kind::Request, 1, 10);
    let facts = [
        f,
        f,
        fact(c, Kind::Request, 2, 20),
        fact(c, Kind::Request, 3, 30),
        fact(c, Kind::Join, 1, 10),
        fact(c, Kind::Other, 4, 20),
    ];
    let r = step(c, ctx, s, &facts);
    assert_eq!(
        (r.counts.requests, r.counts.joins, r.counts.violating_users),
        (3, 1, 0)
    );
    assert_eq!(r.status, Status::Alert);
    assert!(!r.counts.corroborated);
}

#[test]
fn same_user_multiple_violations_do_not_corroborate() {
    let (c, ctx, s) = fixture();
    let mut facts = strong(c);
    facts[4].user_id = 1;
    let r = step(c, ctx, s, &facts);
    assert_eq!(r.counts.violating_users, 1);
    assert_eq!(r.status, Status::Alert);
}

#[test]
fn strong_evidence_requires_two_overlapping_observations_and_has_hard_ttl() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let facts = strong(c);
    let first = step(c, ctx, s, &facts);
    assert_eq!(first.status, Status::StrongEvidence);
    let s = next(first)?;
    assert!(matches!(s.phase, Phase::Suspected { until: 130, .. }));
    ctx.now = 103;
    assert_eq!(step(c, ctx, s, &facts).next, None);
    ctx.now = 104;
    let result = step(c, ctx, s, &facts);
    assert!(!result.notify);
    let enhanced = next(result)?;
    assert_eq!(
        enhanced.phase,
        Phase::Enhanced {
            incident: 2,
            until: 130
        }
    );
    ctx.now = 105;
    assert_eq!(step(c, ctx, enhanced, &facts).next, None);
    ctx.now = 130;
    let recovery = next(step(c, ctx, enhanced, &[]))?;
    assert_eq!(
        recovery.phase,
        Phase::Recovery {
            incident: 2,
            until: 140
        }
    );
    ctx.now = 140;
    assert_eq!(next(step(c, ctx, recovery, &[]))?.phase, Phase::Normal);
    Ok(())
}

#[test]
fn weak_alert_age_does_not_count_as_strong_confirmation() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let s = next(step(c, ctx, s, &joins(c)))?;
    ctx.now = 105;
    let facts = strong(c);
    let s = next(step(c, ctx, s, &facts))?;
    assert!(matches!(
        s.phase,
        Phase::Suspected {
            strong_since: Some(105),
            ..
        }
    ));
    ctx.now = 106;
    assert_eq!(step(c, ctx, s, &facts).next, None);
    ctx.now = 107;
    let weak = step(c, ctx, s, &joins(c));
    let s = next(weak)?;
    assert!(!weak.notify);
    assert!(matches!(
        s.phase,
        Phase::Suspected {
            strong_since: None,
            ..
        }
    ));
    Ok(())
}

#[test]
fn missing_or_noncomparable_baseline_cannot_strengthen() {
    let (c, ctx, s) = fixture();
    let facts = strong(c);
    let mut w = window(c, ctx.now, &facts);
    w.baseline = None;
    assert_eq!(evaluate(c, ctx, s, w).status, Status::Alert);
    let mut w = window(c, ctx.now, &facts);
    w.baseline = w.baseline.map(|b| Baseline {
        comparable: false,
        ..b
    });
    assert_eq!(evaluate(c, ctx, s, w).status, Status::Alert);
}

#[test]
fn disabled_and_observe_review_modes_never_automatically_enhance() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let facts = strong(c);
    for mode in [Mode::Observe, Mode::Review] {
        ctx.now = 100;
        ctx.policy.modes.raid = mode;
        let suspected = next(step(c, ctx, s, &facts))?;
        ctx.now = 105;
        assert_eq!(step(c, ctx, suspected, &facts).next, None);
    }
    ctx.policy.modes.raid = Mode::Off;
    assert_eq!(step(c, ctx, s, &facts).status, Status::Disabled);
    Ok(())
}

#[test]
fn missing_permissions_and_policy_change_stop_enhancement() -> Result<(), Problem> {
    let (mut c, mut ctx, s) = fixture();
    let facts = strong(c);
    let s = next(step(c, ctx, s, &facts))?;
    ctx.now = 104;
    ctx.can_enhance = false;
    assert_eq!(step(c, ctx, s, &facts).next, None);
    ctx.can_enhance = true;
    let enhanced = next(step(c, ctx, s, &facts))?;
    ctx.now = 105;
    ctx.can_enhance = false;
    assert!(matches!(
        next(step(c, ctx, enhanced, &facts))?.phase,
        Phase::Recovery { .. }
    ));
    ctx.can_enhance = true;
    c.policy_revision = 2;
    ctx.policy.revision = 2;
    let changed = next(step(c, ctx, enhanced, &[]))?;
    assert_eq!(changed.policy_revision, 2);
    assert!(matches!(changed.phase, Phase::Recovery { .. }));
    Ok(())
}

#[test]
fn incomplete_window_resets_suspicion_or_enhancement() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let facts = strong(c);
    let s = next(step(c, ctx, s, &facts))?;
    ctx.now = 104;
    let enhanced = next(step(c, ctx, s, &facts))?;
    ctx.now = 105;
    let mut w = window(c, ctx.now, &facts);
    w.complete = false;
    for state in [s, enhanced] {
        let result = evaluate(c, ctx, state, w);
        assert_eq!(result.status, Status::Unavailable(Problem::Coverage));
        assert!(matches!(next(result)?.phase, Phase::Recovery { .. }));
    }
    Ok(())
}

#[test]
fn malformed_foreign_conflicting_and_oversized_facts_fail_closed() {
    let (c, ctx, s) = fixture();
    let f = fact(c, Kind::Join, 1, 1);
    for (facts, problem) in [
        (vec![f, Fact { user_id: 2, ..f }], Problem::Conflict),
        (
            vec![Fact {
                community: Community {
                    chat_id: -200,
                    ..c.community
                },
                ..f
            }],
            Problem::Scope,
        ),
        (
            vec![Fact {
                policy_revision: 2,
                ..f
            }],
            Problem::Scope,
        ),
        (vec![Fact { at: 80, ..f }], Problem::Coverage),
        (vec![Fact { at: 101, ..f }], Problem::Coverage),
        (vec![Fact { user_id: 0, ..f }], Problem::Coverage),
        (vec![f; MAX_FACTS + 1], Problem::Capacity),
    ] {
        let result = step(c, ctx, s, &facts);
        assert_eq!(result.status, Status::Unavailable(problem));
        assert_eq!(result.next, None);
        assert!(!result.notify);
    }
}

fn manual_command(
    c: Config,
    ctx: Context,
    s: State,
    role: Role,
    command: Manual,
) -> Result<State, Problem> {
    let current = Current {
        community: c.community,
        policy_revision: c.policy_revision,
        grant_revision: 1,
        now: ctx.now,
        connected: true,
        enabled: true,
    };
    let request = AccessRequest {
        community: c.community,
        actor: Subject::User(42),
        policy_revision: c.policy_revision,
        grant_revision: 1,
        capability: Capability::Configure,
    };
    let grant = Grant {
        community: c.community,
        actor: request.actor,
        policy_revision: c.policy_revision,
        grant_revision: 1,
        observed_at: ctx.now,
        valid_until: ctx.now + 1,
        role,
        capabilities: &[Capability::Configure],
        telegram_status: TelegramStatus::Administrator,
        rights: Rights::default(),
    };
    manual(c, ctx, s, current, request, grant, command)
}

#[test]
fn manual_pause_and_enhancement_are_owner_only_and_expire() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let command = Manual::Enhance { until: 115 };
    assert_eq!(
        manual_command(c, ctx, s, Role::Configurator, command),
        Err(Problem::Authority)
    );
    assert_eq!(
        manual_command(c, ctx, s, Role::Owner, Manual::Pause { until: 131 }),
        Err(Problem::Clock)
    );
    let enhanced = manual_command(c, ctx, s, Role::Owner, command)?;
    assert_eq!(
        enhanced.phase,
        Phase::ManualEnhanced {
            incident: 2,
            until: 115
        }
    );
    let pause = manual_command(c, ctx, enhanced, Role::Owner, Manual::Pause { until: 110 })?;
    assert_eq!(
        pause.phase,
        Phase::ManualPause {
            incident: 2,
            until: 110
        }
    );
    assert_eq!(step(c, ctx, pause, &strong(c)).next, None);
    ctx.now = 110;
    assert!(matches!(
        next(step(c, ctx, pause, &[]))?.phase,
        Phase::Recovery { .. }
    ));
    Ok(())
}

#[test]
fn manual_end_and_restart_do_not_reissue_previous_incident() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let facts = strong(c);
    let proposal = step(c, ctx, s, &facts);
    assert_eq!(proposal, step(c, ctx, s, &facts));
    let stored = next(proposal)?;
    assert!(!step(c, ctx, stored, &facts).notify);
    let recovered = manual_command(c, ctx, stored, Role::Owner, Manual::End)?;
    assert_eq!(
        recovered.phase,
        Phase::Recovery {
            incident: 2,
            until: 110
        }
    );
    ctx.now = 105;
    assert_eq!(step(c, ctx, recovered, &facts).next, None);
    ctx.now = 110;
    let normal = next(step(c, ctx, recovered, &facts))?;
    ctx.now = 111;
    let new = step(c, ctx, normal, &facts);
    assert!(new.notify);
    assert!(matches!(
        next(new)?.phase,
        Phase::Suspected { incident: 5, .. }
    ));
    Ok(())
}

#[test]
fn invalid_clock_scope_and_state_never_propose_changes() {
    let (c, mut ctx, mut s) = fixture();
    ctx.now = 89;
    assert_eq!(
        step(c, ctx, s, &[]).status,
        Status::Unavailable(Problem::Clock)
    );
    ctx.now = 100;
    s.community.chat_id = -101;
    assert_eq!(
        step(c, ctx, s, &[]).status,
        Status::Unavailable(Problem::Scope)
    );
    s.community = c.community;
    s.version = u64::MAX;
    assert_eq!(
        step(c, ctx, s, &[]).status,
        Status::Unavailable(Problem::State)
    );
}

#[test]
fn reconnect_and_rights_revocation_do_not_reactivate_stored_phase() -> Result<(), Problem> {
    let (c, mut ctx, s) = fixture();
    let active = manual_command(c, ctx, s, Role::Owner, Manual::Enhance { until: 120 })?;
    ctx.connected = false;
    let recovery = next(step(c, ctx, active, &[]))?;
    assert!(matches!(recovery.phase, Phase::Recovery { .. }));
    ctx.connected = true;
    ctx.now = 101;
    assert_eq!(step(c, ctx, recovery, &strong(c)).next, None);
    Ok(())
}
