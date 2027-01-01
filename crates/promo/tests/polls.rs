use panda_promo::{
    community::{ChatKind, Scope},
    polls::{
        plan_advance, Aggregate, Authority, Denial, Draft, Kind, LaunchResult, OptionText, Phase,
        Policy, QuizSession, Receipt, Round, RoundKey, MAX_OPTIONS,
    },
};

const NOW: u64 = 20;

fn draft(kind: Kind) -> Draft {
    Draft {
        key: RoundKey {
            scope: Scope {
                environment: 1,
                bot_id: 7,
                chat_id: -100,
            },
            thread_id: Some(5),
            session_id: 2,
            ordinal: 1,
        },
        definition_revision: 3,
        kind,
        question: "Какую книгу выбрать?".to_owned(),
        options: vec![
            OptionText {
                id: 11,
                text: "Первая".to_owned(),
            },
            OptionText {
                id: 12,
                text: "Вторая".to_owned(),
            },
        ],
        explanation: String::new(),
        duration_seconds: 300,
    }
}

fn quiz() -> Kind {
    Kind::Quiz {
        question_id: 8,
        question_revision: 2,
        correct_option: 12,
    }
}

fn policy(round: &Round) -> Policy {
    Policy {
        scope: round.key().scope,
        revision: 4,
        connected: true,
        votes_enabled: true,
        quizzes_enabled: true,
    }
}

fn auth(round: &Round) -> Authority {
    Authority {
        key: round.key(),
        round_revision: round.revision(),
        policy_revision: 4,
        actor_id: 9,
        can_manage: true,
        can_send_polls: true,
        can_stop_own_poll: true,
        confirmed: true,
        content_permitted: true,
        session_slot_available: true,
        kind: ChatKind::Supergroup,
        observed_at: 15,
        valid_until: 25,
    }
}

fn receipt() -> Receipt {
    Receipt {
        poll_id: "native-poll-1".to_owned(),
        message_id: 30,
    }
}

fn launched(kind: Kind) -> Result<Round, Denial> {
    let draft = draft(kind);
    let planned = Round::new(draft.clone())?;
    let sending = planned.begin(policy(&planned), &draft, auth(&planned), NOW)?;
    sending.launch_result(
        sending.key(),
        sending.revision(),
        LaunchResult::Published(&receipt()),
    )
}

fn update<'a>(round: &Round, receipt: &'a Receipt, counts: &'a [u64]) -> Aggregate<'a> {
    Aggregate {
        key: round.key(),
        receipt,
        sequence: 1,
        voters: counts.iter().sum(),
        options: counts,
        closed: true,
    }
}

#[test]
fn option_and_duration_bounds_and_duplicates() {
    let mut value = draft(Kind::TranslationVote);
    value.options[1].text = " первая ".to_owned();
    assert_eq!(Round::new(value), Err(Denial::Invalid));
    let mut value = draft(Kind::TranslationVote);
    value.options[1].id = 11;
    assert_eq!(Round::new(value), Err(Denial::Invalid));
    let mut value = draft(Kind::TranslationVote);
    value.options = vec![value.options[0].clone(); MAX_OPTIONS + 1];
    assert_eq!(Round::new(value), Err(Denial::Invalid));
    let mut value = draft(Kind::TranslationVote);
    value.duration_seconds = 4;
    assert_eq!(Round::new(value), Err(Denial::Invalid));
    let mut value = draft(Kind::TranslationVote);
    value.question = "😀".repeat(151);
    assert_eq!(Round::new(value), Err(Denial::Invalid));
}

#[test]
fn quiz_freezes_version_and_correct_option() -> Result<(), Denial> {
    let value = draft(quiz());
    assert_eq!(value.correct_native_index(), Some(1));
    let round = Round::new(value.clone())?;
    let mut changed = value.clone();
    changed.definition_revision += 1;
    assert_eq!(
        round.begin(policy(&round), &changed, auth(&round), NOW),
        Err(Denial::PreviewChanged)
    );
    changed.kind = Kind::Quiz {
        question_id: 8,
        question_revision: 2,
        correct_option: 999,
    };
    assert_eq!(Round::new(changed), Err(Denial::Invalid));
    Ok(())
}

