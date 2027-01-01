use super::*;
use crate::guard::policy::{Community, ListResult};
use panda_core::{Environment, Profile, Scope};

struct TestVerifier(Verdict);

impl Verify for TestVerifier {
    fn check(&self, _: Key, _: Round, _: u8) -> Verdict {
        self.0
    }
}

fn round(n: u8, choices: u8) -> Round {
    Round {
        handle: Handle([n; 16]),
        choices,
    }
}

fn fixture() -> (Config, Live) {
    let community = Community {
        scope: Scope {
            profile: Profile::Promo,
            environment: Environment::Test,
        },
        chat_id: -100,
    };
    let config = Config {
        revision: 1,
        kind: Kind::Math,
        attempts: 5,
        timeout: 60,
    };
    let live = Live {
        key: Key {
            community,
            user: 42,
            episode: 1,
            flow: Flow::Request,
        },
        policy_revision: 1,
        now: 100,
        episode_started: 90,
        observed_at: 99,
        valid_until: 500,
        connected: true,
        enabled: true,
        verified: true,
        continuous: true,
        captcha_list: ListResult::NoMatch,
        admission_list: ListResult::NoMatch,
        supergroup: true,
        can_invite: true,
        can_restrict: true,
        membership: Membership::Pending,
        contact: Contact::Temporary {
            chat: 123,
            until: 390,
        },
        guard_conflict: false,
    };
    (config, live)
}

fn delivered(c: Config, l: Live, r: Round) -> Result<Session, Problem> {
    Session::create(c, l, r)?.delivery(l, r.handle, Delivery::Confirmed { message: 9 })
}

fn answer(l: Live, s: Session, id: u64) -> Callback {
    Callback {
        key: l.key,
        actor: l.key.user,
        inbox_id: id,
        message: 9,
        contact: l.contact,
        handle: s.round().handle,
        choice: 0,
    }
}

#[test]
fn three_kinds_share_lifecycle_and_valid_choice_counts() -> Result<(), Problem> {
    let (mut c, l) = fixture();
    for (kind, choices) in [(Kind::Button, 1), (Kind::Math, 4), (Kind::Graphic, 6)] {
        c.kind = kind;
        let s = delivered(c, l, round(1, choices))?;
        let passed = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
        assert_eq!(passed.status(), Status::Decided(Decision::ApproveRequest));
        assert_eq!(passed.attempts_left(), 4);
    }
    c.kind = Kind::Button;
    assert!(matches!(
        Session::create(c, l, round(1, 2)),
        Err(Problem::Config)
    ));
    c.kind = Kind::Graphic;
    assert!(matches!(
        Session::create(c, l, round(1, 1)),
        Err(Problem::Config)
    ));
    Ok(())
}

#[test]
fn one_attempt_and_five_attempts_are_enforced() -> Result<(), Problem> {
    let (mut c, l) = fixture();
    c.attempts = 1;
    let s = delivered(c, l, round(1, 4))?;
    let failed = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Incorrect))?;
    assert_eq!(failed.status(), Status::Decided(Decision::DeclineRequest));
    assert_eq!(failed.attempts_left(), 0);
    c.attempts = 5;
    let mut s = delivered(c, l, round(1, 4))?;
    for id in 1..=5u8 {
        s = s.answer(
            l,
            answer(l, s, u64::from(id)),
            &TestVerifier(Verdict::Incorrect),
        )?;
        assert_eq!(s.attempts_left(), 5 - id);
        if id < 5 {
            assert_eq!(s.status(), Status::Retry);
            let r = round(id + 1, 4);
            s = s
                .retry(l, r)?
                .delivery(l, r.handle, Delivery::Confirmed { message: 9 })?;
        }
    }
    assert_eq!(s.status(), Status::Decided(Decision::DeclineRequest));
    Ok(())
}

