use super::*;
use crate::guard::complaints;
use crate::guard::policy::{
    AccessRequest, Capability, Community, Current, Grant, ListResult, Rights, Role, Subject,
    TelegramStatus,
};
use panda_core::{Environment, Profile, Scope};

fn gov(now: u64, epoch: u64) -> Governance {
    Governance {
        scope: Scope {
            profile: Profile::Promo,
            environment: Environment::Test,
        },
        revision: 1,
        grant_revision: 1,
        epoch,
        minimum_epoch: epoch,
        now,
        observed_at: now,
        valid_until: now + 10,
        approved: true,
        privacy_approved: true,
        retention_approved: true,
        strict_approved: true,
        retention: 1000,
    }
}

fn current(g: Governance, chat_id: i64) -> Current {
    Current {
        community: Community {
            scope: g.scope,
            chat_id,
        },
        policy_revision: 1,
        grant_revision: 1,
        now: g.now,
        connected: true,
        enabled: true,
    }
}

fn consent(g: Governance, chat_id: i64, mode: Mode) -> Consent {
    Consent {
        current: current(g, chat_id),
        governance_revision: g.revision,
        observed_at: g.now,
        valid_until: g.now + 10,
        verified: true,
        owner_approved: true,
        privacy_notice: true,
        publish: true,
        mode,
    }
}

fn central(g: Governance, actor: u64) -> CentralGrant<'static> {
    CentralGrant {
        scope: g.scope,
        actor: Subject::User(actor),
        revision: g.revision,
        grant_revision: g.grant_revision,
        observed_at: g.now,
        valid_until: g.now + 10,
        verified: true,
        privileges: &[Privilege::Review, Privilege::Revoke, Privilege::Erase],
    }
}

fn local(c: Current, actor: u64, capability: Capability) -> (AccessRequest, Grant<'static>) {
    let actor = Subject::User(actor);
    (
        AccessRequest {
            community: c.community,
            actor,
            policy_revision: c.policy_revision,
            grant_revision: c.grant_revision,
            capability,
        },
        Grant {
            community: c.community,
            actor,
            policy_revision: c.policy_revision,
            grant_revision: c.grant_revision,
            observed_at: c.now,
            valid_until: c.now + 10,
            role: Role::Moderator,
            capabilities: &[Capability::ReviewReports, Capability::ReviewShared],
            telegram_status: TelegramStatus::Administrator,
            rights: Rights::default(),
        },
    )
}

fn local_case(
    g: Governance,
    chat: i64,
    violation: complaints::Violation,
    confirmed: bool,
) -> Result<(complaints::Case, SourceFacts), Problem> {
    let c = current(g, chat);
    let object = complaints::Object {
        community: c.community,
        message_id: 5,
    };
    let source = complaints::Source::Observed {
        object,
        revision: 1,
        author: Subject::User(42),
        evidence_id: 6,
    };
    let submission = complaints::Submission {
        id: 1,
        object,
        category: complaints::Category::Spam,
        source,
        participant: complaints::Participant {
            community: c.community,
            actor: Subject::User(11),
            policy_revision: 1,
            verified: true,
            membership: complaints::Membership::Current,
            observed_at: c.now,
            valid_until: c.now + 10,
        },
    };
    let config = complaints::Config {
        community: c.community,
        policy_revision: 1,
        rate_window: 60,
        rate_limit: 3,
    };
    let rate = complaints::Rate {
        community: c.community,
        reporter: 11,
        policy_revision: 1,
        at: c.now,
        window: 60,
        accepted: 0,
        complete: true,
    };
    let evidence = complaints::ReviewEvidence {
        source,
        policy_revision: 1,
        observed_at: c.now,
        valid_until: c.now + 10,
        complete: true,
    };
    let mut case =
        complaints::Case::create(7, config, c, submission, rate).map_err(|_| Problem::Conflict)?;
    if confirmed {
        let (r, grant) = local(c, 99, Capability::ReviewReports);
        case = case
            .start_review(c, r, grant)
            .map_err(|_| Problem::Conflict)?
            .resolve(
                c,
                r,
                grant,
                complaints::Decision {
                    id: 8,
                    reason_id: 9,
                    reviewer: r.actor,
                    policy_revision: 1,
                    at: c.now,
                },
                complaints::Resolution::Confirm {
                    evidence,
                    kind: violation,
                },
            )
            .map_err(|_| Problem::Conflict)?;
    }
    Ok((
        case,
        SourceFacts {
            evidence,
            source_decision: 8,
            incident: 9,
            current_unrevoked: true,
            independent_of_all_sanction_authors: true,
            no_pending_dispute: true,
            individual_abuse_verified: true,
            expires_at: c.now + 100,
        },
    ))
}

