use panda_promo::{
    community::{ChatKind, Scope},
    partnerships::{Current, Manager, Offer, PairProof, Party, Purpose, Status},
    polls::{self, Aggregate, Draft, LaunchResult, OptionText, Receipt, Round, RoundKey},
    shared_events::{
        advance, aggregate, contest_result, local_round, ContestResult, Definition, Denial, Event,
        Kind, Participant, Phase, RoundPlacement,
    },
};

const NOW: u64 = 20;

fn party(id: u64) -> Party {
    Party {
        id,
        scope: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -(id as i64) - 100,
        },
        controller: 12 + id as i64,
        revision: 3,
    }
}

fn manager(party: Party) -> Manager {
    Manager {
        party,
        actor_id: party.controller,
        authorized: true,
        confirmed: true,
        observed_at: 10,
        valid_until: 100,
    }
}

fn current(party: Party) -> Current {
    Current {
        party,
        current_registry: true,
        partnerships_enabled: true,
        receive_offers: true,
        observed_at: 10,
        valid_until: 100,
    }
}

fn definition(kind: Kind) -> Definition {
    Definition {
        id: 8,
        revision: 2,
        organizer: party(1),
        kind,
        rules_revision: 3,
        starts_at: 15,
        ends_at: 40,
    }
}

fn participant(definition: Definition, id: u64) -> Participant {
    let party = party(id);
    let partnership = if party == definition.organizer {
        None
    } else {
        let offer = Offer {
            id: id + 10,
            revision: 2,
            from: definition.organizer,
            to: party,
            purpose: Purpose::Events,
            created_at: 1,
            expires_at: 10,
            status: Status::Accepted,
        };
        Some((
            offer,
            PairProof {
                offer,
                from: current(offer.from),
                to: current(offer.to),
                blocked_either_way: false,
            },
        ))
    };
    Participant {
        definition,
        party,
        current: current(party),
        approval: manager(party),
        thread_id: Some(5),
        not_withdrawn: true,
        partnership,
    }
}

fn draft(definition: Definition, party: Party) -> Draft {
    Draft {
        key: RoundKey {
            scope: party.scope,
            thread_id: Some(5),
            session_id: definition.id,
            ordinal: 1,
        },
        definition_revision: definition.rules_revision,
        kind: if definition.kind == Kind::Vote {
            polls::Kind::TranslationVote
        } else {
            polls::Kind::Quiz {
                question_id: 1,
                question_revision: 2,
                correct_option: 2,
            }
        },
        question: "Question".to_owned(),
        options: vec![
            OptionText {
                id: 1,
                text: "One".to_owned(),
            },
            OptionText {
                id: 2,
                text: "Two".to_owned(),
            },
        ],
        explanation: String::new(),
        duration_seconds: 10,
    }
}

fn event(kind: Kind) -> Event {
    Event {
        definition: definition(kind),
        state_revision: 4,
        phase: Phase::Running,
    }
}

fn closed(
    event: Event,
    participant: &Participant,
    counts: &[u64],
    poll_id: &str,
) -> Result<Round, Denial> {
    let value = draft(event.definition, participant.party);
    let round = local_round(event, participant, value.clone(), &value, NOW)?;
    let policy = polls::Policy {
        scope: round.key().scope,
        revision: 3,
        connected: true,
        votes_enabled: true,
        quizzes_enabled: true,
    };
    let auth = polls::Authority {
        key: round.key(),
        round_revision: round.revision(),
        policy_revision: 3,
        actor_id: participant.party.controller,
        can_manage: true,
        can_send_polls: true,
        can_stop_own_poll: true,
        confirmed: true,
        content_permitted: true,
        session_slot_available: true,
        kind: ChatKind::Supergroup,
        observed_at: 15,
        valid_until: 25,
    };
    let sending = round
        .begin(policy, &value, auth, NOW)
        .map_err(Denial::Poll)?;
    let receipt = Receipt {
        poll_id: poll_id.to_owned(),
        message_id: 3,
    };
    let open = sending
        .launch_result(
            sending.key(),
            sending.revision(),
            LaunchResult::Published(&receipt),
        )
        .map_err(Denial::Poll)?;
    open.accept_aggregate(Aggregate {
        key: open.key(),
        receipt: &receipt,
        sequence: 1,
        voters: counts.iter().sum(),
        options: counts,
        closed: true,
    })
    .map_err(Denial::Poll)
}

fn expected() -> [RoundPlacement; 2] {
    [
        RoundPlacement {
            scope: party(1).scope,
            thread_id: Some(5),
        },
        RoundPlacement {
            scope: party(2).scope,
            thread_id: Some(5),
        },
    ]
}

#[test]
fn event_requires_two_independently_approved_communities_and_exact_cas() -> Result<(), Denial> {
    let definition = definition(Kind::Quiz);
    let value = Event {
        definition,
        state_revision: 1,
        phase: Phase::Draft,
    };
    let organizer = manager(definition.organizer);
    let first = participant(definition, 1);
    let second = participant(definition, 2);
    let proposed = advance(value, value, Phase::Proposed, organizer, &[], 12)?;
    assert_eq!(
        advance(proposed, proposed, Phase::Approved, organizer, &[first], 12),
        Err(Denial::Insufficient)
    );
    let approved = advance(
        proposed,
        proposed,
        Phase::Approved,
        organizer,
        &[first, second],
        12,
    )?;
    assert_eq!(
        advance(
            approved,
            proposed,
            Phase::Scheduled,
            organizer,
            &[first, second],
            12
        ),
        Err(Denial::Stale)
    );
    let scheduled = advance(
        approved,
        approved,
        Phase::Scheduled,
        organizer,
        &[first, second],
        12,
    )?;
    let running = advance(
        scheduled,
        scheduled,
        Phase::Running,
        organizer,
        &[first, second],
        NOW,
    )?;
    assert_eq!(running.phase, Phase::Running);
    Ok(())
}

