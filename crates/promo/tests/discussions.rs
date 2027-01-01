use panda_promo::{
    attribution::PublicUsername,
    community::{ChatKind, Scope},
    discussions::{
        correlate_native, plan_crosspost, plan_unlink, public_link, verify, CrosspostProof, Denial,
        ForwardEvent, Mode, NativeLink, PostKey, Proof, Relation, Side, SourcePost, Subject,
        UnlinkProof, UsernameProof,
    },
};

const NOW: u64 = 20;

fn fixture(mode: Mode) -> (Relation, Proof) {
    let group = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    let channel = Scope {
        chat_id: -200,
        ..group
    };
    let relation = Relation {
        id: 8,
        revision: 1,
        subject: Subject::Book(9),
        group,
        channel: Some(channel),
        group_revision: 2,
        channel_revision: Some(3),
        topic_id: None,
        mode,
        public_link_opt_in: true,
        active: true,
    };
    let group = Side {
        scope: group,
        revision: 2,
        kind: ChatKind::Supergroup,
        connected: true,
        authorized: true,
        native_link: if mode == Mode::NativeLinked {
            NativeLink::Linked(channel.chat_id)
        } else {
            NativeLink::Unlinked
        },
        observed_at: 15,
        valid_until: 25,
    };
    let channel = Side {
        scope: channel,
        revision: 3,
        kind: ChatKind::Channel,
        native_link: if mode == Mode::NativeLinked {
            NativeLink::Linked(group.scope.chat_id)
        } else {
            NativeLink::Unlinked
        },
        ..group
    };
    (
        relation,
        Proof {
            relation,
            current_relation: true,
            subject_public: true,
            subject_authorized: true,
            group,
            channel: Some(channel),
            topic_open: true,
        },
    )
}

fn source(relation: Relation) -> Result<SourcePost, Denial> {
    Ok(SourcePost {
        scope: relation.channel.ok_or(Denial::Invalid)?,
        message_id: 10,
        confirmed_own_publication: true,
    })
}

fn event(relation: Relation, source: SourcePost) -> ForwardEvent {
    ForwardEvent {
        group: relation.group,
        origin: source.scope,
        source_message_id: source.message_id,
        group_message_id: 11,
        automatic: true,
    }
}

fn crosspost(relation: Relation, source: SourcePost) -> CrosspostProof {
    CrosspostProof {
        relation,
        key: PostKey {
            channel: source.scope,
            channel_message_id: source.message_id,
            group: relation.group,
        },
        content_revision: 2,
        exact_preview_approved: true,
        group_can_post: true,
        source_current: true,
        observed_at: 15,
        valid_until: 25,
    }
}

#[test]
fn native_pair_needs_both_verified_sides_and_exact_link() -> Result<(), Denial> {
    let (relation, proof) = fixture(Mode::NativeLinked);
    assert!(verify(relation, proof, NOW).is_ok());
    let channel = proof.channel.ok_or(Denial::Invalid)?;
    let relinked = Proof {
        channel: Some(Side {
            native_link: NativeLink::Linked(-300),
            ..channel
        }),
        ..proof
    };
    assert_eq!(verify(relation, relinked, NOW), Err(Denial::NativeMismatch));
    let revoked = Proof {
        group: Side {
            authorized: false,
            ..proof.group
        },
        ..proof
    };
    assert_eq!(verify(relation, revoked, NOW), Err(Denial::Unauthorized));
    let hidden = Proof {
        subject_public: false,
        ..proof
    };
    assert_eq!(verify(relation, hidden, NOW), Err(Denial::Unauthorized));
    assert_eq!(verify(relation, proof, 25), Err(Denial::Stale));
    Ok(())
}

#[test]
fn native_or_unknown_pair_cannot_be_an_independent_crosspost() -> Result<(), Denial> {
    let (relation, proof) = fixture(Mode::Independent);
    assert!(verify(relation, proof, NOW).is_ok());
    let channel = proof.channel.ok_or(Denial::Invalid)?;
    for native_link in [
        NativeLink::Unknown,
        NativeLink::Linked(relation.group.chat_id),
    ] {
        let uncertain = Proof {
            channel: Some(Side {
                native_link,
                ..channel
            }),
            ..proof
        };
        assert_eq!(
            verify(relation, uncertain, NOW),
            Err(Denial::NativeMismatch)
        );
    }
    Ok(())
}

#[test]
fn automatic_forward_is_only_correlated_and_replay_is_idempotent() -> Result<(), Denial> {
    let (relation, proof) = fixture(Mode::NativeLinked);
    let verified = verify(relation, proof, NOW)?;
    let source = source(relation)?;
    let event = event(relation, source);
    let receipt = correlate_native(&verified, source, event, None, NOW)?;
    assert_eq!(receipt.group_message_id, 11);
    assert_eq!(
        correlate_native(&verified, source, event, Some(receipt), NOW),
        Err(Denial::Duplicate)
    );
    let changed = ForwardEvent {
        group_message_id: 12,
        ..event
    };
    assert_eq!(
        correlate_native(&verified, source, changed, Some(receipt), NOW),
        Err(Denial::Conflict)
    );
    assert_eq!(
        correlate_native(
            &verified,
            source,
            ForwardEvent {
                automatic: false,
                ..event
            },
            None,
            NOW
        ),
        Err(Denial::Invalid)
    );
    assert_eq!(
        plan_crosspost(&verified, source, crosspost(relation, source), None, NOW),
        Err(Denial::WrongMode)
    );
    Ok(())
}