fn record(
    g: Governance,
    chat: i64,
    id: u64,
    violation: complaints::Violation,
) -> Result<Record, Problem> {
    let (case, facts) = local_case(g, chat, violation, true)?;
    Record::confirm(
        id,
        g,
        consent(g, chat, Mode::Off),
        central(g, 100),
        &case,
        facts,
        5,
    )
}

fn visit(g: Governance) -> Visit {
    Visit {
        key: VisitKey {
            community: current(g, -200).community,
            subject: Subject::User(42),
            episode: 3,
            event: 4,
        },
        kind: VisitKind::PendingRequest,
        policy_revision: 1,
        observed_at: g.now,
        valid_until: g.now + 10,
        verified_current: true,
        complete: true,
        local_exemption: ListResult::NoMatch,
        can_invite: true,
        private_appeal_available: true,
    }
}

fn query_grant(g: Governance, v: Visit) -> QueryGrant {
    QueryGrant {
        key: v.key,
        policy_revision: v.policy_revision,
        governance_revision: g.revision,
        grant_revision: g.grant_revision,
        epoch: g.epoch,
        observed_at: g.now,
        valid_until: g.now + 10,
        verified: true,
    }
}

fn rate(g: Governance, v: Visit) -> Rate {
    Rate {
        key: v.key,
        policy_revision: v.policy_revision,
        epoch: g.epoch,
        at: g.now,
        window: 60,
        community_count: 1,
        community_limit: 100,
        subject_count: 0,
        subject_limit: 3,
        complete: true,
    }
}

fn permit(g: Governance, mode: Mode, v: Visit) -> Result<Permit, Problem> {
    authorize_lookup(g, consent(g, -200, mode), v, query_grant(g, v), rate(g, v))
}

fn origin(g: Governance, r: &Record, chat: i64) -> Origin<'_> {
    Origin {
        record: r,
        source: consent(g, chat, Mode::Off),
        version: r.version(),
        source_decision: 8,
        epoch: g.epoch,
        observed_at: g.now,
        valid_until: g.now + 10,
        complete: true,
        evidence_available: true,
        dispute_pending: false,
        current_unrevoked: true,
    }
}

