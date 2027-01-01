use super::*;

#[test]
fn dispute_and_revocation_invalidate_queued_decision() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let v = visit(g);
    let p = permit(g, Mode::Strict, v)?;
    let old = [origin(g, &r, -100)];
    let queued = evaluate(p, snapshot(g, v, &old))?;
    assert_eq!(recheck_decline(queued, p, snapshot(g, v, &old)), Ok(()));
    let later = gov(101, 2);
    let disputed = r.invalidate(later, central(later, 101), Status::Disputed, 10)?;
    let v = visit(later);
    let p = permit(later, Mode::Strict, v)?;
    let rows = [origin(later, &disputed, -100)];
    assert!(matches!(
        recheck_decline(queued, p, snapshot(later, v, &rows)),
        Err(Problem::Coverage)
    ));
    let later = gov(102, 3);
    let revoked = disputed.invalidate(later, central(later, 101), Status::Revoked, 11)?;
    let v = visit(later);
    let p = permit(later, Mode::Strict, v)?;
    let rows = [origin(later, &revoked, -100)];
    assert_eq!(
        evaluate(p, snapshot(later, v, &rows))?.outcome(),
        Outcome::NoSignal
    );
    assert_eq!(
        recheck_decline(queued, p, snapshot(later, v, &rows)),
        Err(Problem::Stale)
    );
    Ok(())
}

#[test]
fn reconsideration_requires_independent_review_and_no_retention_extension() -> Result<(), Problem> {
    let g = gov(100, 1);
    let (case, facts) = local_case(g, -100, complaints::Violation::Spam, true)?;
    let r = Record::confirm(
        1,
        g,
        consent(g, -100, Mode::Off),
        central(g, 100),
        &case,
        facts,
        5,
    )?;
    let g = gov(101, 2);
    let r = r.invalidate(g, central(g, 101), Status::Disputed, 6)?;
    let g = gov(102, 3);
    for actor in [100, 101] {
        assert!(matches!(
            r.reconsider(
                g,
                consent(g, -100, Mode::Off),
                central(g, actor),
                &case,
                facts,
                7
            ),
            Err(Problem::Conflict)
        ));
    }
    let longer = SourceFacts {
        expires_at: facts.expires_at + 1,
        ..facts
    };
    assert!(matches!(
        r.reconsider(
            g,
            consent(g, -100, Mode::Off),
            central(g, 102),
            &case,
            longer,
            7
        ),
        Err(Problem::Conflict)
    ));
    let upheld = r.reconsider(
        g,
        consent(g, -100, Mode::Off),
        central(g, 102),
        &case,
        facts,
        7,
    )?;
    assert_eq!(upheld.version(), 3);
    assert_eq!(upheld.status(), Status::Confirmed);
    let later = gov(103, 4);
    let revoked = upheld.invalidate(later, central(later, 103), Status::Revoked, 8)?;
    let later = gov(104, 5);
    assert!(matches!(
        revoked.reconsider(
            later,
            consent(later, -100, Mode::Off),
            central(later, 104),
            &case,
            facts,
            9
        ),
        Err(Problem::Conflict)
    ));
    Ok(())
}

#[test]
fn erase_and_revoke_work_when_sharing_disabled_and_backup_epoch_is_fenced() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let disabled = Governance {
        approved: false,
        ..gov(101, 2)
    };
    let no_erase = CentralGrant {
        privileges: &[Privilege::Review],
        ..central(disabled, 100)
    };
    assert_eq!(r.erase(disabled, no_erase), Err(Problem::Authority));
    let erased = r.erase(disabled, central(disabled, 100))?;
    assert_eq!(
        erased,
        Erasure {
            opaque_id: 1,
            expected_version: 1,
            invalidation_epoch: 2
        }
    );
    assert_eq!(
        r.invalidate(disabled, central(disabled, 100), Status::Revoked, 8)?
            .status(),
        Status::Revoked
    );
    let restored = Governance {
        minimum_epoch: erased.invalidation_epoch,
        ..g
    };
    assert!(matches!(
        permit(restored, Mode::Strict, visit(restored)),
        Err(Problem::Disabled)
    ));
    Ok(())
}

