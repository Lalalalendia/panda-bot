use super::*;
use crate::guard::complaints;
use crate::guard::policy::{
    AccessRequest, Capability, Community, Current, ExistingSanction, Grant, MemberState, Rights,
    Role, SanctionKind, Subject, TargetFacts, TelegramStatus,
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

fn original(c: Current, measure: Measure) -> Original {
    Original {
        community: c.community,
        case_id: 7,
        decision_id: 8,
        revision: 1,
        subject: Subject::User(42),
        author: Subject::User(99),
        reason_id: 3,
        policy_revision: 1,
        issued_at: 90,
        appeal_until: 200,
        measure,
        shared_derived: false,
    }
}

fn appellant(c: Current) -> Appellant {
    Appellant {
        community: c.community,
        actor: Subject::User(42),
        policy_revision: c.policy_revision,
        verified_private: true,
        observed_at: c.now,
        valid_until: c.now + 10,
    }
}

fn filing(id: u64) -> Filing {
    Filing {
        handle: Handle([1; 16]),
        inbox_id: id,
        statement_id: Some(id + 100),
    }
}

fn rate(c: Current) -> Rate {
    Rate {
        community: c.community,
        actor: Subject::User(42),
        policy_revision: c.policy_revision,
        at: c.now,
        window: 60,
        accepted: 0,
        limit: 3,
        complete: true,
    }
}

fn auth(c: Current, actor: u64, cap: Capability) -> (AccessRequest, Grant<'static>) {
    let actor = Subject::User(actor);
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
            capabilities: &[
                Capability::ReviewAppeals,
                Capability::ReviewReports,
                Capability::Warn,
                Capability::Restore,
            ],
            telegram_status: TelegramStatus::Administrator,
            rights: Rights {
                send: true,
                delete: false,
                restrict: true,
            },
        },
    )
}

fn facts(c: Current, o: Original) -> ReviewFacts {
    ReviewFacts {
        original: o,
        policy_revision: c.policy_revision,
        observed_at: c.now,
        valid_until: c.now + 10,
        complete: true,
        evidence: Evidence::Available,
        independent_reviewer_available: true,
    }
}

fn decision(c: Current, verdict: Verdict) -> Decision {
    Decision {
        id: 11,
        reason_id: 12,
        actor: Subject::User(100),
        policy_revision: c.policy_revision,
        at: c.now,
        verdict,
        independence: Independence::Independent,
    }
}

fn filed(c: Current, o: Original) -> Result<Appeal, Problem> {
    Appeal::file(10, o, c, appellant(c), filing(1), rate(c))
}

fn reviewed(c: Current, o: Original) -> Result<Appeal, Problem> {
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    filed(c, o)?.begin(c, r, g, facts(c, o), Independence::Independent)
}

fn revoked(c: Current, o: Original) -> Result<Appeal, Problem> {
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    reviewed(c, o)?.resolve(c, r, g, facts(c, o), decision(c, Verdict::Revoke))
}

fn own(a: Appeal, c: Current) -> Result<OwnView, Problem> {
    a.own_view(c, appellant(c), filing(1).handle)
}

#[test]
fn sanctioned_nonmember_needs_only_verified_private_identity() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Ban { sanction_id: 5 });
    let a = filed(c, o)?;
    assert_eq!(own(a, c)?.phase, OwnPhase::Received);
    assert_eq!(own(a, c)?.original_reason, 3);
    let replay = a.replay(c, appellant(c), filing(2))?;
    assert_eq!(replay.version(), a.version());
    Ok(())
}

#[test]
fn handle_alone_is_not_authority_and_foreign_scope_fails() -> Result<(), Problem> {
    let c = current(100);
    let a = filed(c, original(c, Measure::Warning))?;
    let stranger = Appellant {
        actor: Subject::User(43),
        ..appellant(c)
    };
    assert_eq!(
        a.own_view(c, stranger, filing(1).handle),
        Err(Problem::Authority)
    );
    assert_eq!(
        a.own_view(c, appellant(c), Handle([2; 16])),
        Err(Problem::Authority)
    );
    let group = Appellant {
        verified_private: false,
        ..appellant(c)
    };
    assert_eq!(
        a.own_view(c, group, filing(1).handle),
        Err(Problem::Authority)
    );
    let mut other = c;
    other.community.scope.environment = Environment::Production;
    assert_eq!(
        a.own_view(other, appellant(other), filing(1).handle),
        Err(Problem::Scope)
    );
    assert!(matches!(
        a.replay(
            c,
            appellant(c),
            Filing {
                statement_id: Some(999),
                ..filing(1)
            }
        ),
        Err(Problem::Conflict)
    ));
    Ok(())
}