fn snapshot<'a>(g: Governance, v: Visit, origins: &'a [Origin<'a>]) -> Snapshot<'a> {
    Snapshot {
        key: v.key,
        policy_revision: v.policy_revision,
        governance_revision: g.revision,
        epoch: g.epoch,
        version: 1,
        observed_at: g.now,
        valid_until: g.now + 10,
        complete: true,
        origins,
    }
}

#[test]
fn no_governance_or_local_consent_no_sharing() -> Result<(), Problem> {
    let g = gov(100, 1);
    let (case, facts) = local_case(g, -100, complaints::Violation::Spam, true)?;
    for disabled in [
        Governance {
            approved: false,
            ..g
        },
        Governance {
            privacy_approved: false,
            ..g
        },
        Governance {
            retention_approved: false,
            ..g
        },
        Governance { retention: 0, ..g },
    ] {
        assert!(matches!(
            permit(disabled, Mode::Inform, visit(disabled)),
            Err(Problem::Disabled)
        ));
        assert!(matches!(
            Record::confirm(
                1,
                disabled,
                consent(disabled, -100, Mode::Off),
                central(disabled, 100),
                &case,
                facts,
                5
            ),
            Err(Problem::Disabled)
        ));
    }
    let source = Consent {
        publish: false,
        ..consent(g, -100, Mode::Off)
    };
    assert!(matches!(
        Record::confirm(1, g, source, central(g, 100), &case, facts, 5),
        Err(Problem::Disabled)
    ));
    let v = visit(g);
    let no_notice = Consent {
        privacy_notice: false,
        ..consent(g, -200, Mode::Inform)
    };
    assert!(matches!(
        authorize_lookup(g, no_notice, v, query_grant(g, v), rate(g, v)),
        Err(Problem::Disabled)
    ));
    assert!(matches!(permit(g, Mode::Off, v), Err(Problem::Disabled)));
    Ok(())
}

#[test]
fn unconfirmed_local_report_and_nonshared_violation_never_create_record() -> Result<(), Problem> {
    let g = gov(100, 1);
    for (kind, confirmed) in [
        (complaints::Violation::Spam, false),
        (complaints::Violation::Harassment, true),
        (complaints::Violation::Other, true),
    ] {
        let (case, facts) = local_case(g, -100, kind, confirmed)?;
        assert!(matches!(
            Record::confirm(
                1,
                g,
                consent(g, -100, Mode::Off),
                central(g, 100),
                &case,
                facts,
                5
            ),
            Err(Problem::Coverage)
        ));
    }
    let (case, facts) = local_case(g, -100, complaints::Violation::Raid, true)?;
    let aggregate = SourceFacts {
        individual_abuse_verified: false,
        ..facts
    };
    assert!(matches!(
        Record::confirm(
            1,
            g,
            consent(g, -100, Mode::Off),
            central(g, 100),
            &case,
            aggregate,
            5
        ),
        Err(Problem::Coverage)
    ));
    Ok(())
}

#[test]
fn central_confirmation_is_separate_and_independent() -> Result<(), Problem> {
    let g = gov(100, 1);
    let (case, facts) = local_case(g, -100, complaints::Violation::Spam, true)?;
    let source = consent(g, -100, Mode::Off);
    for actor in [11, 42, 99] {
        assert!(matches!(
            Record::confirm(1, g, source, central(g, actor), &case, facts, 5),
            Err(Problem::Coverage)
        ));
    }
    for grant in [
        CentralGrant {
            privileges: &[Privilege::Revoke],
            ..central(g, 100)
        },
        CentralGrant {
            verified: false,
            ..central(g, 100)
        },
        CentralGrant {
            grant_revision: 2,
            ..central(g, 100)
        },
    ] {
        assert!(matches!(
            Record::confirm(1, g, source, grant, &case, facts, 5),
            Err(Problem::Authority)
        ));
    }
    let conflicted = SourceFacts {
        independent_of_all_sanction_authors: false,
        ..facts
    };
    assert!(matches!(
        Record::confirm(1, g, source, central(g, 100), &case, conflicted, 5),
        Err(Problem::Authority)
    ));
    let r = Record::confirm(1, g, source, central(g, 100), &case, facts, 5)?;
    assert_eq!(r.status(), Status::Confirmed);
    Ok(())
}

#[test]
fn source_confirmation_requires_current_evidence_and_finite_retention() -> Result<(), Problem> {
    let g = gov(100, 1);
    let (case, facts) = local_case(g, -100, complaints::Violation::Scam, true)?;
    for changed in [
        SourceFacts {
            current_unrevoked: false,
            ..facts
        },
        SourceFacts {
            no_pending_dispute: false,
            ..facts
        },
        SourceFacts {
            evidence: complaints::ReviewEvidence {
                complete: false,
                ..facts.evidence
            },
            ..facts
        },
        SourceFacts {
            evidence: complaints::ReviewEvidence {
                valid_until: 100,
                ..facts.evidence
            },
            ..facts
        },
        SourceFacts {
            source_decision: 99,
            ..facts
        },
        SourceFacts {
            expires_at: 100,
            ..facts
        },
        SourceFacts {
            expires_at: 1200,
            ..facts
        },
    ] {
        assert!(Record::confirm(
            1,
            g,
            consent(g, -100, Mode::Off),
            central(g, 100),
            &case,
            changed,
            5
        )
        .is_err());
    }
    Ok(())
}

#[test]
fn three_modes_yield_minimal_event_bound_outcomes() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Scam)?;
    let origins = [origin(g, &r, -100)];
    let v = visit(g);
    for (mode, expected) in [
        (Mode::Inform, Outcome::Inform(Kind::Scam)),
        (Mode::Enhanced, Outcome::AdditionalCheck(Kind::Scam)),
        (Mode::Strict, Outcome::DeclineCandidate(Kind::Scam)),
    ] {
        let p = permit(g, mode, v)?;
        assert_eq!(evaluate(p, snapshot(g, v, &origins))?.outcome(), expected);
    }
    let p = permit(g, Mode::Strict, v)?;
    assert_eq!(
        evaluate(p, snapshot(g, v, &[]))?.outcome(),
        Outcome::NoSignal
    );
    Ok(())
}