#[test]
fn foreign_or_unconfirmed_origin_is_not_a_forward_receipt() -> Result<(), Denial> {
    let (relation, proof) = fixture(Mode::NativeLinked);
    let verified = verify(relation, proof, NOW)?;
    let source = source(relation)?;
    let event = event(relation, source);
    assert_eq!(
        correlate_native(
            &verified,
            source,
            ForwardEvent {
                source_message_id: 99,
                ..event
            },
            None,
            NOW
        ),
        Err(Denial::WrongScope)
    );
    assert_eq!(
        correlate_native(
            &verified,
            SourcePost {
                confirmed_own_publication: false,
                ..source
            },
            event,
            None,
            NOW
        ),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn independent_crosspost_requires_explicit_approval_and_single_key() -> Result<(), Denial> {
    let (relation, proof) = fixture(Mode::Independent);
    let verified = verify(relation, proof, NOW)?;
    let source = source(relation)?;
    let auth = crosspost(relation, source);
    let plan = plan_crosspost(&verified, source, auth, None, NOW)?;
    assert_eq!(plan.key, auth.key);
    assert_eq!(
        plan_crosspost(&verified, source, auth, Some(plan.key), NOW),
        Err(Denial::Duplicate)
    );
    for auth in [
        CrosspostProof {
            exact_preview_approved: false,
            ..auth
        },
        CrosspostProof {
            group_can_post: false,
            ..auth
        },
        CrosspostProof {
            source_current: false,
            ..auth
        },
    ] {
        assert_eq!(
            plan_crosspost(&verified, source, auth, None, NOW),
            Err(Denial::Unauthorized)
        );
    }
    assert_eq!(
        plan_crosspost(&verified, source, auth, None, 25),
        Err(Denial::Stale)
    );
    Ok(())
}

#[test]
fn public_link_requires_exact_current_approved_username() -> Result<(), Denial> {
    let (mut relation, mut proof) = fixture(Mode::Independent);
    let username = PublicUsername::parse("Book_Group").ok_or(Denial::Invalid)?;
    let auth = UsernameProof {
        scope: relation.group,
        relation_id: relation.id,
        relation_revision: relation.revision,
        username: &username,
        resolves_to_exact_chat: true,
        approved_public: true,
        observed_at: 15,
        valid_until: 25,
    };
    let verified = verify(relation, proof, NOW)?;
    assert_eq!(
        public_link(&verified, &auth, NOW)?,
        "https://t.me/book_group"
    );
    assert_eq!(
        public_link(
            &verified,
            &UsernameProof {
                resolves_to_exact_chat: false,
                ..auth
            },
            NOW
        ),
        Err(Denial::Private)
    );
    relation.public_link_opt_in = false;
    proof.relation = relation;
    let private = verify(relation, proof, NOW)?;
    assert_eq!(public_link(&private, &auth, NOW), Err(Denial::Private));
    Ok(())
}

#[test]
fn direct_book_or_team_association_and_forum_topic_validation() -> Result<(), Denial> {
    let (mut relation, mut proof) = fixture(Mode::Independent);
    relation.channel = None;
    relation.channel_revision = None;
    relation.subject = Subject::Team(9);
    relation.topic_id = Some(7);
    proof.relation = relation;
    proof.channel = None;
    assert!(verify(relation, proof, NOW).is_ok());
    proof.topic_open = false;
    assert_eq!(verify(relation, proof, NOW), Err(Denial::Invalid));
    proof.topic_open = true;
    proof.group.kind = ChatKind::Group;
    assert_eq!(verify(relation, proof, NOW), Err(Denial::Invalid));
    Ok(())
}

#[test]
fn unlink_only_changes_logical_relation_and_requires_authorized_side() -> Result<(), Denial> {
    let (relation, _) = fixture(Mode::NativeLinked);
    let auth = UnlinkProof {
        expected: relation,
        withdrawing_side: relation.group,
        actor_id: 12,
        authorized_withdrawal: true,
        confirmed: true,
        observed_at: 15,
        valid_until: 25,
    };
    let detached = plan_unlink(relation, auth, NOW)?;
    assert_eq!(detached.revision, 2);
    assert!(!detached.active);
    assert!(!detached.public_link_opt_in);
    assert_eq!(detached.group, relation.group);
    assert_eq!(detached.channel, relation.channel);
    assert_eq!(detached.mode, Mode::NativeLinked);
    assert_eq!(plan_unlink(detached, auth, NOW), Err(Denial::Stale));
    let foreign = UnlinkProof {
        withdrawing_side: Scope {
            chat_id: -999,
            ..relation.group
        },
        ..auth
    };
    assert_eq!(plan_unlink(relation, foreign, NOW), Err(Denial::WrongScope));
    Ok(())
}