#[test]
fn opaque_callback_is_strictly_bounded() -> Result<(), Problem> {
    let r = round(42, 4);
    for choice in 0..4 {
        let wire = encode(r, choice)?;
        assert_eq!(wire.len(), 37);
        let (handle, decoded) = decode(&wire)?;
        assert!(handle == r.handle);
        assert_eq!(choice, decoded);
    }
    assert_eq!(encode(r, 4), Err(Problem::InvalidCallback));
    for raw in [
        "g1:",
        "g1:00000000000000000000000000000000:0",
        "g1:zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz:1",
        "g1:2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a:9",
        "g1:2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a:é",
    ] {
        assert!(matches!(decode(raw), Err(Problem::InvalidCallback)));
    }
    Ok(())
}

#[test]
fn callback_is_bound_to_actor_community_episode_and_delivery() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let cb = answer(l, s, 1);
    let mut other = cb;
    other.actor = 43;
    assert!(matches!(
        s.answer(l, other, &TestVerifier(Verdict::Correct)),
        Err(Problem::Scope)
    ));
    other = cb;
    other.key.episode += 1;
    assert!(matches!(
        s.answer(l, other, &TestVerifier(Verdict::Correct)),
        Err(Problem::Scope)
    ));
    other = cb;
    other.key.community.chat_id = -200;
    assert!(matches!(
        s.answer(l, other, &TestVerifier(Verdict::Correct)),
        Err(Problem::Scope)
    ));
    other = cb;
    other.contact = Contact::Permanent { chat: 123 };
    assert!(matches!(
        s.answer(l, other, &TestVerifier(Verdict::Correct)),
        Err(Problem::Scope)
    ));
    for other in [
        Callback { message: 8, ..cb },
        Callback {
            handle: round(2, 4).handle,
            ..cb
        },
        Callback { choice: 4, ..cb },
        Callback { inbox_id: 0, ..cb },
    ] {
        assert!(matches!(
            s.answer(l, other, &TestVerifier(Verdict::Correct)),
            Err(Problem::InvalidCallback)
        ));
    }
    assert_eq!(s.attempts_left(), 5);
    Ok(())
}

#[test]
fn retry_rotates_handle_and_replay_cannot_spend_another_attempt() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let cb = answer(l, s, 1);
    let retry = s.answer(l, cb, &TestVerifier(Verdict::Incorrect))?;
    assert!(matches!(
        retry.answer(l, cb, &TestVerifier(Verdict::Incorrect)),
        Err(Problem::Duplicate)
    ));
    assert!(matches!(
        retry.retry(l, round(1, 4)),
        Err(Problem::InvalidRound)
    ));
    let next = retry.retry(l, round(2, 4))?;
    assert!(matches!(
        next.delivery(l, cb.handle, Delivery::Confirmed { message: 9 }),
        Err(Problem::InvalidRound)
    ));
    let pending = next.delivery(l, next.round().handle, Delivery::Confirmed { message: 9 })?;
    assert!(matches!(
        pending.answer(
            l,
            Callback { inbox_id: 2, ..cb },
            &TestVerifier(Verdict::Correct)
        ),
        Err(Problem::InvalidCallback)
    ));
    assert_eq!(pending.attempts_left(), 4);
    assert_eq!(pending.deadline(), s.deadline());
    assert_eq!(pending.version(), s.version() + 3);
    Ok(())
}

#[test]
fn parallel_proposals_require_same_old_version_cas() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let first = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
    let second = s.answer(l, answer(l, s, 2), &TestVerifier(Verdict::Incorrect))?;
    assert_eq!(first.version(), second.version());
    assert_eq!(first.version(), s.version() + 1);
    assert_ne!(first.status(), second.status());
    assert!(matches!(
        first.answer(l, answer(l, s, 2), &TestVerifier(Verdict::Incorrect)),
        Err(Problem::WrongPhase)
    ));
    Ok(())
}

#[test]
fn correct_answer_is_not_confirmed_admission_and_unknown_is_not_retried() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let passed = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
    let acting = passed.handoff(l, 42)?;
    assert_eq!(
        acting.status(),
        Status::Acting {
            decision: Decision::ApproveRequest,
            attempt: 42
        }
    );
    assert!(matches!(acting.handoff(l, 43), Err(Problem::WrongPhase)));
    assert!(matches!(
        acting.receipt(l, 43, Receipt::Confirmed),
        Err(Problem::Stale)
    ));
    assert_eq!(
        acting.receipt(l, 42, Receipt::Confirmed)?.status(),
        Status::Confirmed(Decision::ApproveRequest)
    );
    let unknown = acting.receipt(l, 42, Receipt::Unknown)?;
    assert_eq!(unknown.status(), Status::Manual);
    assert!(matches!(unknown.handoff(l, 43), Err(Problem::WrongPhase)));
    assert_eq!(unknown.reconcile(l)?.status(), Status::Manual);
    Ok(())
}

