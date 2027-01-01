use super::*;
use crate::guard::policy::{
    AccessRequest, Capability, Community, Current, Grant, Rights, Role, Subject, TelegramStatus,
};
use panda_core::{Environment, Profile, Scope};

fn current(now: u64) -> Current {
    Current {
        community: Community {
            scope: Scope {
                profile: Profile::Promo,
                environment: Environment::Test,
            },
            chat_id: -100,
        },
        policy_revision: 1,
        grant_revision: 1,
        now,
        connected: true,
        enabled: true,
    }
}

fn config(c: Current) -> Config {
    Config {
        community: c.community,
        policy_revision: c.policy_revision,
        rate_window: 60,
        rate_limit: 3,
    }
}

fn participant(c: Current, user: u64) -> Participant {
    Participant {
        community: c.community,
        actor: Subject::User(user),
        policy_revision: c.policy_revision,
        verified: true,
        membership: Membership::Current,
        observed_at: c.now,
        valid_until: c.now + 10,
    }
}

fn auth(c: Current, cap: Capability) -> (AccessRequest, Grant<'static>) {
    let actor = Subject::User(99);
    (
        AccessRequest {
            community: c.community,
            actor,
            policy_revision: c.policy_revision,
            grant_revision: c.grant_revision,
            capability: cap,
        },
        Grant {
            community: c.community,
            actor,
            policy_revision: c.policy_revision,
            grant_revision: c.grant_revision,
            observed_at: c.now,
            valid_until: c.now + 10,
            role: Role::Moderator,
            capabilities: &[Capability::ReviewReports, Capability::Warn],
            telegram_status: TelegramStatus::Administrator,
            rights: Rights {
                send: true,
                delete: false,
                restrict: false,
            },
        },
    )
}

fn submission(c: Current, msg: i64, id: u64, user: u64) -> Submission {
    let object = Object {
        community: c.community,
        message_id: msg,
    };
    Submission {
        id,
        object,
        category: Category::Spam,
        source: Source::Observed {
            object,
            revision: 1,
            author: Subject::User(42),
            evidence_id: 1,
        },
        participant: participant(c, user),
    }
}

fn rate(c: Current, user: u64, accepted: usize) -> Rate {
    Rate {
        community: c.community,
        reporter: user,
        policy_revision: c.policy_revision,
        at: c.now,
        window: 60,
        accepted,
        complete: true,
    }
}

fn decision(c: Current, id: u64) -> Decision {
    Decision {
        id,
        reason_id: 3,
        reviewer: Subject::User(99),
        policy_revision: c.policy_revision,
        at: c.now,
    }
}

fn evidence(c: Current, source: Source) -> ReviewEvidence {
    ReviewEvidence {
        source,
        policy_revision: c.policy_revision,
        observed_at: c.now,
        valid_until: c.now + 10,
        complete: true,
    }
}

fn view(case: &Case, c: Current) -> Result<ReviewView, Problem> {
    let (r, g) = auth(c, Capability::ReviewReports);
    case.view(c, r, g)
}

fn proof(c: Current, id: u64, msg: i64) -> Result<Confirmed, Problem> {
    let sub = submission(c, msg, id, 11);
    let case = Case::create(id, config(c), c, sub, rate(c, 11, 0))?;
    let (r, g) = auth(c, Capability::ReviewReports);
    case.start_review(c, r, g)?
        .resolve(
            c,
            r,
            g,
            decision(c, id),
            Resolution::Confirm {
                evidence: evidence(c, sub.source),
                kind: Violation::Spam,
            },
        )?
        .confirmation(c, r, g)
}

