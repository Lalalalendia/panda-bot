use panda_promo::{
    audience::{
        build_report, Access, Actor, Batch, Denial, Key, Membership, MembershipKind, Message,
        MessageKind, Period, RetentionFact, RetentionState, Snapshot, MAX_FACTS,
    },
    community::Scope,
    conversion_report::Coverage,
};

const DAY: u64 = 86400;
const NOW: u64 = 40 * DAY;

fn fixture() -> (Key, Access) {
    let key = Key {
        scope: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -100,
        },
        period: Period {
            from: DAY,
            until: 35 * DAY,
        },
        community_revision: 3,
        observation_epoch: 4,
        query_id: 5,
    };
    (
        key,
        Access {
            key,
            actor_id: 12,
            authorized: true,
            policy_approved: true,
            privacy_release: true,
            observed_at: NOW,
            valid_until: NOW + 100,
        },
    )
}

fn batch(key: Key) -> Batch<'static> {
    Batch {
        key,
        observed_at: NOW,
        valid_until: NOW + 100,
        membership_coverage: Coverage::Complete,
        message_coverage: Coverage::Complete,
        retention_coverage: Coverage::Complete,
        start: None,
        end: None,
        membership: &[],
        messages: &[],
        retention: &[],
    }
}

fn member(episode: u64, day: u64, kind: MembershipKind) -> Membership {
    Membership {
        episode,
        at: day * DAY,
        kind,
    }
}

fn message(id: u64, actor: Actor, hour: u8) -> Message {
    Message {
        id,
        actor,
        at: DAY + id,
        kind: MessageKind::Original,
        local_hour: hour,
    }
}

#[test]
fn snapshots_and_observed_membership_are_separate_and_replay_safe() -> Result<(), Denial> {
    let (key, access) = fixture();
    let join = member(1, 2, MembershipKind::Joined);
    let rows = [
        join,
        join,
        member(1, 3, MembershipKind::Left),
        member(2, 4, MembershipKind::Joined),
        member(3, 5, MembershipKind::Left),
    ];
    let value = build_report(
        key,
        access,
        &Batch {
            start: Some(Snapshot {
                at: key.period.from,
                members: 100,
            }),
            end: Some(Snapshot {
                at: key.period.until,
                members: 115,
            }),
            membership_coverage: Coverage::Partial,
            retention_coverage: Coverage::Partial,
            membership: &rows,
            ..batch(key)
        },
        NOW,
    )?;
    assert_eq!(value.net_change, Some(15));
    let flow = value.observed_flow.ok_or(Denial::Invalid)?;
    assert_eq!(flow.value.joins, 2);
    assert_eq!(flow.value.leaves, 2);
    assert_eq!(flow.coverage, Coverage::Partial);
    Ok(())
}

#[test]
fn unknown_coverage_does_not_become_zero() -> Result<(), Denial> {
    let (key, access) = fixture();
    let input = Batch {
        membership_coverage: Coverage::Unavailable,
        message_coverage: Coverage::Unavailable,
        retention_coverage: Coverage::Unavailable,
        ..batch(key)
    };
    let value = build_report(key, access, &input, NOW)?;
    assert_eq!(value.net_change, None);
    assert_eq!(value.observed_flow, None);
    assert_eq!(value.activity, None);
    assert_eq!(value.retention, None);
    let complete = build_report(key, access, &batch(key), NOW)?;
    assert_eq!(
        complete.observed_flow.ok_or(Denial::Invalid)?.value.joins,
        0
    );
    Ok(())
}

#[test]
fn unique_active_users_are_distinct_across_period_not_daily_sum() -> Result<(), Denial> {
    let (key, access) = fixture();
    let one = message(1, Actor::Human(5), 1);
    let rows = [
        one,
        one,
        Message {
            at: 20 * DAY,
            ..message(2, Actor::Human(5), 1)
        },
        message(3, Actor::Human(6), 23),
        message(4, Actor::Bot, 1),
        message(5, Actor::Anonymous, 1),
        message(6, Actor::Channel, 1),
        message(7, Actor::Service, 1),
        Message {
            kind: MessageKind::Edit(1),
            ..one
        },
    ];
    let value = build_report(
        key,
        access,
        &Batch {
            messages: &rows,
            ..batch(key)
        },
        NOW,
    )?;
    let activity = value.activity.ok_or(Denial::Invalid)?.value;
    assert_eq!(activity.distinct_active, 2);
    assert_eq!(activity.human_messages, 3);
    assert_eq!(activity.edits, 1);
    assert_eq!(activity.bot_messages, 1);
    assert_eq!(activity.anonymous_messages, 1);
    assert_eq!(activity.channel_messages, 1);
    assert_eq!(activity.service_messages, 1);
    assert_eq!(activity.human_messages_by_hour[1], 2);
    assert_eq!(activity.human_messages_by_hour[23], 1);
    Ok(())
}