#[test]
fn moderator_notice_is_scoped_and_contains_no_source_or_count() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let v = visit(g);
    let p = permit(g, Mode::Inform, v)?;
    let rows = [origin(g, &r, -100)];
    let c = current(g, -200);
    let (request, grant) = local(c, 99, Capability::ReviewShared);
    assert_eq!(
        moderator_notice(p, snapshot(g, v, &rows), request, grant, c),
        Ok(Outcome::Inform(Kind::Spam))
    );
    let (r, g2) = local(c, 42, Capability::ReviewShared);
    assert_eq!(
        moderator_notice(p, snapshot(g, v, &rows), r, g2, c),
        Err(Problem::Authority)
    );
    let foreign = current(g, -300);
    let (r, grant) = local(foreign, 99, Capability::ReviewShared);
    assert_eq!(
        moderator_notice(p, snapshot(g, v, &rows), r, grant, foreign),
        Err(Problem::Authority)
    );
    Ok(())
}

#[test]
fn stale_queue_cannot_be_reused_for_another_membership_episode() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let v = visit(g);
    let rows = [origin(g, &r, -100)];
    let queued = evaluate(permit(g, Mode::Strict, v)?, snapshot(g, v, &rows))?;
    let rejoined = Visit {
        key: VisitKey {
            episode: 4,
            event: 5,
            ..v.key
        },
        ..v
    };
    assert_eq!(
        recheck_decline(
            queued,
            permit(g, Mode::Strict, rejoined)?,
            snapshot(g, rejoined, &rows)
        ),
        Err(Problem::Stale)
    );
    let changed = Snapshot {
        version: 2,
        ..snapshot(g, v, &rows)
    };
    assert_eq!(
        recheck_decline(queued, permit(g, Mode::Strict, v)?, changed),
        Err(Problem::Stale)
    );
    Ok(())
}

#[test]
fn shared_appeal_pauses_only_the_exact_record_used_in_local_decision() -> Result<(), Problem> {
    use crate::guard::appeals;

    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let c = current(g, -200);
    let original = appeals::Original {
        community: c.community,
        case_id: 7,
        decision_id: 20,
        revision: 1,
        subject: Subject::User(42),
        author: Subject::User(99),
        reason_id: 3,
        policy_revision: 1,
        issued_at: 90,
        appeal_until: 200,
        measure: appeals::Measure::Ban { sanction_id: 21 },
        shared_derived: true,
    };
    let appellant = appeals::Appellant {
        community: c.community,
        actor: original.subject,
        policy_revision: 1,
        verified_private: true,
        observed_at: 100,
        valid_until: 110,
    };
    let filing = appeals::Filing {
        handle: appeals::Handle([1; 16]),
        inbox_id: 1,
        statement_id: None,
    };
    let rate = appeals::Rate {
        community: c.community,
        actor: original.subject,
        policy_revision: 1,
        at: 100,
        window: 60,
        accepted: 0,
        limit: 3,
        complete: true,
    };
    let appeal = appeals::Appeal::file(10, original, c, appellant, filing, rate)
        .map_err(|_| Problem::Conflict)?;
    let later = gov(101, 2);
    let link = AppealLink {
        record_id: 1,
        record_version: 1,
        epoch: 2,
        appeal_id: 10,
        community: c.community,
        subject: original.subject,
        decision_id: 20,
        decision_revision: 1,
        observed_at: 101,
        valid_until: 111,
        complete: true,
    };
    for bad in [
        AppealLink {
            record_id: 2,
            ..link
        },
        AppealLink {
            record_version: 2,
            ..link
        },
        AppealLink {
            decision_id: 21,
            ..link
        },
        AppealLink {
            subject: Subject::User(43),
            ..link
        },
        AppealLink {
            complete: false,
            ..link
        },
    ] {
        assert!(matches!(
            r.pause_on_appeal(later, central(later, 101), appeal, bad, 5),
            Err(Problem::Conflict)
        ));
    }
    let local_only = appeals::Appeal::file(
        10,
        appeals::Original {
            shared_derived: false,
            ..original
        },
        c,
        appellant,
        filing,
        rate,
    )
    .map_err(|_| Problem::Conflict)?;
    assert!(matches!(
        r.pause_on_appeal(later, central(later, 101), local_only, link, 5),
        Err(Problem::Conflict)
    ));
    let disputed = r.pause_on_appeal(later, central(later, 101), appeal, link, 5)?;
    assert_eq!(disputed.status(), Status::Disputed);
    assert_eq!(disputed.version(), 2);
    Ok(())
}