#[test]
fn unauthorized_participant_and_changed_rules_cannot_launch_round() {
    let event = event(Kind::Quiz);
    let participant = participant(event.definition, 2);
    let value = draft(event.definition, participant.party);
    let withdrawn = Participant {
        not_withdrawn: false,
        ..participant
    };
    assert_eq!(
        local_round(event, &withdrawn, value.clone(), &value, NOW),
        Err(Denial::Unauthorized)
    );
    let mut changed = value.clone();
    changed.question = "Different".to_owned();
    assert_eq!(
        local_round(event, &participant, changed, &value, NOW),
        Err(Denial::Stale)
    );
    let mut foreign = value.clone();
    foreign.key.scope = party(3).scope;
    assert_eq!(
        local_round(event, &participant, foreign.clone(), &foreign, NOW),
        Err(Denial::WrongScope)
    );
}

#[test]
fn cancellation_stops_future_rounds_without_changing_existing_results() -> Result<(), Denial> {
    let event = event(Kind::Vote);
    let participant = participant(event.definition, 1);
    let round = closed(event, &participant, &[1, 2], "poll-one")?;
    let cancelled = advance(
        event,
        event,
        Phase::Cancelled,
        manager(event.definition.organizer),
        &[],
        NOW,
    )?;
    let value = draft(event.definition, participant.party);
    assert_eq!(
        local_round(cancelled, &participant, value.clone(), &value, NOW),
        Err(Denial::WrongPhase)
    );
    let result = aggregate(cancelled, &value, &expected(), &[&round], true)?;
    assert_eq!(result.votes, Some(3));
    assert_eq!(result.completed_placements, 1);
    assert_eq!(result.unavailable_placements, 1);
    Ok(())
}

#[test]
fn aggregate_votes_not_unique_people_and_never_treats_absent_as_zero() -> Result<(), Denial> {
    let event = event(Kind::Quiz);
    let one = participant(event.definition, 1);
    let two = participant(event.definition, 2);
    let approved = draft(event.definition, one.party);
    let first = closed(event, &one, &[1, 2], "poll-one")?;
    let second = closed(event, &two, &[3, 4], "poll-two")?;
    let value = aggregate(event, &approved, &expected(), &[&first, &second], true)?;
    assert_eq!(value.votes, Some(10));
    assert_eq!(value.options, Some(vec![4, 6]));
    assert_eq!(value.unavailable_placements, 0);
    let unavailable = aggregate(event, &approved, &expected(), &[], true)?;
    assert_eq!(unavailable.votes, None);
    assert_eq!(unavailable.options, None);
    assert_eq!(unavailable.unavailable_placements, 2);
    assert_eq!(
        aggregate(event, &approved, &expected(), &[&first], false),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn duplicate_poll_receipts_and_incompatible_questions_are_rejected() -> Result<(), Denial> {
    let event = event(Kind::Quiz);
    let one = participant(event.definition, 1);
    let two = participant(event.definition, 2);
    let mut approved = draft(event.definition, one.party);
    let first = closed(event, &one, &[1, 2], "poll-one")?;
    let second = closed(event, &two, &[3, 4], "poll-one")?;
    assert_eq!(
        aggregate(event, &approved, &expected(), &[&first, &second], true),
        Err(Denial::Duplicate)
    );
    approved.options.swap(0, 1);
    assert_eq!(
        aggregate(event, &approved, &expected(), &[&first], true),
        Err(Denial::Incompatible)
    );
    Ok(())
}

#[test]
fn expired_window_and_local_withdrawal_block_new_rounds() {
    let event = event(Kind::Vote);
    let participant = participant(event.definition, 2);
    let value = draft(event.definition, participant.party);
    assert_eq!(
        local_round(event, &participant, value.clone(), &value, 35),
        Err(Denial::OutsideWindow)
    );
    let withdrawn = Participant {
        not_withdrawn: false,
        ..participant
    };
    assert_eq!(
        local_round(event, &withdrawn, value.clone(), &value, NOW),
        Err(Denial::Unauthorized)
    );
}

#[test]
fn contest_result_is_manual_organizer_only_after_completion() -> Result<(), Denial> {
    let event = event(Kind::Contest);
    let result = ContestResult {
        definition: event.definition,
        result_revision: 2,
        public_result_id: 7,
    };
    assert_eq!(
        contest_result(event, manager(event.definition.organizer), result, 40),
        Err(Denial::WrongPhase)
    );
    let completed = advance(
        event,
        event,
        Phase::Completed,
        manager(event.definition.organizer),
        &[],
        40,
    )?;
    assert_eq!(
        contest_result(completed, manager(party(2)), result, 40),
        Err(Denial::Unauthorized)
    );
    assert_eq!(
        contest_result(completed, manager(event.definition.organizer), result, 40)?,
        result
    );
    Ok(())
}