#[test]
fn retention_only_uses_mature_observed_join_episodes() -> Result<(), Denial> {
    let (key, access) = fixture();
    let joins = [
        member(1, 2, MembershipKind::Joined),
        member(1, 3, MembershipKind::Left),
        member(2, 4, MembershipKind::Joined),
        member(3, 34, MembershipKind::Joined),
    ];
    let facts = [
        RetentionFact {
            episode: 1,
            days: 1,
            state: RetentionState::Departed,
        },
        RetentionFact {
            episode: 2,
            days: 1,
            state: RetentionState::Retained,
        },
        RetentionFact {
            episode: 1,
            days: 7,
            state: RetentionState::Departed,
        },
        RetentionFact {
            episode: 2,
            days: 30,
            state: RetentionState::Retained,
        },
    ];
    let value = build_report(
        key,
        access,
        &Batch {
            membership: &joins,
            retention: &facts,
            ..batch(key)
        },
        NOW,
    )?;
    let cohorts = value.retention.ok_or(Denial::Invalid)?.value;
    assert_eq!(cohorts[0].eligible(), 2);
    assert_eq!(cohorts[0].unknown, 1);
    assert_eq!(cohorts[0].retained, 1);
    assert_eq!(cohorts[1].immature, 1);
    assert_eq!(cohorts[1].unknown, 1);
    assert_eq!(cohorts[2].eligible(), 1);
    assert_eq!(cohorts[2].immature, 1);
    Ok(())
}

#[test]
fn retention_rejects_future_horizons_and_foreign_episode() {
    let (key, access) = fixture();
    let joins = [member(3, 34, MembershipKind::Joined)];
    for fact in [
        RetentionFact {
            episode: 3,
            days: 7,
            state: RetentionState::Retained,
        },
        RetentionFact {
            episode: 9,
            days: 1,
            state: RetentionState::Retained,
        },
    ] {
        let facts = [fact];
        assert_eq!(
            build_report(
                key,
                access,
                &Batch {
                    membership: &joins,
                    retention: &facts,
                    ..batch(key)
                },
                NOW
            ),
            Err(Denial::Invalid)
        );
    }
}

#[test]
fn inconsistent_membership_or_message_facts_fail_closed() {
    let (key, access) = fixture();
    let joins = [
        member(1, 2, MembershipKind::Joined),
        member(1, 3, MembershipKind::Joined),
    ];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                membership: &joins,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::ConflictingFact)
    );
    let one = message(1, Actor::Human(5), 1);
    let rows = [
        one,
        Message {
            actor: Actor::Human(6),
            ..one
        },
    ];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                messages: &rows,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::ConflictingFact)
    );
    let wrong = [
        member(1, 3, MembershipKind::Joined),
        member(1, 2, MembershipKind::Left),
    ];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                membership: &wrong,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::ConflictingFact)
    );
}

#[test]
fn current_acl_epoch_and_privacy_gate_required() {
    let (key, access) = fixture();
    assert_eq!(
        build_report(
            key,
            Access {
                authorized: false,
                ..access
            },
            &batch(key),
            NOW
        ),
        Err(Denial::Unauthorized)
    );
    assert_eq!(
        build_report(
            key,
            Access {
                privacy_release: false,
                ..access
            },
            &batch(key),
            NOW
        ),
        Err(Denial::PrivacyBlocked)
    );
    assert_eq!(
        build_report(
            key,
            Access {
                valid_until: NOW,
                ..access
            },
            &batch(key),
            NOW
        ),
        Err(Denial::Stale)
    );
    let old = Key {
        observation_epoch: 3,
        ..key
    };
    assert_eq!(
        build_report(key, access, &batch(old), NOW),
        Err(Denial::WrongScope)
    );
}

#[test]
fn invalid_snapshot_or_oversized_input_not_silently_truncated() {
    let (key, access) = fixture();
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                start: Some(Snapshot {
                    at: key.period.from + 1,
                    members: 100
                }),
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::Invalid)
    );
    let rows = vec![message(1, Actor::Bot, 1); MAX_FACTS + 1];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                messages: &rows,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::OverBudget)
    );
}

#[test]
fn continuous_retention_cannot_follow_departure_in_same_episode() {
    let (key, access) = fixture();
    let rows = [
        member(1, 2, MembershipKind::Joined),
        member(1, 3, MembershipKind::Left),
    ];
    let fact = [RetentionFact {
        episode: 1,
        days: 7,
        state: RetentionState::Retained,
    }];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                membership: &rows,
                retention: &fact,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::ConflictingFact)
    );
    let joins = [member(1, 2, MembershipKind::Joined)];
    let contradictory = [
        RetentionFact {
            episode: 1,
            days: 1,
            state: RetentionState::Departed,
        },
        RetentionFact {
            episode: 1,
            days: 7,
            state: RetentionState::Retained,
        },
    ];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                membership: &joins,
                retention: &contradictory,
                ..batch(key)
            },
            NOW
        ),
        Err(Denial::ConflictingFact)
    );
}
