use super::*;
use crate::guard::policy::Current;
use crate::guard::{Evidence, Finding, Reason};
use panda_core::{Profile, Scope};

fn limits() -> Limits {
    Limits {
        communities: 4,
        events_per_community: 64,
        album_members: 4,
    }
}

fn windows() -> Windows {
    Windows {
        burst: Window {
            seconds: 5,
            max_events: 2,
        },
        sustained: Window {
            seconds: 20,
            max_events: 4,
        },
    }
}

fn config() -> Config {
    Config {
        community: Community {
            scope: Scope {
                profile: Profile::Promo,
                environment: Environment::Test,
            },
            chat_id: -100,
        },
        policy_revision: 1,
        mode: Mode::Review,
        categories: Categories {
            publications: Some(windows()),
            edits: Some(windows()),
            commands: Some(windows()),
            callbacks: Some(windows()),
        },
        max_lateness: 3,
    }
}

fn context(config: Config, now: u64) -> Context {
    Context {
        current: Current {
            community: config.community,
            policy_revision: config.policy_revision,
            grant_revision: 1,
            now,
            connected: true,
            enabled: true,
        },
        eligibility: Eligibility::Eligible,
        list: ListResult::NoMatch,
        continuous: true,
    }
}

fn event(config: Config, id: i64, at: u64) -> Event {
    Event {
        community: config.community,
        policy_revision: config.policy_revision,
        sender: Sender::User(42),
        activity: Activity::Post { message_id: id },
        at,
    }
}

fn post(tracker: &mut FloodTracker, cfg: Config, id: i64, at: u64) -> Outcome {
    tracker.observe(cfg, event(cfg, id, at), context(cfg, at))
}

fn counted(outcome: Outcome) -> Result<Counts, Problem> {
    match outcome {
        Outcome::Counted(counts) => Ok(counts),
        _ => Err(Problem::Uncertain),
    }
}

#[test]
fn burst_and_sustained_windows_are_independent() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    assert_eq!(post(&mut t, c, 1, 100), Outcome::WarmingUp);
    let first = counted(post(&mut t, c, 2, 120))?;
    assert_eq!((first.burst, first.sustained), (1, 1));
    let second = counted(post(&mut t, c, 3, 121))?;
    assert!(!second.burst_exceeded);
    let third = post(&mut t, c, 4, 122);
    assert_eq!(
        third.finding(),
        Some(Finding {
            reason: Reason::RateExceeded,
            evidence: Evidence::Heuristic,
        })
    );
    let third = counted(third)?;
    assert!(third.burst_exceeded);
    assert!(!third.sustained_exceeded);
    let fourth = counted(post(&mut t, c, 5, 127))?;
    assert_eq!((fourth.burst, fourth.sustained), (1, 4));
    let fifth = counted(post(&mut t, c, 6, 133))?;
    assert_eq!((fifth.burst, fifth.sustained), (1, 5));
    assert!(!fifth.burst_exceeded);
    assert!(fifth.sustained_exceeded);
    Ok(())
}

#[test]
fn replay_edit_command_and_callback_use_distinct_identities() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    let e = event(c, 2, 120);
    assert_eq!(counted(t.observe(c, e, context(c, 120)))?.burst, 1);
    assert_eq!(t.observe(c, e, context(c, 121)), Outcome::Duplicate);
    for (activity, category) in [
        (
            Activity::Edit {
                message_id: 2,
                revision: 1,
            },
            Category::Edit,
        ),
        (Activity::Command { message_id: 3 }, Category::Command),
        (Activity::Callback { action_id: 2 }, Category::Callback),
    ] {
        let changed = Event {
            activity,
            at: 121,
            ..e
        };
        let counts = counted(t.observe(c, changed, context(c, 121)))?;
        assert_eq!((counts.category, counts.burst), (category, 1));
        assert_eq!(t.observe(c, changed, context(c, 121)), Outcome::Duplicate);
    }
    assert_eq!(counted(post(&mut t, c, 4, 122))?.burst, 2);
    Ok(())
}