#[test]
fn strict_requires_separate_approval_pending_request_rights_and_appeal_path() -> Result<(), Problem>
{
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Raid)?;
    let origins = [origin(g, &r, -100)];
    let v = visit(g);
    let no_strict = Governance {
        strict_approved: false,
        ..g
    };
    assert!(matches!(
        permit(no_strict, Mode::Strict, v),
        Err(Problem::Disabled)
    ));
    for changed in [
        Visit {
            kind: VisitKind::CurrentMember,
            ..v
        },
        Visit {
            can_invite: false,
            ..v
        },
        Visit {
            private_appeal_available: false,
            ..v
        },
    ] {
        assert_eq!(
            evaluate(
                permit(g, Mode::Strict, changed)?,
                snapshot(g, changed, &origins)
            )?
            .outcome(),
            Outcome::Review(Kind::Raid)
        );
    }
    Ok(())
}

#[test]
fn lookup_requires_exact_verified_event_and_rejects_arbitrary_subject() {
    let g = gov(100, 1);
    let v = visit(g);
    let c = consent(g, -200, Mode::Inform);
    for changed in [
        Visit {
            key: VisitKey {
                subject: Subject::User(43),
                ..v.key
            },
            ..v
        },
        Visit {
            key: VisitKey {
                community: current(g, -300).community,
                ..v.key
            },
            ..v
        },
        Visit {
            key: VisitKey {
                episode: 0,
                ..v.key
            },
            ..v
        },
        Visit {
            key: VisitKey { event: 0, ..v.key },
            ..v
        },
    ] {
        assert!(matches!(
            authorize_lookup(g, c, changed, query_grant(g, v), rate(g, v)),
            Err(Problem::Scope)
        ));
    }
    let unknown = Visit {
        verified_current: false,
        ..v
    };
    assert!(matches!(
        permit(g, Mode::Inform, unknown),
        Err(Problem::Authority)
    ));
    let stale = QueryGrant {
        valid_until: g.now,
        ..query_grant(g, v)
    };
    assert!(matches!(
        authorize_lookup(g, c, v, stale, rate(g, v)),
        Err(Problem::Authority)
    ));
}