#[test]
fn appeal_window_and_rate_limit_are_checked_on_new_filing() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = filed(c, o)?;
    let later = current(200);
    assert!(matches!(filed(later, o), Err(Problem::Expired)));
    assert_eq!(a.replay(later, appellant(later), filing(1))?.version(), 1);
    assert!(matches!(
        Appeal::file(
            10,
            o,
            c,
            appellant(c),
            filing(1),
            Rate {
                accepted: 3,
                ..rate(c)
            }
        ),
        Err(Problem::RateLimit)
    ));
    assert!(matches!(
        Appeal::file(
            10,
            o,
            c,
            appellant(c),
            filing(1),
            Rate {
                complete: false,
                ..rate(c)
            }
        ),
        Err(Problem::Coverage)
    ));
    Ok(())
}

#[test]
fn review_requires_explicit_capability_and_live_grant() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = filed(c, o)?;
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    for grant in [
        Grant {
            capabilities: &[Capability::View],
            ..g
        },
        Grant {
            role: Role::ReadOnly,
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
        assert!(matches!(
            a.begin(c, r, grant, facts(c, o), Independence::Independent),
            Err(Problem::Access(_))
        ));
    }
    let review = a.begin(c, r, g, facts(c, o), Independence::Independent)?;
    assert!(matches!(
        review.resolve(
            c,
            r,
            Grant {
                grant_revision: 2,
                ..g
            },
            facts(c, o),
            decision(c, Verdict::Revoke)
        ),
        Err(Problem::Access(_))
    ));
    Ok(())
}

#[test]
fn original_author_requires_explicit_owner_fallback() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = filed(c, o)?;
    let (r, g) = auth(c, 99, Capability::ReviewAppeals);
    let fallback = Independence::OwnerFallback { reason_id: 77 };
    let no_other = ReviewFacts {
        independent_reviewer_available: false,
        ..facts(c, o)
    };
    assert!(matches!(
        a.begin(c, r, g, no_other, fallback),
        Err(Problem::Conflict)
    ));
    let owner = Grant {
        role: Role::Owner,
        ..g
    };
    assert!(matches!(
        a.begin(c, r, owner, facts(c, o), fallback),
        Err(Problem::Conflict)
    ));
    assert!(matches!(
        a.begin(c, r, owner, no_other, Independence::Independent),
        Err(Problem::Conflict)
    ));
    let review = a.begin(c, r, owner, no_other, fallback)?;
    let d = Decision {
        actor: r.actor,
        independence: fallback,
        ..decision(c, Verdict::Revoke)
    };
    let resolved = review.resolve(c, r, owner, no_other, d)?;
    assert_eq!(resolved.review_view(c, r, owner)?.phase, Phase::Decided(d));
    Ok(())
}

#[test]
fn clarification_is_version_bound_bounded_and_replay_safe() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    let mut a = reviewed(c, o)?;
    for round in 0..MAX_CLARIFICATIONS {
        let q = a.clarify(c, r, g, facts(c, o), Independence::Independent, 5)?;
        assert_eq!(own(q, c)?.phase, OwnPhase::ClarificationRequested);
        let f = filing(round as u64 + 2);
        assert!(matches!(
            q.answer(c, appellant(c), f, rate(c), a.version()),
            Err(Problem::Stale)
        ));
        a = q.answer(c, appellant(c), f, rate(c), q.version())?;
        assert_eq!(
            a.answer(c, appellant(c), f, rate(c), q.version())?
                .version(),
            a.version()
        );
        assert_eq!(own(a, c)?.phase, OwnPhase::UnderReview);
    }
    assert!(matches!(
        a.clarify(c, r, g, facts(c, o), Independence::Independent, 5),
        Err(Problem::Capacity)
    ));
    Ok(())
}

#[test]
fn deleted_or_disputed_evidence_cannot_uphold_or_amend() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = reviewed(c, o)?;
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    for evidence in [Evidence::Missing, Evidence::Deleted, Evidence::Disputed] {
        let f = ReviewFacts {
            evidence,
            ..facts(c, o)
        };
        for verdict in [Verdict::Uphold, Verdict::Amend] {
            assert!(matches!(
                a.resolve(c, r, g, f, decision(c, verdict)),
                Err(Problem::Coverage)
            ));
        }
        let cancelled = a.resolve(c, r, g, f, decision(c, Verdict::Revoke))?;
        assert_eq!(own(cancelled, c)?.phase, OwnPhase::Revoked);
    }
    Ok(())
}