#[test]
fn duplicate_reports_and_multiple_reporters_share_one_case() -> Result<(), Problem> {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    let first = Case::create(10, config(c), c, sub, rate(c, 11, 0))?;
    let duplicate = first.submit(c, Submission { id: 2, ..sub }, rate(c, 11, 3))?;
    assert_eq!(first.version(), duplicate.version());
    let other = submission(c, 5, 3, 12);
    let merged = duplicate.submit(c, other, rate(c, 12, 0))?;
    assert_eq!(view(&merged, c)?.active_reports, 2);
    assert_eq!(view(&merged, c)?.status, Status::New);
    let (r, g) = auth(c, Capability::ReviewReports);
    assert!(matches!(
        merged.confirmation(c, r, g),
        Err(Problem::NotFound)
    ));
    Ok(())
}

#[test]
fn submit_checks_context_membership_and_rate() {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    for p in [
        Participant {
            verified: false,
            ..sub.participant
        },
        Participant {
            membership: Membership::Unverified,
            ..sub.participant
        },
        Participant {
            valid_until: 100,
            ..sub.participant
        },
        Participant {
            actor: Subject::SenderChat(-11),
            ..sub.participant
        },
    ] {
        assert!(matches!(
            Case::create(
                1,
                config(c),
                c,
                Submission {
                    participant: p,
                    ..sub
                },
                rate(c, 11, 0)
            ),
            Err(Problem::Authority)
        ));
    }
    let foreign = Participant {
        community: Community {
            chat_id: -200,
            ..c.community
        },
        ..sub.participant
    };
    assert!(matches!(
        Case::create(
            1,
            config(c),
            c,
            Submission {
                participant: foreign,
                ..sub
            },
            rate(c, 11, 0)
        ),
        Err(Problem::Scope)
    ));
    assert!(matches!(
        Case::create(1, config(c), c, sub, rate(c, 11, 3)),
        Err(Problem::RateLimit)
    ));
    assert!(matches!(
        Case::create(
            1,
            config(c),
            c,
            sub,
            Rate {
                complete: false,
                ..rate(c, 11, 0)
            }
        ),
        Err(Problem::Coverage)
    ));
    let past = Participant {
        membership: Membership::VerifiedPast,
        ..sub.participant
    };
    assert!(Case::create(
        1,
        config(c),
        c,
        Submission {
            participant: past,
            ..sub
        },
        rate(c, 11, 0)
    )
    .is_ok());
}

#[test]
fn spoofed_object_and_self_report_are_rejected() {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    let bad = Submission {
        object: Object {
            message_id: 6,
            ..sub.object
        },
        ..sub
    };
    assert!(matches!(
        Case::create(1, config(c), c, bad, rate(c, 11, 0)),
        Err(Problem::Scope)
    ));
    let own = submission(c, 5, 1, 42);
    assert!(matches!(
        Case::create(1, config(c), c, own, rate(c, 42, 0)),
        Err(Problem::Authority)
    ));
}

#[test]
fn private_review_requires_explicit_capability_and_fresh_admin() -> Result<(), Problem> {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    let case = Case::create(1, config(c), c, sub, rate(c, 11, 0))?;
    let (r, g) = auth(c, Capability::ReviewReports);
    for grant in [
        Grant {
            role: Role::ReadOnly,
            ..g
        },
        Grant {
            role: Role::Configurator,
            ..g
        },
        Grant {
            capabilities: &[Capability::View],
            ..g
        },
        Grant {
            valid_until: c.now,
            ..g
        },
        Grant {
            telegram_status: TelegramStatus::Member,
            ..g
        },
    ] {
        assert!(matches!(case.view(c, r, grant), Err(Problem::Access(_))));
    }
    let actor = Subject::User(11);
    assert!(matches!(
        case.view(c, AccessRequest { actor, ..r }, Grant { actor, ..g }),
        Err(Problem::Authority)
    ));
    let actor = Subject::User(42);
    assert!(matches!(
        case.view(c, AccessRequest { actor, ..r }, Grant { actor, ..g }),
        Err(Problem::Authority)
    ));
    assert_eq!(
        case.reporter_status(c, participant(c, 12), Category::Spam),
        Err(Problem::NotFound)
    );
    assert_eq!(
        case.reporter_status(c, participant(c, 11), Category::Spam),
        Ok(ReporterStatus::Received)
    );
    Ok(())
}