#[test]
fn albums_are_one_publication_and_bound_member_count() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(Limits {
        album_members: 2,
        ..limits()
    })?;
    post(&mut t, c, 1, 100);
    let first = Event {
        activity: Activity::AlbumItem {
            message_id: 2,
            album_id: 9,
        },
        ..event(c, 2, 120)
    };
    assert_eq!(counted(t.observe(c, first, context(c, 120)))?.burst, 1);
    let second = Event {
        activity: Activity::AlbumItem {
            message_id: 3,
            album_id: 9,
        },
        ..first
    };
    assert_eq!(t.observe(c, second, context(c, 120)), Outcome::AlbumMember);
    assert_eq!(t.observe(c, second, context(c, 121)), Outcome::Duplicate);
    assert_eq!(counted(post(&mut t, c, 4, 121))?.burst, 2);
    let third = Event {
        activity: Activity::AlbumItem {
            message_id: 5,
            album_id: 9,
        },
        at: 122,
        ..first
    };
    assert_eq!(
        t.observe(c, third, context(c, 122)),
        Outcome::Unavailable(Problem::Capacity)
    );
    assert_eq!(post(&mut t, c, 6, 123), Outcome::WarmingUp);
    Ok(())
}

#[test]
fn chats_environments_and_actor_kinds_are_independent() -> Result<(), Problem> {
    let c = config();
    let mut other = c;
    other.community.chat_id = -101;
    let mut production = c;
    production.community.scope.environment = Environment::Production;
    let mut t = FloodTracker::new(limits())?;
    for cfg in [c, other, production] {
        assert_eq!(post(&mut t, cfg, 1, 100), Outcome::WarmingUp);
    }
    for cfg in [c, other, production] {
        assert_eq!(counted(post(&mut t, cfg, 2, 120))?.burst, 1);
    }
    for (id, sender) in [(3, Sender::User(43)), (4, Sender::Chat(-42))] {
        let e = Event {
            sender,
            ..event(c, id, 121)
        };
        assert_eq!(counted(t.observe(c, e, context(c, 121)))?.burst, 1);
    }
    assert_eq!(counted(post(&mut t, c, 5, 122))?.burst, 2);
    Ok(())
}

#[test]
fn late_events_do_not_turn_backlog_into_live_flood() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    post(&mut t, c, 2, 120);
    let late = t.observe(c, event(c, 3, 90), context(c, 121));
    assert_eq!(late, Outcome::Late);
    assert_eq!(late.finding(), None);
    let delayed = t.observe(c, event(c, 4, 120), context(c, 122));
    assert_eq!(counted(delayed)?.burst, 2);
    let recent_gap = t.observe(c, event(c, 5, 119), context(c, 123));
    assert_eq!(recent_gap, Outcome::Late);
    assert_eq!(post(&mut t, c, 6, 124), Outcome::WarmingUp);
    Ok(())
}

#[test]
fn event_time_windows_exclude_already_seen_later_events() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    post(&mut t, c, 2, 120);
    post(&mut t, c, 3, 122);
    let delayed = t.observe(c, event(c, 4, 121), context(c, 123));
    assert_eq!(counted(delayed)?.burst, 2);
    assert_eq!(counted(post(&mut t, c, 5, 124))?.burst, 4);
    Ok(())
}

#[test]
fn disabled_exempt_and_unverified_sources_cannot_produce_a_signal() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    let e = event(c, 1, 100);
    let mut ctx = context(c, 100);
    ctx.eligibility = Eligibility::Exempt;
    assert_eq!(t.observe(c, e, ctx), Outcome::Ignored);
    ctx.eligibility = Eligibility::Eligible;
    ctx.list = ListResult::Exempt;
    assert_eq!(t.observe(c, e, ctx), Outcome::Ignored);
    ctx.list = ListResult::NoMatch;
    let bot = Event {
        sender: Sender::Bot(7),
        ..e
    };
    assert_eq!(t.observe(c, bot, ctx), Outcome::Ignored);
    let service = Event {
        activity: Activity::Service,
        ..e
    };
    assert_eq!(t.observe(c, service, ctx), Outcome::Ignored);
    let unknown = Event {
        sender: Sender::Unknown,
        ..e
    };
    assert_eq!(
        t.observe(c, unknown, ctx),
        Outcome::Unavailable(Problem::Uncertain)
    );
    ctx.current.enabled = false;
    assert_eq!(t.observe(c, e, ctx), Outcome::Ignored);
    assert_eq!(t.event_count(), 0);
    Ok(())
}

#[test]
fn config_and_scope_conflicts_fail_closed() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    let mut wrong = context(c, 101);
    wrong.current.community.chat_id = -999;
    assert_eq!(
        t.observe(c, event(c, 2, 101), wrong),
        Outcome::Unavailable(Problem::Scope)
    );
    let mut changed = c;
    changed.max_lateness = 2;
    assert_eq!(
        post(&mut t, changed, 2, 101),
        Outcome::Unavailable(Problem::PolicyConflict)
    );
    changed.policy_revision = 2;
    assert_eq!(post(&mut t, changed, 2, 102), Outcome::WarmingUp);
    assert_eq!(
        post(&mut t, c, 3, 103),
        Outcome::Unavailable(Problem::PolicyConflict)
    );
    assert_eq!(
        post(&mut t, changed, 3, 101),
        Outcome::Unavailable(Problem::Clock)
    );
    Ok(())
}