#[test]
fn original_is_immutable_and_latest_policy_is_used_for_review() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = reviewed(c, o)?;
    let later = Current {
        policy_revision: 2,
        now: 110,
        ..c
    };
    let (r, g) = auth(later, 100, Capability::ReviewAppeals);
    let changed = Original { revision: 2, ..o };
    assert!(matches!(
        a.resolve(
            later,
            r,
            g,
            facts(later, changed),
            decision(later, Verdict::Revoke)
        ),
        Err(Problem::Stale)
    ));
    let resolved = a.resolve(
        later,
        r,
        g,
        facts(later, o),
        decision(later, Verdict::Revoke),
    )?;
    assert_eq!(resolved.review_view(later, r, g)?.original, o);
    assert_eq!(
        resolved
            .resolve(
                later,
                r,
                g,
                facts(later, o),
                decision(later, Verdict::Revoke)
            )?
            .version(),
        resolved.version()
    );
    assert!(matches!(
        resolved.resolve(
            later,
            r,
            g,
            facts(later, o),
            decision(later, Verdict::Uphold)
        ),
        Err(Problem::Closed)
    ));
    Ok(())
}

#[test]
fn shared_derived_measure_routes_review_without_global_revocation() -> Result<(), Problem> {
    let c = current(100);
    let o = Original {
        shared_derived: true,
        ..original(c, Measure::Warning)
    };
    let a = revoked(c, o)?;
    assert!(own(a, c)?.central_review_needed);
    assert_eq!(own(a, c)?.recovery, OwnRecovery::Pending);
    Ok(())
}

fn effect(c: Current, o: Original) -> EffectFacts {
    let (state, existing) = match o.measure {
        Measure::Ban { sanction_id } => (
            MemberState::Banned,
            ExistingSanction::Local {
                id: sanction_id,
                kind: SanctionKind::Ban,
            },
        ),
        Measure::Mute { sanction_id } => (
            MemberState::Restricted,
            ExistingSanction::Local {
                id: sanction_id,
                kind: SanctionKind::Mute,
            },
        ),
        _ => (MemberState::Regular, ExistingSanction::None),
    };
    EffectFacts {
        decision_id: o.decision_id,
        original_revision: o.revision,
        policy_revision: c.policy_revision,
        target: TargetFacts {
            community: c.community,
            subject: o.subject,
            revision: 2,
            observed_at: c.now,
            valid_until: c.now + 10,
            state,
            existing,
            message: None,
            bot_rights: Rights {
                send: true,
                delete: false,
                restrict: true,
            },
        },
        effect: OriginalEffect::Confirmed,
        complete: true,
        ownership_verified: true,
        other_active_restriction: false,
    }
}

#[test]
fn accepted_appeal_is_not_unban_and_current_exact_ownership_is_required() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Ban { sanction_id: 5 });
    let a = revoked(c, o)?;
    let (r, g) = auth(c, 100, Capability::Restore);
    let f = effect(c, o);
    assert_eq!(own(a, c)?.recovery, OwnRecovery::Pending);
    assert_eq!(
        a.plan_recovery(c, r, g, f),
        Ok(Plan::Review(RecoveryKind::UnbanOnlyIfBanned))
    );
    for changed in [
        EffectFacts {
            ownership_verified: false,
            ..f
        },
        EffectFacts {
            other_active_restriction: true,
            ..f
        },
        EffectFacts {
            target: TargetFacts {
                existing: ExistingSanction::External,
                ..f.target
            },
            ..f
        },
        EffectFacts {
            target: TargetFacts {
                existing: ExistingSanction::Local {
                    id: 6,
                    kind: SanctionKind::Ban,
                },
                ..f.target
            },
            ..f
        },
        EffectFacts {
            target: TargetFacts {
                state: MemberState::Regular,
                ..f.target
            },
            ..f
        },
        EffectFacts {
            target: TargetFacts {
                bot_rights: Rights::default(),
                ..f.target
            },
            ..f
        },
    ] {
        assert_eq!(a.plan_recovery(c, r, g, changed), Ok(Plan::Manual));
    }
    assert_eq!(
        a.plan_recovery(
            c,
            r,
            g,
            EffectFacts {
                original_revision: 2,
                ..f
            }
        ),
        Err(Problem::Stale)
    );
    assert!(matches!(
        a.plan_recovery(
            c,
            r,
            Grant {
                rights: Rights::default(),
                ..g
            },
            f
        ),
        Err(Problem::Access(_))
    ));
    Ok(())
}