#[test]
fn timeout_only_classifies_delivered_and_current_challenge() -> Result<(), Problem> {
    let (c, mut l) = fixture();
    let created = Session::create(c, l, round(1, 4))?;
    let pending = delivered(c, l, round(1, 4))?;
    l.now = 160;
    assert_eq!(created.reconcile(l)?.status(), Status::Manual);
    let expired = pending.reconcile(l)?;
    assert_eq!(expired.status(), Status::Decided(Decision::DeclineRequest));
    assert_eq!(
        expired.handoff(l, 1)?.status(),
        Status::Acting {
            decision: Decision::DeclineRequest,
            attempt: 1
        }
    );
    l.now = 191;
    assert_eq!(expired.handoff(l, 1)?.status(), Status::Manual);
    Ok(())
}

#[test]
fn temporary_contact_deadline_and_failure_are_manual_not_failed_answer() -> Result<(), Problem> {
    let (mut c, mut l) = fixture();
    c.timeout = 600;
    let pending = delivered(c, l, round(1, 4))?;
    assert_eq!(pending.deadline(), 390);
    l.now = 390;
    assert_eq!(pending.reconcile(l)?.status(), Status::Manual);
    l.now = 100;
    l.contact = Contact::Temporary {
        chat: 123,
        until: 391,
    };
    assert_eq!(plan(l), Admission::Manual);
    l.contact = Contact::Unavailable;
    assert_eq!(plan(l), Admission::Manual);
    Ok(())
}

#[test]
fn delivery_failure_unknown_and_verifier_unavailable_do_not_spend_attempts() -> Result<(), Problem>
{
    let (c, l) = fixture();
    let r = round(1, 4);
    for receipt in [
        Delivery::Failed,
        Delivery::Unknown,
        Delivery::Confirmed { message: 0 },
    ] {
        let s = Session::create(c, l, r)?.delivery(l, r.handle, receipt)?;
        assert_eq!(s.status(), Status::Manual);
        assert_eq!(s.attempts_left(), 5);
    }
    let pending = delivered(c, l, r)?;
    let unavailable = pending.answer(
        l,
        answer(l, pending, 1),
        &TestVerifier(Verdict::Unavailable),
    )?;
    assert_eq!(unavailable.status(), Status::Manual);
    assert_eq!(unavailable.attempts_left(), 5);
    Ok(())
}

#[test]
fn policy_disable_rights_and_coverage_are_revalidated() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let passed = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
    for live in [
        Live {
            enabled: false,
            ..l
        },
        Live {
            policy_revision: 2,
            ..l
        },
    ] {
        assert_eq!(s.reconcile(live)?.status(), Status::Cancelled);
        assert_eq!(passed.handoff(live, 1)?.status(), Status::Cancelled);
    }
    for live in [
        Live {
            can_invite: false,
            ..l
        },
        Live {
            continuous: false,
            ..l
        },
        Live {
            verified: false,
            ..l
        },
        Live { now: 500, ..l },
        Live {
            guard_conflict: true,
            ..l
        },
    ] {
        assert_eq!(s.reconcile(live)?.status(), Status::Manual);
        assert_eq!(passed.handoff(live, 1)?.status(), Status::Manual);
    }
    Ok(())
}

#[test]
fn external_approval_is_not_a_captcha_pass_or_an_unknown_receipt() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let external = Live {
        membership: Membership::ExternalApproval,
        ..l
    };
    assert_eq!(s.reconcile(external)?.status(), Status::ExternalApproval);
    let passed = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
    let acting = passed.handoff(l, 1)?;
    assert_eq!(acting.reconcile(external)?.status(), Status::Manual);
    assert_eq!(
        acting.receipt(external, 1, Receipt::Unknown)?.status(),
        Status::Manual
    );
    Ok(())
}