#[test]
fn coverage_gap_reconnect_and_restart_require_new_warmup() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    post(&mut t, c, 2, 120);
    let mut ctx = context(c, 121);
    ctx.continuous = false;
    assert_eq!(
        t.observe(c, event(c, 3, 121), ctx),
        Outcome::Unavailable(Problem::CoverageGap)
    );
    assert_eq!(post(&mut t, c, 4, 122), Outcome::WarmingUp);
    assert_eq!(counted(post(&mut t, c, 5, 142))?.burst, 1);
    let mut ctx = context(c, 143);
    ctx.current.connected = false;
    assert_eq!(
        t.observe(c, event(c, 6, 143), ctx),
        Outcome::Unavailable(Problem::Scope)
    );
    assert_eq!(post(&mut t, c, 7, 144), Outcome::WarmingUp);
    let mut fresh = FloodTracker::new(limits())?;
    assert_eq!(post(&mut fresh, c, 7, 144), Outcome::WarmingUp);
    Ok(())
}

#[test]
fn conflicting_message_identity_never_counts_twice() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    post(&mut t, c, 1, 100);
    post(&mut t, c, 2, 120);
    let changed = Event {
        activity: Activity::Command { message_id: 2 },
        ..event(c, 2, 120)
    };
    assert_eq!(
        t.observe(c, changed, context(c, 121)),
        Outcome::Unavailable(Problem::ConflictingEvent)
    );
    assert_eq!(post(&mut t, c, 3, 122), Outcome::WarmingUp);
    Ok(())
}

#[test]
fn capacity_failure_is_local_and_idle_cleanup_releases_slots() -> Result<(), Problem> {
    let c = config();
    let mut other = c;
    other.community.chat_id = -101;
    let mut t = FloodTracker::new(Limits {
        communities: 2,
        events_per_community: 5,
        ..limits()
    })?;
    post(&mut t, c, 1, 100);
    post(&mut t, other, 1, 100);
    for id in 2..=5 {
        post(&mut t, c, id, 120);
    }
    assert_eq!(
        post(&mut t, c, 6, 121),
        Outcome::Unavailable(Problem::Capacity)
    );
    assert_eq!(counted(post(&mut t, other, 2, 121))?.burst, 1);
    let mut third = c;
    third.community.chat_id = -102;
    assert_eq!(
        post(&mut t, third, 1, 122),
        Outcome::Unavailable(Problem::Capacity)
    );
    assert_eq!(t.maintain(150), Ok(()));
    assert_eq!((t.community_count(), t.event_count()), (0, 0));
    assert_eq!(post(&mut t, third, 2, 150), Outcome::WarmingUp);
    Ok(())
}

#[test]
fn indexed_counts_match_reference_sequence() -> Result<(), Problem> {
    let c = config();
    let mut t = FloodTracker::new(limits())?;
    let mut reference = vec![];
    for id in 1..=200 {
        let at = 100 + id as u64;
        let result = post(&mut t, c, id, at);
        reference.push(at);
        if at < 121 {
            assert_eq!(result, Outcome::WarmingUp);
            continue;
        }
        let counts = counted(result)?;
        let short = reference.iter().filter(|&&s| s > at - 5).count();
        let long = reference.iter().filter(|&&s| s > at - 20).count();
        assert_eq!((counts.burst, counts.sustained), (short, long));
        assert!(t.event_count() <= 23);
    }
    Ok(())
}

#[test]
fn invalid_limits_and_unreachable_thresholds_are_rejected() -> Result<(), Problem> {
    assert!(matches!(
        FloodTracker::new(Limits {
            communities: 256,
            events_per_community: 4096,
            album_members: 4,
        }),
        Err(Problem::InvalidConfig)
    ));
    let mut t = FloodTracker::new(limits())?;
    let mut c = config();
    c.categories.publications = Some(Windows {
        sustained: Window {
            seconds: 20,
            max_events: 64,
        },
        ..windows()
    });
    assert_eq!(
        post(&mut t, c, 1, 100),
        Outcome::Unavailable(Problem::InvalidConfig)
    );
    Ok(())
}