#[test]
fn unknown_recovery_never_retries_and_receipts_are_correlated() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Ban { sanction_id: 5 });
    let a = revoked(c, o)?;
    let (r, g) = auth(c, 100, Capability::Restore);
    let f = effect(c, o);
    let acting = a.record_manual_attempt(c, r, g, f, 20)?;
    assert_eq!(own(acting, c)?.recovery, OwnRecovery::Pending);
    assert!(matches!(
        acting.record_manual_attempt(c, r, g, f, 21),
        Err(Problem::WrongPhase)
    ));
    assert!(matches!(
        acting.record_receipt(c, 21, Receipt::Confirmed),
        Err(Problem::Conflict)
    ));
    for (receipt, expected) in [
        (Receipt::Unknown, OwnRecovery::ExternalUnknown),
        (Receipt::Rejected, OwnRecovery::ExternalRejected),
        (Receipt::Confirmed, OwnRecovery::ExternalConfirmed),
    ] {
        let finished = acting.record_receipt(c, 20, receipt)?;
        assert_eq!(own(finished, c)?.recovery, expected);
        assert_eq!(
            finished.record_receipt(c, 20, receipt)?.version(),
            finished.version()
        );
        assert!(matches!(
            finished.record_manual_attempt(c, r, g, f, 21),
            Err(Problem::WrongPhase)
        ));
    }
    Ok(())
}

#[test]
fn pending_original_effect_requires_confirmed_cancellation() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Ban { sanction_id: 5 });
    let a = revoked(c, o)?;
    let (r, g) = auth(c, 100, Capability::Restore);
    let pending = EffectFacts {
        effect: OriginalEffect::Pending,
        ..effect(c, o)
    };
    assert_eq!(
        a.plan_recovery(c, r, g, pending),
        Ok(Plan::CancelOriginalIntent)
    );
    assert!(matches!(
        a.settle_without_restoration(c, r, g, pending),
        Err(Problem::WrongPhase)
    ));
    let cancelled = a.settle_without_restoration(
        c,
        r,
        g,
        EffectFacts {
            effect: OriginalEffect::CancelledBeforeDispatch,
            ..pending
        },
    )?;
    assert_eq!(
        own(cancelled, c)?.recovery,
        OwnRecovery::CancelledBeforeDispatch
    );
    let unknown = a.settle_without_restoration(
        c,
        r,
        g,
        EffectFacts {
            effect: OriginalEffect::Unknown,
            ..pending
        },
    )?;
    assert_eq!(own(unknown, c)?.recovery, OwnRecovery::ManualReview);
    Ok(())
}

#[test]
fn mute_requires_manual_baseline_and_delete_or_kick_is_not_restored() -> Result<(), Problem> {
    let c = current(100);
    let (r, g) = auth(c, 100, Capability::Restore);
    let o = original(c, Measure::Mute { sanction_id: 5 });
    let a = revoked(c, o)?;
    assert_eq!(
        a.plan_recovery(c, r, g, effect(c, o)),
        Ok(Plan::Review(RecoveryKind::ReviewMuteBaseline))
    );
    for measure in [Measure::Delete, Measure::Kick] {
        let o = original(c, measure);
        let a = revoked(c, o)?.settle_without_restoration(c, r, g, effect(c, o))?;
        assert_eq!(own(a, c)?.recovery, OwnRecovery::NotRestorable);
    }
    Ok(())
}

#[test]
fn amendment_is_not_an_automatic_replacement_sanction() -> Result<(), Problem> {
    let c = current(100);
    let o = original(c, Measure::Mute { sanction_id: 5 });
    let (r, g) = auth(c, 100, Capability::ReviewAppeals);
    let a = reviewed(c, o)?.resolve(c, r, g, facts(c, o), decision(c, Verdict::Amend))?;
    assert_eq!(own(a, c)?.phase, OwnPhase::AmendmentAccepted);
    assert_eq!(own(a, c)?.recovery, OwnRecovery::ManualReview);
    let (r, g) = auth(c, 100, Capability::Restore);
    assert!(matches!(
        a.plan_recovery(c, r, g, effect(c, o)),
        Err(Problem::WrongPhase)
    ));
    Ok(())
}

