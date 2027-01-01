use super::*;
use crate::guard::policy::{Community, Current, ListResult};
use crate::guard::{
    coordinator::Check, filters, flood, repeat, scam, spam, ActorStatus, AuthoritySnapshot,
    Disposition, Evidence, MessageKey, MessageKind, Mode, Modes, ObservationKey, Policy, Reason,
    Sender,
};
use panda_core::{delivery::Endpoint, inbox::Update, Environment, Profile, Scope};
use serde_json::{json, Value};
use std::num::NonZeroU64;

fn nz(n: u64) -> Result<NonZeroU64, Problem> {
    NonZeroU64::new(n).ok_or(Problem::Malformed)
}

fn binding(now: u64) -> Binding {
    Binding {
        partition: Partition {
            endpoint: Endpoint {
                scope: Scope {
                    profile: Profile::Promo,
                    environment: Environment::Test,
                },
                bot_id: NonZeroU64::MIN,
            },
            chat_id: -100,
            binding_revision: NonZeroU64::MIN,
        },
        now,
        observed_at: now,
        valid_until: now + 10,
        verified: true,
        connected: true,
        only_test_chat: Some(-100),
    }
}

fn update(id: u64, event: Value) -> Result<Update, Problem> {
    let mut value = event;
    value["update_id"] = json!(id);
    Ok(Update {
        id,
        payload: serde_json::to_vec(&value).map_err(|_| Problem::Malformed)?,
    })
}

fn row<'a>(b: Binding, u: &'a Update) -> Result<Committed<'a>, Problem> {
    Ok(Committed {
        key: RowKey {
            partition: b.partition,
            inbox_id: nz(u.id + 100)?,
            claim_generation: NonZeroU64::MIN,
            update_id: u.id,
        },
        update: u,
        lease_observed_at: b.now,
        lease_valid_until: b.now + 10,
        committed_and_claimed: true,
    })
}

fn msg(id: i64, at: u64, text: &str) -> Value {
    json!({
        "message_id":id, "date":at, "chat":{"id":-100,"type":"supergroup"},
        "from":{"id":42,"is_bot":false}, "text":text
    })
}

fn decode_value(b: Binding, id: u64, event: Value) -> Result<Decoded, Problem> {
    let u = update(id, event)?;
    decode(row(b, &u)?, b)
}

fn message(d: &Decoded) -> Result<&Message, Problem> {
    match d.event() {
        Event::Message(m) => Ok(m),
        _ => Err(Problem::Coverage),
    }
}

fn processor(b: Binding) -> Result<Processor, Problem> {
    Processor::new(
        b.partition,
        flood::Limits {
            communities: 1,
            events_per_community: 64,
            album_members: 4,
        },
        repeat::Limits {
            communities: 1,
            records_per_chat: 32,
        },
    )
}

fn community(b: Binding) -> Community {
    Community {
        scope: b.partition.endpoint.scope,
        chat_id: b.partition.chat_id,
    }
}

fn revision(b: Binding, d: &Decoded, n: u64) -> Result<Revision, Problem> {
    let m = message(d)?;
    Ok(Revision {
        row: d.key(),
        message_id: m.id(),
        sender: m.sender(),
        revision: n,
        published_at: m.published_at(),
        revision_at: m.revision_at(),
        observed_at: b.now,
        valid_until: b.now + 10,
        state: RevisionState::Current,
    })
}

fn evaluation<'a>(b: Binding, d: &Decoded, revision: Revision) -> Evaluation<'a> {
    let c = community(b);
    let p = Policy {
        scope: c.scope,
        chat_id: c.chat_id,
        revision: 1,
        enabled: true,
        modes: Modes {
            link_word: Mode::Automatic,
            ..Modes::default()
        },
    };
    Evaluation {
        binding: b,
        row: d.key(),
        current: Current {
            community: c,
            policy_revision: 1,
            grant_revision: 1,
            now: b.now,
            connected: true,
            enabled: true,
        },
        policy: p,
        authority: AuthoritySnapshot {
            observation: ObservationKey {
                message: MessageKey {
                    scope: c.scope,
                    chat_id: c.chat_id,
                    message_id: revision.message_id,
                },
                update_id: d.key().update_id,
                revision: revision.revision,
            },
            policy_revision: 1,
            community_verified: true,
            actor_status: ActorStatus::VerifiedRegularUser,
            can_delete: true,
            within_delete_window: true,
        },
        observed_at: b.now,
        valid_until: b.now + 10,
        continuous: true,
        lists: Lists {
            flood: ListResult::NoMatch,
            repetition: ListResult::NoMatch,
            scam: ListResult::NoMatch,
            links: ListResult::NoMatch,
            spam: ListResult::NoMatch,
        },
        approved_publication: false,
        verified_handle: None,
        scam_incident: None,
        flood: None,
        repeat: None,
        scam: None,
        filters: None,
        spam: None,
        newcomer_links_required: false,
    }
}