#[test]
fn unverified_source_cannot_confirm_without_independent_reconciliation() -> Result<(), Problem> {
    let c = current(100);
    let observed = submission(c, 5, 1, 11);
    let sub = Submission {
        source: Source::Unverified,
        ..observed
    };
    let (r, g) = auth(c, Capability::ReviewReports);
    let case = Case::create(1, config(c), c, sub, rate(c, 11, 0))?.start_review(c, r, g)?;
    assert!(matches!(
        case.resolve(
            c,
            r,
            g,
            decision(c, 1),
            Resolution::Confirm {
                evidence: evidence(c, observed.source),
                kind: Violation::Spam
            }
        ),
        Err(Problem::Coverage)
    ));
    let stale = ReviewEvidence {
        valid_until: c.now,
        ..evidence(c, observed.source)
    };
    assert!(matches!(
        case.reconcile_source(c, r, g, decision(c, 1), stale),
        Err(Problem::Coverage)
    ));
    let verified = case.reconcile_source(c, r, g, decision(c, 1), evidence(c, observed.source))?;
    let resolved = verified.resolve(
        c,
        r,
        g,
        decision(c, 2),
        Resolution::Confirm {
            evidence: evidence(c, observed.source),
            kind: Violation::Spam,
        },
    )?;
    assert_eq!(view(&resolved, c)?.status, Status::Resolved);
    assert!(resolved.confirmation(c, r, g).is_ok());
    Ok(())
}

#[test]
fn edits_and_deleted_evidence_do_not_silently_change_case() -> Result<(), Problem> {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    let (r, g) = auth(c, Capability::ReviewReports);
    let case = Case::create(1, config(c), c, sub, rate(c, 11, 0))?.start_review(c, r, g)?;
    let edited = Source::Observed {
        object: sub.object,
        revision: 2,
        author: Subject::User(42),
        evidence_id: 2,
    };
    let second = Submission {
        source: edited,
        ..submission(c, 5, 2, 12)
    };
    assert!(matches!(
        case.submit(c, second, rate(c, 12, 0)),
        Err(Problem::Conflict)
    ));
    let absent = ReviewEvidence {
        complete: false,
        ..evidence(c, sub.source)
    };
    assert!(matches!(
        case.resolve(
            c,
            r,
            g,
            decision(c, 1),
            Resolution::Confirm {
                evidence: absent,
                kind: Violation::Spam
            }
        ),
        Err(Problem::Coverage)
    ));
    let updated = case.reconcile_source(c, r, g, decision(c, 1), evidence(c, edited))?;
    assert!(matches!(
        updated.resolve(
            c,
            r,
            g,
            decision(c, 2),
            Resolution::Confirm {
                evidence: evidence(c, sub.source),
                kind: Violation::Spam
            }
        ),
        Err(Problem::Coverage)
    ));
    Ok(())
}

#[test]
fn withdrawal_is_individual_and_rejection_does_not_confirm() -> Result<(), Problem> {
    let c = current(100);
    let sub = submission(c, 5, 1, 11);
    let case = Case::create(1, config(c), c, sub, rate(c, 11, 0))?.submit(
        c,
        submission(c, 5, 2, 12),
        rate(c, 12, 0),
    )?;
    let one = case.withdraw(c, participant(c, 11), Category::Spam)?;
    assert_eq!(view(&one, c)?.active_reports, 1);
    let all = one.withdraw(c, participant(c, 12), Category::Spam)?;
    assert_eq!(view(&all, c)?.status, Status::Withdrawn);
    assert!(matches!(
        all.submit(c, submission(c, 5, 3, 13), rate(c, 13, 0)),
        Err(Problem::Closed)
    ));
    let (r, g) = auth(c, Capability::ReviewReports);
    let rejected =
        one.start_review(c, r, g)?
            .resolve(c, r, g, decision(c, 1), Resolution::Reject)?;
    assert_eq!(
        rejected.reporter_status(c, participant(c, 12), Category::Spam),
        Ok(ReporterStatus::Completed)
    );
    assert!(matches!(
        rejected.confirmation(c, r, g),
        Err(Problem::NotFound)
    ));
    Ok(())
}

