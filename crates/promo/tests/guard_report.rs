use panda_promo::{
    audience::{Access, Denial, Key, Period},
    community::Scope,
    conversion_report::Coverage,
    guard_report::{
        build_report, Admission, AttemptOutcome, Batch, ChallengeOutcome, EventKind, Fact, Row,
        SanctionOutcome,
    },
};

const NOW: u64 = 20;

fn fixture() -> (Key, Access) {
    let key = Key {
        scope: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -100,
        },
        period: Period {
            from: 10,
            until: 18,
        },
        community_revision: 2,
        observation_epoch: 3,
        query_id: 4,
    };
    (
        key,
        Access {
            key,
            actor_id: 12,
            authorized: true,
            policy_approved: true,
            privacy_release: true,
            observed_at: 19,
            valid_until: 25,
        },
    )
}

fn row(id: u64, fact: Fact) -> Row {
    Row { id, at: 12, fact }
}

fn batch(key: Key, rows: &[Row]) -> Batch<'_> {
    Batch {
        key,
        observed_at: 19,
        valid_until: 25,
        coverage: Coverage::Complete,
        canonical_ledger_verified: true,
        rows,
    }
}

#[test]
fn challenge_pass_is_not_confirmed_admission() -> Result<(), Denial> {
    let (key, access) = fixture();
    let passed = row(
        1,
        Fact::Challenge {
            outcome: ChallengeOutcome::Passed,
            admission: Admission::Unknown,
        },
    );
    let rows = [
        passed,
        passed,
        row(
            2,
            Fact::Challenge {
                outcome: ChallengeOutcome::Passed,
                admission: Admission::Confirmed,
            },
        ),
        row(
            3,
            Fact::Challenge {
                outcome: ChallengeOutcome::Failed,
                admission: Admission::Rejected,
            },
        ),
    ];
    let report = build_report(key, access, &batch(key, &rows), NOW)?
        .ok_or(Denial::Invalid)?
        .value;
    assert_eq!(report.challenges.started, 3);
    assert_eq!(report.challenges.passed, 2);
    assert_eq!(report.challenges.failed, 1);
    assert_eq!(report.challenges.admissions_confirmed, 1);
    assert_eq!(report.challenges.admissions_unknown, 1);
    Ok(())
}

#[test]
fn filter_reasons_do_not_multiply_incidents_or_sanctions() -> Result<(), Denial> {
    let (key, access) = fixture();
    let rows = [
        row(
            1,
            Fact::Hit {
                incident_id: 8,
                reason_id: 3,
            },
        ),
        row(
            2,
            Fact::Hit {
                incident_id: 8,
                reason_id: 4,
            },
        ),
        row(
            3,
            Fact::Hit {
                incident_id: 8,
                reason_id: 3,
            },
        ),
        row(1, Fact::Sanction(SanctionOutcome::Confirmed)),
        row(2, Fact::Event(EventKind::Violation)),
    ];
    let report = build_report(key, access, &batch(key, &rows), NOW)?
        .ok_or(Denial::Invalid)?
        .value;
    assert_eq!(report.distinct_hit_incidents, 1);
    assert_eq!(report.reason_hits.get(&3), Some(&1));
    assert_eq!(report.reason_hits.get(&4), Some(&1));
    assert_eq!(report.sanctions.intents, 1);
    assert_eq!(report.events.get(&EventKind::Violation), Some(&1));
    Ok(())
}

#[test]
fn retries_unknown_and_revocation_are_distinct() -> Result<(), Denial> {
    let (key, access) = fixture();
    let rows = [
        row(1, Fact::Sanction(SanctionOutcome::Revoked)),
        row(2, Fact::Sanction(SanctionOutcome::Unknown)),
        row(
            1,
            Fact::Attempt {
                intent_id: 1,
                outcome: AttemptOutcome::Failed,
            },
        ),
        row(
            2,
            Fact::Attempt {
                intent_id: 1,
                outcome: AttemptOutcome::Confirmed,
            },
        ),
        row(
            3,
            Fact::Attempt {
                intent_id: 2,
                outcome: AttemptOutcome::Unknown,
            },
        ),
        row(1, Fact::Event(EventKind::Appeal)),
        row(1, Fact::Event(EventKind::ExternalAdminAction)),
    ];
    let report = build_report(key, access, &batch(key, &rows), NOW)?
        .ok_or(Denial::Invalid)?
        .value;
    assert_eq!(report.sanctions.intents, 2);
    assert_eq!(report.sanctions.revoked, 1);
    assert_eq!(report.sanctions.confirmed, 0);
    assert_eq!(report.sanctions.unknown, 1);
    assert_eq!(report.sanctions.attempts, 3);
    assert_eq!(report.sanctions.attempts_confirmed, 1);
    assert_eq!(report.sanctions.attempts_unknown, 1);
    assert_eq!(report.events.get(&EventKind::Appeal), Some(&1));
    Ok(())
}

#[test]
fn late_confirmation_revises_outcome_not_number_of_intents() -> Result<(), Denial> {
    let (key, access) = fixture();
    let before = [row(1, Fact::Sanction(SanctionOutcome::Unknown))];
    let after = [row(1, Fact::Sanction(SanctionOutcome::Confirmed))];
    let one = build_report(key, access, &batch(key, &before), NOW)?
        .ok_or(Denial::Invalid)?
        .value;
    let two = build_report(key, access, &batch(key, &after), NOW)?
        .ok_or(Denial::Invalid)?
        .value;
    assert_eq!(one.sanctions.intents, two.sanctions.intents);
    assert_eq!(two.sanctions.confirmed, 1);
    assert_eq!(two.sanctions.unknown, 0);
    Ok(())
}

#[test]
fn unverified_ledger_unavailable_and_partial_report_labelled() -> Result<(), Denial> {
    let (key, access) = fixture();
    let value = build_report(
        key,
        access,
        &Batch {
            canonical_ledger_verified: false,
            ..batch(key, &[])
        },
        NOW,
    )?;
    assert!(value.is_none());
    let partial = build_report(
        key,
        access,
        &Batch {
            coverage: Coverage::Partial,
            ..batch(key, &[])
        },
        NOW,
    )?
    .ok_or(Denial::Invalid)?;
    assert_eq!(partial.coverage, Coverage::Partial);
    let rows = [row(1, Fact::Sanction(SanctionOutcome::Unknown))];
    assert_eq!(
        build_report(
            key,
            access,
            &Batch {
                canonical_ledger_verified: false,
                ..batch(key, &rows)
            },
            NOW
        ),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn conflicting_fact_and_foreign_scope_rejected() {
    let (key, access) = fixture();
    let rows = [
        row(1, Fact::Sanction(SanctionOutcome::Unknown)),
        row(1, Fact::Sanction(SanctionOutcome::Confirmed)),
    ];
    assert_eq!(
        build_report(key, access, &batch(key, &rows), NOW),
        Err(Denial::ConflictingFact)
    );
    let foreign = Key {
        scope: Scope {
            chat_id: -200,
            ..key.scope
        },
        ..key
    };
    assert_eq!(
        build_report(key, access, &batch(foreign, &[]), NOW),
        Err(Denial::WrongScope)
    );
}