fn rules(b: Binding) -> Result<filters::Rules, Problem> {
    filters::Rules::compile(
        community(b),
        1,
        &[filters::Rule {
            id: 8,
            pattern: filters::Pattern::Host("deny.example"),
            effect: filters::Effect::Deny,
        }],
    )
    .map_err(|_| Problem::Coverage)
}

fn link_msg(id: i64, at: u64) -> Value {
    let mut m = msg(id, at, "📚 читать");
    m["entities"] =
        json!([{"type":"text_link","offset":3,"length":6,"url":"https://deny.example/"}]);
    m
}

#[test]
fn actual_json_to_filter_to_coordinator() -> Result<(), Problem> {
    let b = binding(100);
    let d = decode_value(b, 5, json!({"message":link_msg(1,100)}))?;
    let r = revision(b, &d, 1)?;
    let rules = rules(b)?;
    let p = processor(b)?.evaluate(
        &d,
        r,
        Evaluation {
            filters: Some(&rules),
            ..evaluation(b, &d, r)
        },
    )?;
    assert_eq!(p.result.decision.disposition, Disposition::DeleteCandidate);
    assert_eq!(p.result.decision.findings.len(), 1);
    assert_eq!(
        p.result.decision.findings[0].evidence,
        Evidence::ExplicitRule(8)
    );
    assert!(p.result.incomplete.is_empty());
    assert!(p.key.partition == b.partition);
    assert!(p.row == d.key());
    Ok(())
}

#[test]
fn entity_offsets_unknown_types_and_oversize_do_not_become_clean() -> Result<(), Problem> {
    let b = binding(100);
    let rules = rules(b)?;
    for entity in [
        json!({"type":"text_link","offset":1,"length":1,"url":"https://deny.example/"}),
        json!({"type":"unknown_entity","offset":3,"length":6}),
        json!({"type":"text_link","offset":3,"length":99,"url":"https://deny.example/"}),
    ] {
        let mut m = link_msg(1, 100);
        m["entities"] = json!([entity]);
        let d = decode_value(b, 5, json!({"message":m}))?;
        assert!(!message(&d)?.complete());
        let r = revision(b, &d, 1)?;
        let p = processor(b)?.evaluate(
            &d,
            r,
            Evaluation {
                filters: Some(&rules),
                ..evaluation(b, &d, r)
            },
        )?;
        assert_eq!(p.result.decision.disposition, Disposition::Deferred);
        assert!(p.result.incomplete.contains(&Check::LinksAndWords));
    }
    let too_large = Update {
        id: 5,
        payload: vec![0; MAX_UPDATE_BYTES + 1],
    };
    assert!(matches!(decode(row(b, &too_large)?, b), Err(Problem::Size)));
    Ok(())
}

#[test]
fn endpoint_binding_claim_and_test_chat_are_fenced() -> Result<(), Problem> {
    let b = binding(100);
    let u = update(5, json!({"message":msg(1,100,"book")}))?;
    let mut other = b;
    other.partition.endpoint.bot_id = nz(2)?;
    assert!(matches!(decode(row(b, &u)?, other), Err(Problem::Binding)));
    other = b;
    other.partition.binding_revision = nz(2)?;
    assert!(matches!(decode(row(b, &u)?, other), Err(Problem::Binding)));
    other = b;
    other.partition.endpoint.scope.profile = Profile::Admin;
    assert!(matches!(
        decode(row(other, &u)?, other),
        Err(Problem::Binding)
    ));
    other = b;
    other.only_test_chat = Some(-200);
    assert!(matches!(
        decode(row(other, &u)?, other),
        Err(Problem::Binding)
    ));
    assert!(matches!(
        decode(
            Committed {
                committed_and_claimed: false,
                ..row(b, &u)?
            },
            b
        ),
        Err(Problem::Uncommitted)
    ));
    assert!(matches!(
        decode(
            Committed {
                lease_valid_until: 100,
                ..row(b, &u)?
            },
            b
        ),
        Err(Problem::Stale)
    ));
    let mut foreign = msg(1, 100, "book");
    foreign["chat"]["id"] = json!(-200);
    assert!(matches!(
        decode_value(b, 5, json!({"message":foreign})),
        Err(Problem::ForeignChat)
    ));
    Ok(())
}

