use super::*;
use crate::guard::policy::Community;
use crate::guard::{decide, Disposition, Evidence, MessageKey, Modes, ObservationKey, Reason};
use panda_core::{Environment, Profile, Scope};

const TEXT: &str = "A new translation of a long novel is available today.";

fn limits() -> Limits {
    Limits {
        communities: 4,
        records_per_chat: 32,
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
        window_seconds: 20,
        max_lateness: 3,
        min_chars: 8,
        campaign_min_chars: 24,
        repeat_threshold: 3,
        campaign_threshold: 3,
    }
}

#[derive(Clone, Copy)]
struct Input<'a> {
    id: i64,
    sender: Sender,
    published: u64,
    revision: u64,
    revised: u64,
    now: u64,
    kind: MessageKind,
    album: Option<u64>,
    edit: bool,
    content: Content<'a>,
    list: ListResult,
    approved: bool,
    continuous: bool,
    actor_status: ActorStatus,
    coverage: Coverage,
    mode: Mode,
}

fn input(id: i64, sender: Sender, at: u64, text: &str) -> Input<'_> {
    Input {
        id,
        sender,
        published: at,
        revision: 1,
        revised: at,
        now: at,
        kind: MessageKind::Text,
        album: None,
        edit: false,
        content: Content::Original { text, targets: &[] },
        list: ListResult::NoMatch,
        approved: false,
        continuous: true,
        actor_status: ActorStatus::VerifiedRegularUser,
        coverage: Coverage::Complete,
        mode: Mode::Automatic,
    }
}

fn observe(t: &mut RepeatTracker, c: Config, i: Input<'_>) -> Outcome {
    let o = Observation {
        key: ObservationKey {
            message: MessageKey {
                scope: c.community.scope,
                chat_id: c.community.chat_id,
                message_id: i.id,
            },
            update_id: i.now,
            revision: i.revision,
        },
        sender: i.sender,
        kind: i.kind,
        coverage: i.coverage,
    };
    let p = Policy {
        scope: c.community.scope,
        chat_id: c.community.chat_id,
        revision: c.policy_revision,
        enabled: true,
        modes: Modes {
            repetition: i.mode,
            ..Modes::default()
        },
    };
    let a = AuthoritySnapshot {
        observation: o.key,
        policy_revision: p.revision,
        community_verified: true,
        actor_status: i.actor_status,
        can_delete: true,
        within_delete_window: true,
    };
    let f = Facts {
        observation: o.key,
        policy_revision: p.revision,
        published_at: i.published,
        revision_at: i.revised,
        now: i.now,
        is_edit: i.edit,
        album_id: i.album,
        content: i.content,
        list: i.list,
        approved_publication: i.approved,
        continuous: i.continuous,
    };
    let outcome = t.observe(c, o, p, a, f);
    if let Some(finding) = outcome.finding() {
        let signal = crate::guard::Signal {
            observation: o.key,
            policy_revision: p.revision,
            finding,
        };
        let decision = decide(o, p, a, &[signal]);
        assert_ne!(decision.disposition, Disposition::DeleteCandidate);
    }
    outcome
}

fn start(t: &mut RepeatTracker, c: Config) {
    let i = input(1, Sender::User(42), 100, "OK");
    assert_eq!(observe(t, c, i), Outcome::Ignored);
}

fn counts(outcome: Outcome) -> Result<Counts, Problem> {
    match outcome {
        Outcome::Counted(c) => Ok(c),
        _ => Err(Problem::Coverage),
    }
}

#[test]
fn three_distinct_messages_not_one_replayed_event() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    assert_eq!(counts(observe(&mut t, c, i))?.same_actor, 1);
    assert_eq!(
        observe(&mut t, c, Input { now: 121, ..i }),
        Outcome::Duplicate
    );
    let second = observe(&mut t, c, input(3, i.sender, 121, TEXT));
    assert_eq!(counts(second)?.same_actor, 2);
    assert_eq!(second.finding(), None);
    let third = observe(&mut t, c, input(4, i.sender, 122, TEXT));
    assert_eq!(counts(third)?.same_actor, 3);
    assert_eq!(
        third.finding().map(|f| (f.reason, f.evidence)),
        Some((Reason::RepeatedContent, Evidence::Heuristic))
    );
    Ok(())
}