#[test]
fn coordinated_reports_are_bounded_and_do_not_create_a_decision() -> Result<(), Problem> {
    let c = current(100);
    let mut case = Case::create(1, config(c), c, submission(c, 5, 1, 1000), rate(c, 1000, 0))?;
    for id in 2..=MAX_REPORTS as u64 {
        case = case.submit(c, submission(c, 5, id, id + 999), rate(c, id + 999, 0))?;
    }
    let result = view(&case, c)?;
    assert_eq!(result.active_reports, MAX_REPORTS);
    assert_eq!(result.decision, None);
    assert!(matches!(
        case.submit(c, submission(c, 5, 99, 2000), rate(c, 2000, 0)),
        Err(Problem::Capacity)
    ));
    Ok(())
}

fn warning_policy(c: Current) -> WarningPolicy<'static> {
    WarningPolicy {
        community: c.community,
        revision: c.policy_revision,
        allowed: &[Violation::Spam],
        lifetime: 100,
        threshold: Some(Threshold {
            count: 2,
            next: Measure::ReviewMute,
        }),
    }
}

fn add(ledger: &WarningLedger, c: Current, id: u64, msg: i64) -> Result<WarningLedger, Problem> {
    let (r, g) = auth(c, Capability::Warn);
    ledger.issue(c, r, g, proof(c, id, msg)?, warning_policy(c))
}

fn summary(ledger: &WarningLedger, c: Current) -> Result<Summary, Problem> {
    let (r, g) = auth(c, Capability::ReviewReports);
    Ok(ledger.review(c, r, g)?.1)
}

fn correction(c: Current) -> Correction {
    Correction {
        kind: CorrectionKind::Revoked,
        reviewer: Subject::User(99),
        reason_id: 8,
        at: c.now,
        policy_revision: c.policy_revision,
    }
}

#[test]
fn warning_requires_confirmed_decision_and_deduplicates_logical_object() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let first = add(&ledger, c, 1, 5)?;
    let duplicate = add(&first, c, 1, 5)?;
    assert_eq!(duplicate.version(), first.version());
    assert_eq!(summary(&first, c)?.active, 1);
    assert!(matches!(add(&first, c, 2, 5), Err(Problem::Conflict)));
    let (r, g) = auth(c, Capability::Warn);
    let forbidden = WarningPolicy {
        allowed: &[Violation::Scam],
        ..warning_policy(c)
    };
    assert!(matches!(
        ledger.issue(c, r, g, proof(c, 1, 5)?, forbidden),
        Err(Problem::Config)
    ));
    assert!(matches!(
        ledger.issue(
            c,
            r,
            Grant {
                rights: Rights::default(),
                ..g
            },
            proof(c, 1, 5)?,
            warning_policy(c)
        ),
        Err(Problem::Access(_))
    ));
    Ok(())
}

#[test]
fn threshold_crosses_once_and_concurrent_proposals_share_old_version() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let first = add(&ledger, c, 1, 5)?;
    let second = add(&first, c, 2, 6)?;
    let parallel = add(&first, c, 3, 7)?;
    assert_eq!(second.version(), parallel.version());
    assert_eq!(second.version(), first.version() + 1);
    let reserved = summary(&second, c)?.reservation.ok_or(Problem::NotFound)?;
    assert_eq!(
        (reserved.decision_id, reserved.effect),
        (2, Effect::Pending)
    );
    let third = add(&second, c, 3, 7)?;
    assert_eq!(summary(&third, c)?.reservation, Some(reserved));
    assert_eq!(summary(&third, c)?.active, 3);
    Ok(())
}