#[test]
fn message_revision_and_replay_are_authoritative_not_edit_time_or_update_id() -> Result<(), Problem>
{
    let b = binding(100);
    let d = decode_value(b, 5, json!({"message":link_msg(1,100)}))?;
    let r = revision(b, &d, 1)?;
    let rules = rules(b)?;
    let mut processor = processor(b)?;
    let first = processor.evaluate(
        &d,
        r,
        Evaluation {
            filters: Some(&rules),
            ..evaluation(b, &d, r)
        },
    )?;
    assert!(matches!(
        processor.evaluate(
            &d,
            Revision {
                state: RevisionState::AlreadyProcessed,
                ..r
            },
            evaluation(b, &d, r)
        ),
        Err(Problem::Replay)
    ));
    assert!(matches!(
        processor.evaluate(
            &d,
            Revision {
                state: RevisionState::Superseded,
                ..r
            },
            evaluation(b, &d, r)
        ),
        Err(Problem::Superseded)
    ));
    assert!(matches!(
        processor.evaluate(
            &d,
            Revision {
                sender: Sender::User(43),
                ..r
            },
            evaluation(b, &d, r)
        ),
        Err(Problem::Revision)
    ));
    let later = binding(101);
    let mut edited = msg(1, 100, "a normal book");
    edited["edit_date"] = json!(101);
    let d2 = decode_value(later, 6, json!({"edited_message":edited}))?;
    assert_eq!(message(&d2)?.kind(), MessageKind::EditedText);
    let r2 = revision(later, &d2, 2)?;
    let second = processor.evaluate(
        &d2,
        r2,
        Evaluation {
            filters: Some(&rules),
            ..evaluation(later, &d2, r2)
        },
    )?;
    assert_eq!(second.result.decision.disposition, Disposition::NoSignal);
    assert!(first.key != second.key);
    assert!(matches!(
        processor.evaluate(&d2, r, evaluation(later, &d2, r2)),
        Err(Problem::Binding)
    ));
    Ok(())
}

#[test]
fn forwarded_caption_and_anonymous_sender_never_delete() -> Result<(), Problem> {
    let b = binding(100);
    let rules = rules(b)?;
    for (field, value) in [
        ("sender_chat", json!({"id":-42,"type":"channel"})),
        ("forward_origin", json!({"type":"hidden_user"})),
        ("via_bot", json!({"id":2,"is_bot":true})),
        ("media_group_id", json!("1000")),
    ] {
        let mut m = link_msg(1, 100);
        m[field] = value;
        let d = decode_value(b, 5, json!({"message":m}))?;
        if field == "sender_chat" {
            assert_eq!(message(&d)?.sender(), Sender::Chat(-42));
        }
        let r = revision(b, &d, 1)?;
        let p = processor(b)?.evaluate(
            &d,
            r,
            Evaluation {
                filters: Some(&rules),
                ..evaluation(b, &d, r)
            },
        )?;
        assert_ne!(p.result.decision.disposition, Disposition::DeleteCandidate);
    }
    let caption = json!({
        "message_id":1,"date":90,"edit_date":100,"chat":{"id":-100,"type":"supergroup"},
        "from":{"id":42,"is_bot":false},"caption":"book","caption_entities":[{"type":"text_link","offset":0,"length":4,"url":"https://deny.example/"}]
    });
    let d = decode_value(b, 5, json!({"edited_message":caption}))?;
    assert_eq!(message(&d)?.kind(), MessageKind::EditedCaption);
    let r = revision(b, &d, 2)?;
    let p = processor(b)?.evaluate(
        &d,
        r,
        Evaluation {
            filters: Some(&rules),
            ..evaluation(b, &d, r)
        },
    )?;
    assert_eq!(p.result.decision.disposition, Disposition::DeleteCandidate);
    Ok(())
}

#[test]
fn service_private_callback_and_unknown_events_are_separate_routes() -> Result<(), Problem> {
    let b = binding(100);
    let mut service = msg(1, 100, "book");
    service
        .as_object_mut()
        .ok_or(Problem::Malformed)?
        .remove("text");
    service["new_chat_members"] = json!([{"id":42,"is_bot":false}]);
    let d = decode_value(b, 5, json!({"message":service}))?;
    assert_eq!(message(&d)?.kind(), MessageKind::Service);
    let r = revision(b, &d, 1)?;
    assert_eq!(
        processor(b)?
            .evaluate(&d, r, evaluation(b, &d, r))?
            .result
            .decision
            .disposition,
        Disposition::Ignored
    );
    let mut private = msg(1, 100, "book");
    private["chat"] = json!({"id":42,"type":"private"});
    assert_eq!(
        decode_value(b, 5, json!({"message":private}))?.route(),
        Route::OtherProfileFeature
    );
    assert_eq!(
        decode_value(b, 5, json!({"callback_query":{"data":"guard:fake"}}))?.route(),
        Route::CallbackResolver
    );
    assert_eq!(
        decode_value(b, 5, json!({"future_update":{}}))?.route(),
        Route::Unsupported
    );
    assert_eq!(
        decode_value(b, 5, json!({"poll_answer":{}}))?.route(),
        Route::OtherProfileFeature
    );
    Ok(())
}