#[test]
fn edit_replaces_old_fingerprint_without_new_publication() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let original = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, original);
    observe(&mut t, c, input(3, original.sender, 121, TEXT));
    let changed = Input {
        revision: 2,
        revised: 122,
        now: 122,
        kind: MessageKind::EditedText,
        edit: true,
        content: Content::Original {
            text: "A substantially different book description.",
            targets: &[],
        },
        ..original
    };
    assert_eq!(counts(observe(&mut t, c, changed))?.same_actor, 1);
    assert_eq!(t.record_count(), 3); // The edit replaces a record.
    assert_eq!(
        observe(
            &mut t,
            c,
            Input {
                now: 123,
                ..original
            }
        ),
        Outcome::Stale
    );
    assert_eq!(
        counts(observe(&mut t, c, input(4, original.sender, 123, TEXT)))?.same_actor,
        2
    );
    // The warmup record at t=100 expires at t=123 (retention=23).
    assert_eq!(t.record_count(), 3);
    Ok(())
}

#[test]
fn edit_to_excluded_content_removes_old_match() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let original = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, original);
    let edit = Input {
        revision: 2,
        revised: 121,
        now: 121,
        kind: MessageKind::EditedText,
        edit: true,
        content: Content::Excluded,
        ..original
    };
    assert_eq!(observe(&mut t, c, edit), Outcome::Ignored);
    assert_eq!(
        counts(observe(&mut t, c, input(3, original.sender, 122, TEXT)))?.same_actor,
        1
    );
    Ok(())
}

#[test]
fn exact_normalization_preserves_case_punctuation_and_unicode() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let sender = Sender::User(42);
    observe(&mut t, c, input(2, sender, 120, "Книга уже вышла!"));
    let same = observe(&mut t, c, input(3, sender, 121, "  Книга\n уже вышла! "));
    assert_eq!(counts(same)?.same_actor, 2);
    for (id, text) in [
        (4, "Книга уже вышла?"),
        (5, "книга уже вышла!"),
        (6, "Книга уже вышла！"),
        (7, "Книга уже вышла!\u{200D}"),
    ] {
        assert_eq!(
            counts(observe(&mut t, c, input(id, sender, 122, text)))?.same_actor,
            1
        );
    }
    Ok(())
}

#[test]
fn same_display_text_with_different_link_targets_is_not_exact_repeat() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    let a = ["https://book.example/chapter/1"];
    let b = ["https://book.example/chapter/2"];
    let first = Input {
        content: Content::Original {
            text: TEXT,
            targets: &a,
        },
        ..i
    };
    observe(&mut t, c, first);
    let second = Input {
        id: 3,
        content: Content::Original {
            text: TEXT,
            targets: &b,
        },
        ..first
    };
    assert_eq!(counts(observe(&mut t, c, second))?.same_actor, 1);
    let third = Input { id: 4, ..first };
    assert_eq!(counts(observe(&mut t, c, third))?.same_actor, 2);
    Ok(())
}

#[test]
fn campaign_is_distinct_users_not_an_individual_spam_verdict() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    for (id, actor) in [(2, 1), (3, 1), (4, 2)] {
        let result = observe(&mut t, c, input(id, Sender::User(actor), 120, TEXT));
        assert!(!counts(result)?.campaign_hint);
    }
    let wave = observe(&mut t, c, input(5, Sender::User(3), 121, TEXT));
    let value = counts(wave)?;
    assert_eq!((value.same_actor, value.distinct_users), (1, 3));
    assert!(value.campaign_hint);
    assert_eq!(wave.finding(), None);
    let channel = observe(&mut t, c, input(6, Sender::Chat(-3), 122, TEXT));
    assert!(!counts(channel)?.campaign_hint);
    assert_eq!(counts(channel)?.same_actor, 1);
    Ok(())
}

#[test]
fn short_replies_quotes_cards_and_exempt_users_are_not_counted() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, "Спасибо");
    assert_eq!(observe(&mut t, c, i), Outcome::Ignored);
    let i = input(3, i.sender, 121, TEXT);
    for v in [
        Input {
            approved: true,
            ..i
        },
        Input {
            id: 4,
            list: ListResult::Exempt,
            ..i
        },
        Input {
            id: 5,
            kind: MessageKind::Forwarded,
            ..i
        },
        Input {
            id: 6,
            content: Content::Excluded,
            ..i
        },
        Input {
            id: 7,
            actor_status: ActorStatus::Exempt,
            ..i
        },
        Input {
            id: 8,
            sender: Sender::Bot(5),
            ..i
        },
    ] {
        assert_eq!(observe(&mut t, c, v), Outcome::Ignored);
    }
    assert_eq!(
        counts(observe(&mut t, c, input(9, i.sender, 122, TEXT)))?.same_actor,
        1
    );
    Ok(())
}