#[test]
fn launch_requires_explicit_scope_current_rights_and_safe_content() -> Result<(), Denial> {
    let value = draft(quiz());
    let round = Round::new(value.clone())?;
    for changed in [
        Authority {
            can_manage: false,
            ..auth(&round)
        },
        Authority {
            can_send_polls: false,
            ..auth(&round)
        },
        Authority {
            content_permitted: false,
            ..auth(&round)
        },
        Authority {
            session_slot_available: false,
            ..auth(&round)
        },
        Authority {
            confirmed: false,
            ..auth(&round)
        },
    ] {
        assert_eq!(
            round.begin(policy(&round), &value, changed, NOW),
            Err(Denial::Unauthorized)
        );
    }
    let mut disabled = policy(&round);
    disabled.quizzes_enabled = false;
    assert_eq!(
        round.begin(disabled, &value, auth(&round), NOW),
        Err(Denial::Disabled)
    );
    Ok(())
}

#[test]
fn stale_and_cross_scope_launch_is_rejected() -> Result<(), Denial> {
    let value = draft(Kind::TranslationVote);
    let round = Round::new(value.clone())?;
    let mut proof = auth(&round);
    proof.key.scope.chat_id = -200;
    assert_eq!(
        round.begin(policy(&round), &value, proof, NOW),
        Err(Denial::WrongRound)
    );
    proof = auth(&round);
    proof.round_revision += 1;
    assert_eq!(
        round.begin(policy(&round), &value, proof, NOW),
        Err(Denial::StaleRevision)
    );
    assert_eq!(
        round.begin(policy(&round), &value, auth(&round), 25),
        Err(Denial::StaleAuthority)
    );
    Ok(())
}

#[test]
fn unknown_launch_cannot_start_again_or_invent_receipt() -> Result<(), Denial> {
    let value = draft(Kind::TranslationVote);
    let round = Round::new(value.clone())?;
    let sending = round.begin(policy(&round), &value, auth(&round), NOW)?;
    let unknown =
        sending.launch_result(sending.key(), sending.revision(), LaunchResult::Unknown)?;
    assert_eq!(unknown.phase(), Phase::Unknown);
    assert_eq!(
        unknown.begin(policy(&unknown), &value, auth(&unknown), NOW),
        Err(Denial::WrongPhase)
    );
    assert_eq!(
        unknown.accept_aggregate(update(&unknown, &receipt(), &[1, 0])),
        Err(Denial::InvalidReceipt)
    );
    Ok(())
}

#[test]
fn aggregate_is_replacement_not_increment_and_final_tie_is_retained() -> Result<(), Denial> {
    let round = launched(Kind::TranslationVote)?;
    let receipt = receipt();
    let first = round.accept_aggregate(Aggregate {
        closed: false,
        ..update(&round, &receipt, &[3, 0])
    })?;
    assert_eq!(first.winning_options(), Err(Denial::WrongPhase));
    let final_round = first.accept_aggregate(Aggregate {
        sequence: 2,
        ..update(&first, &receipt, &[1, 1])
    })?;
    assert_eq!(final_round.winning_options()?, vec![11, 12]);
    assert_eq!(final_round.totals().map(|t| t.voters), Some(2));
    assert_eq!(final_round.phase(), Phase::Closed);
    assert_eq!(
        final_round.accept_aggregate(Aggregate {
            sequence: 3,
            ..update(&final_round, &receipt, &[2, 1])
        }),
        Err(Denial::WrongPhase)
    );
    Ok(())
}

#[test]
fn zero_votes_no_winner_and_replay_not_counted() -> Result<(), Denial> {
    let round = launched(Kind::TranslationVote)?;
    let receipt = receipt();
    let live = round.accept_aggregate(Aggregate {
        closed: false,
        ..update(&round, &receipt, &[1, 0])
    })?;
    assert_eq!(
        live.accept_aggregate(update(&live, &receipt, &[0, 0])),
        Err(Denial::OldAggregate)
    );
    let closed = live.accept_aggregate(Aggregate {
        sequence: 2,
        ..update(&live, &receipt, &[0, 0])
    })?;
    assert!(closed.winning_options()?.is_empty());
    Ok(())
}