#[test]
fn join_request_contact_is_not_membership_or_authority() -> Result<(), Problem> {
    let b = binding(100);
    let join = json!({"chat":{"id":-100,"type":"supergroup"},"from":{"id":42,"is_bot":false},"date":99,"user_chat_id":999});
    let d = decode_value(b, 5, json!({"chat_join_request":join}))?;
    assert_eq!(d.route(), Route::JoinRequest);
    match d.event() {
        Event::JoinRequest(request) => assert_eq!(
            *request,
            JoinRequest {
                user: 42,
                at: 99,
                user_chat_id: 999
            }
        ),
        _ => return Err(Problem::Coverage),
    }
    let bad = json!({"chat":{"id":-100,"type":"supergroup"},"from":{"id":42,"is_bot":true},"date":99,"user_chat_id":999});
    assert!(matches!(
        decode_value(b, 5, json!({"chat_join_request":bad})),
        Err(Problem::Malformed)
    ));
    Ok(())
}

#[test]
fn membership_uses_subject_not_initiator_and_checks_own_bot() -> Result<(), Problem> {
    let b = binding(100);
    let change = json!({
        "chat":{"id":-100,"type":"supergroup"},"date":100,"from":{"id":99,"is_bot":false},
        "old_chat_member":{"status":"restricted","is_member":false,"user":{"id":42,"is_bot":false}},
        "new_chat_member":{"status":"member","user":{"id":42,"is_bot":false}}
    });
    let d = decode_value(b, 5, json!({"chat_member":change.clone()}))?;
    match d.event() {
        Event::Membership(m) => {
            assert_eq!(m.actor, Sender::User(99));
            assert_eq!(m.subject, Sender::User(42));
            assert_eq!(m.before, Membership::RestrictedNonMember);
            assert_eq!(m.after, Membership::Member);
        }
        _ => return Err(Problem::Coverage),
    }
    assert!(matches!(
        decode_value(b, 5, json!({"my_chat_member":change.clone()})),
        Err(Problem::Malformed)
    ));
    let mut own = change;
    own["old_chat_member"]["user"] = json!({"id":1,"is_bot":true});
    own["new_chat_member"]["user"] = json!({"id":1,"is_bot":true});
    assert_eq!(
        decode_value(b, 5, json!({"my_chat_member":own}))?.route(),
        Route::BotMembership
    );
    Ok(())
}

#[test]
fn malformed_update_and_ambiguous_variants_are_rejected() -> Result<(), Problem> {
    let b = binding(100);
    let u = Update {
        id: 5,
        payload: br#"{"update_id":6,"message":{}}"#.to_vec(),
    };
    assert!(matches!(decode(row(b, &u)?, b), Err(Problem::Malformed)));
    assert!(matches!(
        decode_value(b, 5, json!({"message":msg(1,100,"book"),"chat_member":{}})),
        Err(Problem::Malformed)
    ));
    let mut m = msg(1, 100, "book");
    m["caption"] = json!("also text");
    assert!(matches!(
        decode_value(b, 5, json!({"message":m})),
        Err(Problem::Malformed)
    ));
    assert!(matches!(
        decode_value(b, 5, json!({"edited_message":msg(1,100,"book")})),
        Err(Problem::Malformed)
    ));
    Ok(())
}

#[test]
fn stale_policy_claim_and_bot_replacement_cannot_reuse_decoded_event() -> Result<(), Problem> {
    let b = binding(100);
    let d = decode_value(b, 5, json!({"message":link_msg(1,100)}))?;
    let r = revision(b, &d, 1)?;
    let mut processor = processor(b)?;
    let expired = binding(110);
    assert!(matches!(
        processor.evaluate(&d, r, evaluation(expired, &d, r)),
        Err(Problem::Stale)
    ));
    let mut c = evaluation(b, &d, r);
    c.current.policy_revision = 2;
    assert!(matches!(processor.evaluate(&d, r, c), Err(Problem::Stale)));
    let mut c = evaluation(b, &d, r);
    c.row.claim_generation = nz(2)?;
    assert!(matches!(
        processor.evaluate(&d, r, c),
        Err(Problem::Binding)
    ));
    let mut replaced = b;
    replaced.partition.binding_revision = nz(2)?;
    let fresh = decode_value(replaced, 5, json!({"message":link_msg(1,100)}))?;
    let revision2 = revision(replaced, &fresh, 1)?;
    assert!(matches!(
        processor.evaluate(&fresh, revision2, evaluation(replaced, &fresh, revision2)),
        Err(Problem::Binding)
    ));
    Ok(())
}

mod detectors;