#[test]
fn canonical_album_counts_once_and_conflicting_representative_resets() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let album = Input {
        kind: MessageKind::Album,
        album: Some(12),
        ..input(2, Sender::User(42), 120, TEXT)
    };
    assert_eq!(counts(observe(&mut t, c, album))?.same_actor, 1);
    assert_eq!(observe(&mut t, c, album), Outcome::Duplicate);
    let conflicting = Input { id: 3, ..album };
    assert_eq!(
        observe(&mut t, c, conflicting),
        Outcome::Unavailable(Problem::Conflict)
    );
    assert_eq!(t.record_count(), 0);
    Ok(())
}

#[test]
fn chat_and_environment_isolation_including_equal_message_ids() -> Result<(), Problem> {
    let c = config();
    let mut other = c;
    other.community.chat_id = -101;
    let mut prod = c;
    prod.community.scope.environment = Environment::Production;
    let mut t = RepeatTracker::new(limits())?;
    for cfg in [c, other, prod] {
        start(&mut t, cfg);
    }
    for cfg in [c, other, prod] {
        assert_eq!(
            counts(observe(&mut t, cfg, input(2, Sender::User(42), 120, TEXT)))?.same_actor,
            1
        );
    }
    assert_eq!(
        counts(observe(&mut t, c, input(3, Sender::User(42), 121, TEXT)))?.same_actor,
        2
    );
    Ok(())
}

#[test]
fn expiry_is_based_on_original_publication_not_edit_or_replay() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, i);
    let edit = Input {
        revision: 2,
        revised: 139,
        now: 139,
        kind: MessageKind::EditedText,
        edit: true,
        ..i
    };
    assert_eq!(counts(observe(&mut t, c, edit))?.same_actor, 1);
    assert_eq!(
        counts(observe(&mut t, c, input(3, i.sender, 140, TEXT)))?.same_actor,
        1
    );
    assert_eq!(t.maintain(163), Ok(()));
    assert_eq!((t.record_count(), t.community_count()), (0, 0));
    Ok(())
}

#[test]
fn missing_coverage_restart_and_policy_change_require_warmup() -> Result<(), Problem> {
    let mut c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, i);
    assert_eq!(
        observe(
            &mut t,
            c,
            Input {
                id: 3,
                continuous: false,
                ..i
            }
        ),
        Outcome::Unavailable(Problem::Coverage)
    );
    assert_eq!(observe(&mut t, c, i), Outcome::WarmingUp);
    t.invalidate(c.community);
    assert_eq!(observe(&mut t, c, i), Outcome::WarmingUp);
    let mut fresh = RepeatTracker::new(limits())?;
    assert_eq!(observe(&mut fresh, c, i), Outcome::WarmingUp);
    c.policy_revision = 2;
    assert_eq!(
        observe(&mut t, c, input(4, i.sender, 121, TEXT)),
        Outcome::WarmingUp
    );
    let mut stale = c;
    stale.policy_revision = 1;
    assert_eq!(
        observe(&mut t, stale, input(5, i.sender, 122, TEXT)),
        Outcome::Unavailable(Problem::PolicyConflict)
    );
    Ok(())
}

#[test]
fn conflicting_replay_and_missing_edit_do_not_create_counts() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, i);
    let conflicting = Input {
        content: Content::Original {
            text: "Different long text",
            targets: &[],
        },
        ..i
    };
    assert_eq!(
        observe(&mut t, c, conflicting),
        Outcome::Unavailable(Problem::Conflict)
    );
    let missing = Input {
        revision: 2,
        revised: 121,
        now: 121,
        kind: MessageKind::EditedText,
        edit: true,
        ..i
    };
    assert_eq!(
        observe(&mut t, c, missing),
        Outcome::Unavailable(Problem::Coverage)
    );
    Ok(())
}