#[test]
fn direct_entry_requires_owned_restriction_and_safe_manual_restoration() -> Result<(), Problem> {
    let (c, mut l) = fixture();
    l.key.flow = Flow::Member;
    l.contact = Contact::Group {
        chat: l.key.community.chat_id,
    };
    l.membership = Membership::Regular;
    assert_eq!(plan(l), Admission::RestrictFirst);
    assert!(matches!(
        Session::create(c, l, round(1, 4)),
        Err(Problem::Authority)
    ));
    for membership in [
        Membership::RestrictedOther,
        Membership::Left,
        Membership::Unknown,
        Membership::RestrictedOwned(0),
    ] {
        assert_eq!(plan(Live { membership, ..l }), Admission::Manual);
    }
    assert_eq!(
        plan(Live {
            membership: Membership::Administrator,
            ..l
        }),
        Admission::Exempt
    );
    assert_eq!(
        plan(Live {
            supergroup: false,
            ..l
        }),
        Admission::Manual
    );
    l.membership = Membership::RestrictedOwned(55);
    let s = delivered(c, l, round(1, 4))?;
    let pass = s.answer(l, answer(l, s, 1), &TestVerifier(Verdict::Correct))?;
    assert_eq!(pass.status(), Status::Decided(Decision::ReviewRestore));
    assert!(matches!(pass.handoff(l, 1), Err(Problem::Authority)));
    assert_eq!(
        s.reconcile(Live {
            enabled: false,
            ..l
        })?
        .status(),
        Status::Manual
    );
    assert_eq!(
        s.reconcile(Live {
            membership: Membership::RestrictedOwned(56),
            ..l
        })?
        .status(),
        Status::Manual
    );
    Ok(())
}

#[test]
fn new_episode_cannot_reuse_old_challenge_and_old_clock_is_rejected() -> Result<(), Problem> {
    let (c, mut l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    l.key.episode += 1;
    assert!(matches!(s.reconcile(l), Err(Problem::Scope)));
    l.key.episode -= 1;
    l.now -= 1;
    assert!(matches!(s.reconcile(l), Err(Problem::Stale)));
    Ok(())
}

#[test]
fn native_queue_has_strict_ten_second_deadline_and_no_foreign_guard() {
    let (_, mut l) = fixture();
    assert_eq!(native_queue(l, 1, 95), Native::QueueBefore(105));
    l.now = 105;
    assert_eq!(native_queue(l, 1, 95), Native::Manual);
    l.now = 100;
    assert_eq!(native_queue(l, 0, 95), Native::Manual);
    assert_eq!(native_queue(l, 1, 101), Native::Manual);
    l.guard_conflict = true;
    assert_eq!(native_queue(l, 1, 95), Native::Manual);
}

#[test]
fn local_exemption_does_not_automatically_approve_and_conflict_is_manual() -> Result<(), Problem> {
    let (c, l) = fixture();
    let s = delivered(c, l, round(1, 4))?;
    let exempt = Live {
        captcha_list: ListResult::Exempt,
        ..l
    };
    assert_eq!(plan(exempt), Admission::Exempt);
    assert_eq!(s.reconcile(exempt)?.status(), Status::Cancelled);
    let conflict = Live {
        admission_list: ListResult::Conflict,
        ..exempt
    };
    assert_eq!(plan(conflict), Admission::Manual);
    Ok(())
}

#[test]
fn invalid_configuration_is_rejected_without_state_creation() {
    let (c, l) = fixture();
    for config in [
        Config { attempts: 0, ..c },
        Config { attempts: 6, ..c },
        Config { timeout: 0, ..c },
        Config {
            timeout: MAX_TIMEOUT + 1,
            ..c
        },
        Config { revision: 0, ..c },
    ] {
        assert!(matches!(
            Session::create(config, l, round(1, 4)),
            Err(Problem::Config)
        ));
    }
    assert!(matches!(
        Session::create(c, l, round(0, 4)),
        Err(Problem::Config)
    ));
}
