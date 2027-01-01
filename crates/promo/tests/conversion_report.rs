use panda_promo::{
    attribution::{Campaign, CampaignId, Target},
    community::Scope,
    conversion_report::{
        build_report, Access, Batch, Count, Coverage, Denial, Event, Metric, MetricProof, Report,
        ReportKey, MAX_EVENTS,
    },
};

const NOW: u64 = 20;

fn fixture() -> Result<(ReportKey, Access), Denial> {
    let campaign = Campaign {
        id: CampaignId::parse("pc_abcdefghijklmnopqrstuvwxyz").ok_or(Denial::Invalid)?,
        source: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -100,
        },
        owner_id: 12,
        placement_id: 4,
        revision: 1,
        target: Target::Book(8),
        active: true,
    };
    let key = ReportKey {
        campaign,
        from: 10,
        until: 18,
        policy_revision: 2,
        query_id: 3,
    };
    Ok((
        key,
        Access {
            key,
            actor_id: 12,
            owner_id: 12,
            source: campaign.source,
            authorized: true,
            policy_approved: true,
            release_approved: true,
            minimum_subjects: 2,
            observed_at: 19,
            valid_until: 25,
        },
    ))
}

fn event(key: ReportKey, metric: Metric, id: u128) -> Event {
    Event {
        id,
        metric,
        campaign: key.campaign,
        occurred_at: 12,
        canonical: true,
        confirmed: true,
        consent_current: true,
        bot_or_preview: false,
        exclusive_source: true,
        new_committed_signup: metric == Metric::Registration,
    }
}

fn proof(metric: Metric, count: u64) -> MetricProof {
    MetricProof {
        metric,
        coverage: Coverage::Complete,
        adapter_verified: true,
        distinct_subjects: Some(count),
    }
}

fn report(
    key: ReportKey,
    access: Access,
    metrics: &[MetricProof],
    events: &[Event],
) -> Result<Report, Denial> {
    build_report(
        key,
        access,
        &Batch {
            key,
            observed_at: 19,
            valid_until: 25,
            metrics,
            events,
        },
        NOW,
    )
}

#[test]
fn exact_replay_and_preview_traffic_do_not_inflate_observed_events() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let one = event(key, Metric::Landing, 1);
    let two = event(key, Metric::Landing, 2);
    let events = [
        one,
        one,
        two,
        Event {
            bot_or_preview: true,
            ..event(key, Metric::Landing, 3)
        },
        Event {
            confirmed: false,
            ..event(key, Metric::Landing, 4)
        },
        Event {
            consent_current: false,
            ..event(key, Metric::Landing, 5)
        },
        Event {
            canonical: false,
            ..event(key, Metric::Landing, 6)
        },
    ];
    let value = report(key, access, &[proof(Metric::Landing, 2)], &events)?;
    assert_eq!(
        value.landings,
        Count::Observed {
            events: 2,
            coverage: Coverage::Complete
        }
    );
    assert_eq!(value.registrations, Count::Unavailable);
    assert_eq!(value.joins, Count::Unavailable);
    assert_eq!(value.purchases, Count::Unavailable);
    Ok(())
}

#[test]
fn registration_requires_committed_new_signup_and_exclusive_credit() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let events = [
        event(key, Metric::Registration, 1),
        event(key, Metric::Registration, 2),
        Event {
            new_committed_signup: false,
            ..event(key, Metric::Registration, 3)
        },
        Event {
            exclusive_source: false,
            ..event(key, Metric::Registration, 4)
        },
    ];
    let value = report(key, access, &[proof(Metric::Registration, 2)], &events)?;
    assert_eq!(
        value.registrations,
        Count::Observed {
            events: 2,
            coverage: Coverage::Complete
        }
    );
    assert_eq!(value.landings, Count::Unavailable);
    Ok(())
}