fn warning(
    c: Current,
    ledger: &complaints::WarningLedger,
    case_id: u64,
    decision_id: u64,
    message_id: i64,
) -> Result<complaints::WarningLedger, complaints::Problem> {
    let object = complaints::Object {
        community: c.community,
        message_id,
    };
    let source = complaints::Source::Observed {
        object,
        revision: 1,
        author: Subject::User(42),
        evidence_id: 1,
    };
    let participant = complaints::Participant {
        community: c.community,
        actor: Subject::User(11),
        policy_revision: c.policy_revision,
        verified: true,
        membership: complaints::Membership::Current,
        observed_at: c.now,
        valid_until: c.now + 10,
    };
    let sub = complaints::Submission {
        id: decision_id,
        object,
        category: complaints::Category::Spam,
        source,
        participant,
    };
    let config = complaints::Config {
        community: c.community,
        policy_revision: c.policy_revision,
        rate_window: 60,
        rate_limit: 3,
    };
    let rate = complaints::Rate {
        community: c.community,
        reporter: 11,
        policy_revision: c.policy_revision,
        at: c.now,
        window: 60,
        accepted: 0,
        complete: true,
    };
    let (r, g) = auth(c, 99, Capability::ReviewReports);
    let case = complaints::Case::create(case_id, config, c, sub, rate)?.start_review(c, r, g)?;
    let evidence = complaints::ReviewEvidence {
        source,
        policy_revision: c.policy_revision,
        observed_at: c.now,
        valid_until: c.now + 10,
        complete: true,
    };
    let proof = case
        .resolve(
            c,
            r,
            g,
            complaints::Decision {
                id: decision_id,
                reason_id: 3,
                reviewer: r.actor,
                policy_revision: c.policy_revision,
                at: c.now,
            },
            complaints::Resolution::Confirm {
                evidence,
                kind: complaints::Violation::Spam,
            },
        )?
        .confirmation(c, r, g)?;
    let (r, g) = auth(c, 99, Capability::Warn);
    ledger.issue(
        c,
        r,
        g,
        proof,
        complaints::WarningPolicy {
            community: c.community,
            revision: c.policy_revision,
            allowed: &[complaints::Violation::Spam],
            lifetime: 200,
            threshold: Some(complaints::Threshold {
                count: 2,
                next: complaints::Measure::ReviewMute,
            }),
        },
    )
}

#[test]
fn accepted_warning_appeal_corrects_exact_ledger_and_cancels_pending_threshold(
) -> Result<(), Problem> {
    let initial = current(90);
    let ledger = complaints::WarningLedger::new(initial.community, Subject::User(42), initial.now)
        .map_err(|_| Problem::Conflict)?;
    let ledger = warning(initial, &ledger, 7, 8, 1).map_err(|_| Problem::Conflict)?;
    let ledger = warning(initial, &ledger, 9, 10, 2).map_err(|_| Problem::Conflict)?;
    let c = current(100);
    let o = original(c, Measure::Warning);
    let a = revoked(c, o)?;
    let (r, g) = auth(c, 100, Capability::ReviewReports);
    assert!(matches!(
        a.correct_warning(
            &ledger,
            c,
            r,
            Grant {
                capabilities: &[Capability::ReviewReports],
                ..g
            }
        ),
        Err(Problem::Access(_))
    ));
    let (done, corrected) = a.correct_warning(&ledger, c, r, g)?;
    let (history, summary) = corrected.review(c, r, g).map_err(|_| Problem::Conflict)?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].state(c.now), complaints::WarningState::Revoked);
    assert_eq!(summary.active, 1);
    assert_eq!(
        summary.reservation.ok_or(Problem::Conflict)?.effect,
        complaints::Effect::Cancelled
    );
    assert_eq!(own(done, c)?.recovery, OwnRecovery::WarningCorrected);
    assert!(matches!(
        done.correct_warning(&corrected, c, r, g),
        Err(Problem::Conflict)
    ));
    Ok(())
}

#[test]
fn wrong_warning_ledger_or_original_decision_cannot_be_corrected() -> Result<(), Problem> {
    let initial = current(90);
    let ledger = complaints::WarningLedger::new(initial.community, Subject::User(42), initial.now)
        .map_err(|_| Problem::Conflict)?;
    let ledger = warning(initial, &ledger, 7, 8, 1).map_err(|_| Problem::Conflict)?;
    let other = complaints::WarningLedger::new(initial.community, Subject::User(43), initial.now)
        .map_err(|_| Problem::Conflict)?;
    let c = current(100);
    let (r, g) = auth(c, 100, Capability::ReviewReports);
    let o = original(c, Measure::Warning);
    let a = revoked(c, o)?;
    assert!(matches!(
        a.correct_warning(&other, c, r, g),
        Err(Problem::Conflict)
    ));
    let wrong = revoked(c, Original { case_id: 9, ..o })?;
    assert!(matches!(
        wrong.correct_warning(&ledger, c, r, g),
        Err(Problem::Conflict)
    ));
    Ok(())
}