#[test]
fn foreign_receipt_and_impossible_aggregate_are_denied() -> Result<(), Denial> {
    let round = launched(Kind::TranslationVote)?;
    let foreign = Receipt {
        message_id: 99,
        ..receipt()
    };
    assert_eq!(
        round.accept_aggregate(update(&round, &foreign, &[1, 1])),
        Err(Denial::InvalidReceipt)
    );
    assert_eq!(
        round.accept_aggregate(update(&round, &receipt(), &[1])),
        Err(Denial::InvalidAggregate)
    );
    assert_eq!(
        round.accept_aggregate(Aggregate {
            voters: 1,
            ..update(&round, &receipt(), &[1, 1])
        }),
        Err(Denial::InvalidAggregate)
    );
    Ok(())
}

#[test]
fn unknown_close_requires_final_native_aggregate_not_retry() -> Result<(), Denial> {
    let round = launched(Kind::TranslationVote)?;
    let closing = round.begin_close(policy(&round), auth(&round), NOW)?;
    let unknown = closing.close_failure(closing.key(), closing.revision(), false)?;
    assert_eq!(unknown.phase(), Phase::Unknown);
    assert_eq!(
        unknown.begin_close(policy(&unknown), auth(&unknown), NOW),
        Err(Denial::WrongPhase)
    );
    let receipt = receipt();
    assert_eq!(
        unknown.accept_aggregate(Aggregate {
            closed: false,
            ..update(&unknown, &receipt, &[1, 0])
        }),
        Err(Denial::WrongPhase)
    );
    let closed = unknown.accept_aggregate(update(&unknown, &receipt, &[1, 0]))?;
    assert_eq!(closed.winning_options()?, vec![11]);
    Ok(())
}

#[test]
fn cancellation_and_stop_rights_are_independent() -> Result<(), Denial> {
    let round = Round::new(draft(Kind::TranslationVote))?;
    let cancelled = round.cancel_planned(policy(&round), auth(&round), NOW)?;
    assert_eq!(cancelled.phase(), Phase::Cancelled);
    let round = launched(Kind::TranslationVote)?;
    let proof = Authority {
        can_stop_own_poll: false,
        ..auth(&round)
    };
    assert_eq!(
        round.begin_close(policy(&round), proof, NOW),
        Err(Denial::Unauthorized)
    );
    let disabled = Policy {
        votes_enabled: false,
        ..policy(&round)
    };
    assert!(round.begin_close(disabled, auth(&round), NOW).is_ok());
    Ok(())
}

#[test]
fn quiz_advances_only_from_confirmed_final_round_and_exact_session() -> Result<(), Denial> {
    let round = launched(quiz())?;
    let session = QuizSession {
        current: round.key(),
        revision: 8,
        round_limit: 2,
        cancelled: false,
    };
    assert_eq!(
        plan_advance(session, 8, &round, policy(&round), auth(&round), NOW),
        Err(Denial::WrongPhase)
    );
    let closed = round.accept_aggregate(update(&round, &receipt(), &[2, 3]))?;
    assert_eq!(closed.correct_total()?, 3);
    let next = plan_advance(session, 8, &closed, policy(&closed), auth(&closed), NOW)?;
    assert_eq!(next.next.map(|key| key.ordinal), Some(2));
    assert_eq!(next.next_revision, 9);
    assert_eq!(
        plan_advance(session, 7, &closed, policy(&closed), auth(&closed), NOW),
        Err(Denial::StaleRevision)
    );
    let cancelled = QuizSession {
        cancelled: true,
        ..session
    };
    assert_eq!(
        plan_advance(cancelled, 8, &closed, policy(&closed), auth(&closed), NOW),
        Err(Denial::Disabled)
    );
    let last = QuizSession {
        round_limit: 1,
        ..session
    };
    assert!(
        plan_advance(last, 8, &closed, policy(&closed), auth(&closed), NOW)?
            .next
            .is_none()
    );
    Ok(())
}