#[test]
fn bounded_lateness_never_counts_future_revisions() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let sender = Sender::User(42);
    observe(&mut t, c, input(2, sender, 120, TEXT));
    observe(&mut t, c, input(3, sender, 122, TEXT));
    let delayed = Input {
        now: 123,
        ..input(4, sender, 121, TEXT)
    };
    assert_eq!(counts(observe(&mut t, c, delayed))?.same_actor, 2);
    let late = Input {
        now: 126,
        ..input(5, sender, 120, TEXT)
    };
    assert_eq!(
        observe(&mut t, c, late),
        Outcome::Unavailable(Problem::Coverage)
    );
    assert_eq!(t.record_count(), 0);
    Ok(())
}

#[test]
fn disabled_and_unknown_inputs_do_not_leak_old_matches() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    let i = input(2, Sender::User(42), 120, TEXT);
    observe(&mut t, c, i);
    assert_eq!(
        observe(
            &mut t,
            c,
            Input {
                mode: Mode::Off,
                ..i
            }
        ),
        Outcome::Ignored
    );
    assert_eq!(t.record_count(), 0);
    assert_eq!(observe(&mut t, c, i), Outcome::WarmingUp);
    assert_eq!(
        observe(
            &mut t,
            c,
            Input {
                sender: Sender::Unknown,
                ..i
            }
        ),
        Outcome::Unavailable(Problem::Coverage)
    );
    assert_eq!(
        observe(
            &mut t,
            c,
            Input {
                coverage: Coverage::Partial,
                ..i
            }
        ),
        Outcome::Unavailable(Problem::Coverage)
    );
    Ok(())
}

#[test]
fn resource_overflow_is_local_and_idle_cleanup_releases_slots() -> Result<(), Problem> {
    let c = config();
    let mut other = c;
    other.community.chat_id = -101;
    let mut t = RepeatTracker::new(Limits {
        communities: 2,
        records_per_chat: 3,
    })?;
    start(&mut t, c);
    start(&mut t, other);
    for id in 2..=3 {
        observe(&mut t, c, input(id, Sender::User(42), 120, TEXT));
    }
    assert_eq!(
        observe(&mut t, c, input(4, Sender::User(42), 120, TEXT)),
        Outcome::Unavailable(Problem::Capacity)
    );
    assert_eq!(
        counts(observe(
            &mut t,
            other,
            input(2, Sender::User(42), 120, TEXT)
        ))?
        .same_actor,
        1
    );
    let mut third = c;
    third.community.chat_id = -102;
    assert_eq!(
        observe(&mut t, third, input(2, Sender::User(42), 121, TEXT)),
        Outcome::Unavailable(Problem::Capacity)
    );
    t.maintain(144)?;
    assert_eq!((t.record_count(), t.community_count()), (0, 0));
    Ok(())
}

#[test]
fn input_and_config_bounds_are_enforced() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    let text = "x".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(
        observe(&mut t, c, input(1, Sender::User(42), 100, &text)),
        Outcome::Unavailable(Problem::Capacity)
    );
    let mut invalid = c;
    invalid.repeat_threshold = 2;
    assert_eq!(
        observe(&mut t, invalid, input(1, Sender::User(42), 101, TEXT)),
        Outcome::Unavailable(Problem::InvalidConfig)
    );
    assert!(matches!(
        RepeatTracker::new(Limits {
            communities: 256,
            records_per_chat: 4096
        }),
        Err(Problem::InvalidConfig)
    ));
    Ok(())
}

#[test]
fn same_text_in_two_key_scopes_has_different_private_fingerprints() -> Result<(), Problem> {
    let first = fingerprint::Keys::new();
    let second = fingerprint::Keys::new();
    let a = first
        .fingerprint(TEXT, &[], 8)
        .map_err(|_| Problem::Capacity)?;
    let b = second
        .fingerprint(TEXT, &[], 8)
        .map_err(|_| Problem::Capacity)?;
    assert!(a.is_some() && b.is_some() && a != b);
    assert!(
        a == first
            .fingerprint(TEXT, &[], 8)
            .map_err(|_| Problem::Capacity)?
    );
    Ok(())
}

#[test]
fn indexed_window_matches_reference_for_repeated_publications() -> Result<(), Problem> {
    let c = config();
    let mut t = RepeatTracker::new(limits())?;
    start(&mut t, c);
    for id in 2..=180 {
        let at = 118 + id as u64;
        let result = observe(&mut t, c, input(id, Sender::User(42), at, TEXT));
        let expected = ((id - 1) as usize).min(c.window_seconds as usize);
        assert_eq!(counts(result)?.same_actor, expected);
        assert!(t.record_count() <= c.retention() as usize);
    }
    Ok(())
}
