use panda_promo::{
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    spoilers::{
        plan_publication, prepare_private, Consent, Denial, DraftIdentity, Media, PrivateInput,
        Span,
    },
};

const NOW: u64 = 20;

fn identity() -> DraftIdentity {
    DraftIdentity {
        environment: 1,
        bot_id: 7,
        actor_id: 12,
        id: 8,
        revision: 2,
        created_at: 10,
        expires_at: 30,
    }
}

fn input(text: &str) -> PrivateInput<'_> {
    PrivateInput {
        identity: identity(),
        private_chat: true,
        explicit_request: true,
        text,
        spans: &[],
        media: Media::None,
    }
}

fn fixture() -> (Snapshot, Consent) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    (
        Snapshot {
            scope,
            controller_id: 10,
            revision: 3,
            connected: true,
            selection: Selection::Thematic,
            settings: Settings::default(),
        },
        Consent {
            draft: identity(),
            scope,
            thread_id: None,
            community_revision: 3,
            actor_id: 12,
            kind: ChatKind::Group,
            confirmed_exact: true,
            module_enabled: true,
            actor_allowed: true,
            bot_can_send: true,
            unused: true,
            observed_at: 15,
            valid_until: 25,
        },
    )
}

#[test]
fn utf16_spoiler_covers_entire_story_including_emoji_and_literal_html() -> Result<(), Denial> {
    let body = "А😀<b>сюжет</b>";
    let masked = prepare_private(input(body), NOW)?;
    assert_eq!(masked.text_for_transport(), body);
    assert_eq!(
        masked.entities(),
        &[Span {
            offset: 0,
            length: body.encode_utf16().count(),
        }]
    );
    assert!(!masked.media_has_spoiler());
    Ok(())
}

#[test]
fn multiple_spans_require_exact_coverage_and_scalar_boundaries() -> Result<(), Denial> {
    let spans = [
        Span {
            offset: 0,
            length: 1,
        },
        Span {
            offset: 1,
            length: 2,
        },
        Span {
            offset: 3,
            length: 1,
        },
    ];
    let value = prepare_private(
        PrivateInput {
            spans: &spans,
            ..input("А😀Б")
        },
        NOW,
    )?;
    assert_eq!(value.entities(), &spans);
    for invalid in [
        vec![
            Span {
                offset: 0,
                length: 2,
            },
            Span {
                offset: 2,
                length: 2,
            },
        ],
        vec![Span {
            offset: 1,
            length: 3,
        }],
        vec![Span {
            offset: 0,
            length: 3,
        }],
        vec![
            Span {
                offset: 0,
                length: 4,
            },
            Span {
                offset: 3,
                length: 1,
            },
        ],
        vec![Span {
            offset: 0,
            length: usize::MAX,
        }],
    ] {
        assert!(matches!(
            prepare_private(
                PrivateInput {
                    spans: &invalid,
                    ..input("А😀Б")
                },
                NOW
            ),
            Err(Denial::InvalidEntities)
        ));
    }
    Ok(())
}

#[test]
fn group_input_or_nonexplicit_request_never_returns_raw_payload() {
    assert!(matches!(
        prepare_private(
            PrivateInput {
                private_chat: false,
                ..input("секрет")
            },
            NOW
        ),
        Err(Denial::PrivateOnly)
    ));
    assert!(matches!(
        prepare_private(
            PrivateInput {
                explicit_request: false,
                ..input("секрет")
            },
            NOW
        ),
        Err(Denial::Unauthorized)
    ));
}

#[test]
fn text_and_caption_limits_and_supported_media() -> Result<(), Denial> {
    let body = "😀".repeat(2048);
    assert!(prepare_private(input(&body), NOW).is_ok());
    let body = "😀".repeat(2049);
    assert!(matches!(
        prepare_private(input(&body), NOW),
        Err(Denial::OverLimit)
    ));
    let body = "😀".repeat(513);
    let photo = Media::Photo {
        reference: 1,
        validated: true,
    };
    assert!(matches!(
        prepare_private(
            PrivateInput {
                media: photo,
                ..input(&body)
            },
            NOW
        ),
        Err(Denial::OverLimit)
    ));
    let video = Media::Video {
        reference: 2,
        validated: true,
    };
    let masked = prepare_private(
        PrivateInput {
            media: video,
            ..input("")
        },
        NOW,
    )?;
    assert!(masked.media_has_spoiler());
    assert!(masked.entities().is_empty());
    for media in [
        Media::Unsupported,
        Media::Photo {
            reference: 1,
            validated: false,
        },
        Media::Video {
            reference: 0,
            validated: true,
        },
    ] {
        assert!(matches!(
            prepare_private(
                PrivateInput {
                    media,
                    ..input("сюжет")
                },
                NOW
            ),
            Err(Denial::UnsupportedMedia)
        ));
    }
    Ok(())
}

#[test]
fn empty_invalid_and_expired_drafts_rejected() {
    for text in ["", " ", "\0", "a\u{202e}"] {
        assert!(matches!(
            prepare_private(input(text), NOW),
            Err(Denial::Invalid)
        ));
    }
    assert!(matches!(
        prepare_private(input("секрет"), 30),
        Err(Denial::Expired)
    ));
    let long = DraftIdentity {
        expires_at: 1000,
        ..identity()
    };
    assert!(matches!(
        prepare_private(
            PrivateInput {
                identity: long,
                ..input("секрет")
            },
            NOW
        ),
        Err(Denial::Invalid)
    ));
}

#[test]
fn publication_is_reference_only_and_requires_exact_consent() -> Result<(), Denial> {
    let (state, auth) = fixture();
    let masked = prepare_private(input("секрет"), NOW)?;
    let proposal = plan_publication(&state, &masked, auth, NOW)?;
    assert_eq!(proposal.draft, identity());
    assert_eq!(proposal.scope, state.scope);
    for invalid in [
        Consent {
            confirmed_exact: false,
            ..auth
        },
        Consent {
            module_enabled: false,
            ..auth
        },
        Consent {
            actor_allowed: false,
            ..auth
        },
        Consent {
            bot_can_send: false,
            ..auth
        },
    ] {
        assert_eq!(
            plan_publication(&state, &masked, invalid, NOW),
            Err(Denial::Unauthorized)
        );
    }
    let consumed = Consent {
        unused: false,
        ..auth
    };
    assert_eq!(
        plan_publication(&state, &masked, consumed, NOW),
        Err(Denial::AlreadyUsed)
    );
    Ok(())
}

#[test]
fn foreign_actor_scope_draft_revision_or_topic_is_denied() -> Result<(), Denial> {
    let (state, auth) = fixture();
    let masked = prepare_private(input("секрет"), NOW)?;
    for invalid in [
        Consent {
            actor_id: 99,
            ..auth
        },
        Consent {
            draft: DraftIdentity {
                revision: 3,
                ..identity()
            },
            ..auth
        },
        Consent {
            scope: Scope {
                bot_id: 9,
                ..state.scope
            },
            ..auth
        },
        Consent {
            scope: Scope {
                chat_id: -999,
                ..state.scope
            },
            ..auth
        },
    ] {
        assert_eq!(
            plan_publication(&state, &masked, invalid, NOW),
            Err(Denial::WrongScope)
        );
    }
    assert_eq!(
        plan_publication(
            &state,
            &masked,
            Consent {
                thread_id: Some(1),
                ..auth
            },
            NOW
        ),
        Err(Denial::Invalid)
    );
    assert_eq!(
        plan_publication(&state, &masked, auth, 25),
        Err(Denial::Stale)
    );
    Ok(())
}