#[test]
fn small_unknown_and_partial_coverage_are_not_reported_as_full_totals() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let events = [
        event(key, Metric::Landing, 1),
        event(key, Metric::Landing, 2),
    ];
    let partial = MetricProof {
        coverage: Coverage::Partial,
        ..proof(Metric::Landing, 2)
    };
    let result = report(key, access, &[partial], &events)?;
    assert_eq!(
        result.landings,
        Count::Observed {
            events: 2,
            coverage: Coverage::Partial
        }
    );
    for distinct_subjects in [Some(1), None] {
        let private = MetricProof {
            distinct_subjects,
            ..partial
        };
        assert_eq!(
            report(key, access, &[private], &events)?.landings,
            Count::Suppressed
        );
    }
    let unavailable = MetricProof {
        adapter_verified: false,
        ..partial
    };
    assert_eq!(
        report(key, access, &[unavailable], &[])?.landings,
        Count::Unavailable
    );
    assert_eq!(
        report(key, access, &[proof(Metric::Landing, 0)], &[])?.landings,
        Count::Suppressed
    );
    assert_eq!(
        report(key, access, &[proof(Metric::Landing, 3)], &events),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn privacy_policy_and_differencing_release_are_required() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    for denied in [
        Access {
            policy_approved: false,
            ..access
        },
        Access {
            release_approved: false,
            ..access
        },
        Access {
            minimum_subjects: 1,
            ..access
        },
    ] {
        assert_eq!(report(key, denied, &[], &[]), Err(Denial::PrivacyBlocked));
    }
    Ok(())
}

#[test]
fn report_requires_current_owner_authorization_and_exact_scope() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let revoked = Access {
        authorized: false,
        ..access
    };
    assert_eq!(report(key, revoked, &[], &[]), Err(Denial::Unauthorized));
    let foreign = Access {
        owner_id: 99,
        ..access
    };
    assert_eq!(report(key, foreign, &[], &[]), Err(Denial::Unauthorized));
    let other = Access {
        source: Scope {
            chat_id: -200,
            ..access.source
        },
        ..access
    };
    assert_eq!(report(key, other, &[], &[]), Err(Denial::WrongScope));
    let stale = Access {
        valid_until: NOW,
        ..access
    };
    assert_eq!(report(key, stale, &[], &[]), Err(Denial::Stale));
    Ok(())
}

#[test]
fn conflicting_replay_and_cross_campaign_event_are_rejected() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let one = event(key, Metric::Landing, 1);
    let changed = Event {
        confirmed: false,
        ..one
    };
    let metrics = [proof(Metric::Landing, 1)];
    assert_eq!(
        report(key, access, &metrics, &[one, changed]),
        Err(Denial::ConflictingEvent)
    );
    let foreign = Event {
        campaign: Campaign {
            placement_id: 99,
            ..key.campaign
        },
        ..one
    };
    assert_eq!(
        report(key, access, &metrics, &[foreign]),
        Err(Denial::WrongScope)
    );
    let late = Event {
        occurred_at: key.until,
        ..one
    };
    assert_eq!(report(key, access, &metrics, &[late]), Err(Denial::Invalid));
    Ok(())
}

#[test]
fn outbound_is_not_membership_or_registration() -> Result<(), Denial> {
    let (mut key, mut access) = fixture()?;
    key.campaign.target = Target::Telegram(key.campaign.source);
    access.key = key;
    let events = [
        event(key, Metric::Outbound, 1),
        event(key, Metric::Outbound, 2),
    ];
    let value = report(key, access, &[proof(Metric::Outbound, 2)], &events)?;
    assert_eq!(
        value.outbound,
        Count::Observed {
            events: 2,
            coverage: Coverage::Complete
        }
    );
    assert_eq!(value.joins, Count::Unavailable);
    assert_eq!(value.registrations, Count::Unavailable);
    assert_eq!(
        report(key, access, &[proof(Metric::Registration, 2)], &events),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn oversized_batch_and_unverified_event_source_fail_closed() -> Result<(), Denial> {
    let (key, access) = fixture()?;
    let row = event(key, Metric::Landing, 1);
    let rows = vec![row; MAX_EVENTS + 1];
    let metrics = [proof(Metric::Landing, 1)];
    assert_eq!(
        report(key, access, &metrics, &rows),
        Err(Denial::Incomplete)
    );
    assert_eq!(report(key, access, &[], &[row]), Err(Denial::Invalid));
    Ok(())
}