#[test]
fn expiration_is_exact_and_old_policy_does_not_retroactively_escalate() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let first = add(&ledger, c, 1, 5)?;
    let mut changed = current(110);
    changed.policy_revision = 2;
    let second = add(&first, changed, 2, 6)?;
    let s = summary(&second, changed)?;
    assert_eq!((s.active, s.current_policy, s.reservation), (2, 1, None));
    changed.now = 200;
    assert_eq!(summary(&second, changed)?.active, 1);
    let (r, g) = auth(changed, Capability::ReviewReports);
    assert_eq!(
        second.review(changed, r, g)?.0[0].state(changed.now),
        WarningState::Expired
    );
    Ok(())
}

#[test]
fn revocation_cancels_pending_threshold_but_preserves_history() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let second = add(&add(&ledger, c, 1, 5)?, c, 2, 6)?;
    let later = current(110);
    let (r, g) = auth(later, Capability::ReviewReports);
    let corrected = second.correct(later, r, g, 1, correction(later))?;
    let (history, s) = corrected.review(later, r, g)?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].state(later.now), WarningState::Revoked);
    assert_eq!(s.active, 1);
    assert_eq!(
        s.reservation.ok_or(Problem::NotFound)?.effect,
        Effect::Cancelled
    );
    let duplicate = corrected.correct(later, r, g, 1, correction(later))?;
    assert_eq!(duplicate.version(), corrected.version());
    let next = add(&corrected, later, 3, 7)?;
    assert_eq!(
        summary(&next, later)?
            .reservation
            .ok_or(Problem::NotFound)?
            .decision_id,
        3
    );
    Ok(())
}

#[test]
fn unknown_or_inflight_result_is_not_retried_after_correction() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let second = add(&add(&ledger, c, 1, 5)?, c, 2, 6)?;
    let acting = second.record_effect(c, 2, Effect::InFlight)?;
    let unknown = acting.record_effect(c, 2, Effect::Unknown)?;
    assert!(matches!(
        unknown.record_effect(c, 2, Effect::InFlight),
        Err(Problem::Conflict)
    ));
    let later = current(110);
    let (r, g) = auth(later, Capability::ReviewReports);
    let corrected = unknown.correct(later, r, g, 1, correction(later))?;
    let reservation = summary(&corrected, later)?
        .reservation
        .ok_or(Problem::NotFound)?;
    assert_eq!(reservation.effect, Effect::Unknown);
    assert!(reservation.needs_review);
    let next = add(&corrected, later, 3, 7)?;
    assert_eq!(summary(&next, later)?.reservation, Some(reservation));
    Ok(())
}

#[test]
fn expiry_or_disable_cancels_pending_and_never_issues_new_measure() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let second = add(&add(&ledger, c, 1, 5)?, c, 2, 6)?;
    let disabled = Current {
        enabled: false,
        ..c
    };
    let cancelled = second.tick(disabled)?;
    assert_eq!(
        summary(&cancelled, disabled)?
            .reservation
            .ok_or(Problem::NotFound)?
            .effect,
        Effect::Cancelled
    );
    let later = current(200);
    let expired = second.tick(later)?;
    assert_eq!(summary(&expired, later)?.active, 0);
    assert_eq!(
        summary(&expired, later)?
            .reservation
            .ok_or(Problem::NotFound)?
            .effect,
        Effect::Cancelled
    );
    Ok(())
}

#[test]
fn subject_and_environment_isolation_and_own_count() -> Result<(), Problem> {
    let c = current(100);
    let ledger = WarningLedger::new(c.community, Subject::User(42), c.now)?;
    let first = add(&ledger, c, 1, 5)?;
    assert_eq!(first.own_count(c, participant(c, 42)), Ok(1));
    assert_eq!(
        first.own_count(c, participant(c, 43)),
        Err(Problem::Authority)
    );
    let mut foreign = c;
    foreign.community.scope.environment = Environment::Production;
    assert!(matches!(summary(&first, foreign), Err(Problem::Scope)));
    foreign = c;
    foreign.community.chat_id = -200;
    assert!(matches!(add(&first, foreign, 2, 6), Err(Problem::Scope)));
    Ok(())
}