#[test]
fn rate_and_local_exemptions_are_checked_before_lookup() {
    let g = gov(100, 1);
    let v = visit(g);
    let c = consent(g, -200, Mode::Strict);
    let grant = query_grant(g, v);
    for blocked in [
        Rate {
            community_count: 100,
            ..rate(g, v)
        },
        Rate {
            subject_count: 3,
            ..rate(g, v)
        },
    ] {
        assert!(matches!(
            authorize_lookup(g, c, v, grant, blocked),
            Err(Problem::RateLimit)
        ));
    }
    let partial = Rate {
        complete: false,
        ..rate(g, v)
    };
    assert!(matches!(
        authorize_lookup(g, c, v, grant, partial),
        Err(Problem::Coverage)
    ));
    let exempt = Visit {
        local_exemption: ListResult::Exempt,
        ..v
    };
    assert!(matches!(
        permit(g, Mode::Strict, exempt),
        Err(Problem::Disabled)
    ));
    let conflict = Visit {
        local_exemption: ListResult::Conflict,
        ..v
    };
    assert!(matches!(
        permit(g, Mode::Strict, conflict),
        Err(Problem::Coverage)
    ));
}

#[test]
fn duplicates_do_not_count_and_conflicting_sources_defer() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let same_incident = record(g, -101, 2, complaints::Violation::Spam)?;
    let conflicting = record(g, -102, 3, complaints::Violation::Scam)?;
    let v = visit(g);
    let p = permit(g, Mode::Strict, v)?;
    let a = origin(g, &r, -100);
    let b = origin(g, &same_incident, -101);
    assert_eq!(
        evaluate(p, snapshot(g, v, &[a, a, b]))?.outcome(),
        Outcome::DeclineCandidate(Kind::Spam)
    );
    assert!(matches!(
        evaluate(p, snapshot(g, v, &[a, origin(g, &conflicting, -102)])),
        Err(Problem::Conflict)
    ));
    let bad = Origin {
        dispute_pending: true,
        ..a
    };
    assert!(matches!(
        evaluate(p, snapshot(g, v, &[a, bad])),
        Err(Problem::Coverage)
    ));
    Ok(())
}

#[test]
fn incomplete_source_optout_missing_evidence_and_stale_version_defer() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let v = visit(g);
    let p = permit(g, Mode::Strict, v)?;
    let o = origin(g, &r, -100);
    for changed in [
        Origin {
            evidence_available: false,
            ..o
        },
        Origin {
            dispute_pending: true,
            ..o
        },
        Origin {
            current_unrevoked: false,
            ..o
        },
        Origin {
            source: Consent {
                publish: false,
                ..o.source
            },
            ..o
        },
        Origin {
            source: Consent {
                current: Current {
                    policy_revision: 2,
                    ..o.source.current
                },
                ..o.source
            },
            ..o
        },
    ] {
        assert!(matches!(
            evaluate(p, snapshot(g, v, &[changed])),
            Err(Problem::Coverage)
        ));
    }
    for changed in [
        Origin { version: 2, ..o },
        Origin {
            complete: false,
            ..o
        },
        Origin {
            source: consent(g, -300, Mode::Off),
            ..o
        },
    ] {
        assert!(matches!(
            evaluate(p, snapshot(g, v, &[changed])),
            Err(Problem::Scope)
        ));
    }
    let empty = Snapshot {
        complete: false,
        ..snapshot(g, v, &[])
    };
    assert!(matches!(evaluate(p, empty), Err(Problem::Coverage)));
    let too_many = vec![o; MAX_RECORDS + 1];
    assert!(matches!(
        evaluate(p, snapshot(g, v, &too_many)),
        Err(Problem::Capacity)
    ));
    Ok(())
}

#[test]
fn expiry_is_exact_and_does_not_assert_safety() -> Result<(), Problem> {
    let g = gov(100, 1);
    let r = record(g, -100, 1, complaints::Violation::Spam)?;
    let later = gov(200, 1);
    let v = visit(later);
    let p = permit(later, Mode::Strict, v)?;
    assert_eq!(
        evaluate(p, snapshot(later, v, &[origin(later, &r, -100)]))?.outcome(),
        Outcome::NoSignal
    );
    Ok(())
}

mod review;
