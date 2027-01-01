use panda_promo::{
    autopost::{
        plan_enqueue, prepare_preview, Authority, Denial, ExistingIntent, FirstPublicFact,
        LedgerState, Policy, PostKey, Preview, Purpose, Request, Source, Template, Trigger, Window,
    },
    book_card::{render_card, CardPreview, PublicBook, PublicOrigin, Visibility},
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
};

const NOW: u64 = 20;

fn fixture() -> (Policy, Request, Authority) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    let policy = Policy {
        community: Snapshot {
            scope,
            controller_id: 10,
            revision: 3,
            connected: true,
            selection: Selection::Thematic,
            settings: Settings {
                autopost: true,
                ..Settings::default()
            },
        },
        template: Template::Card,
        template_revision: 4,
        schedule_revision: 5,
        paused: false,
        auto_enabled_since: 10,
    };
    let request = Request {
        key: PostKey {
            scope,
            source: Source::FirstPublicBook(8),
            purpose: Purpose::NewBook,
            repost_id: None,
        },
        trigger: Trigger::Automatic,
        window: Window {
            source_at: 12,
            due_at: 18,
            expires_at: 30,
        },
        community_revision: 3,
        template_revision: 4,
        schedule_revision: 5,
        book_id: 8,
        book_revision: 2,
    };
    let authority = Authority {
        request,
        controller_id: 10,
        controller_authorized: true,
        bot_can_post: true,
        public_content_in_scope: true,
        channel_kind: ChatKind::Channel,
        official_destination: false,
        first_public: Some(FirstPublicFact {
            event_id: 11,
            book_id: 8,
            activated_at: 12,
        }),
        source_current: true,
        official_admin: false,
        manual_confirmed: false,
        original_confirmed: false,
        observed_at: 15,
        valid_until: 25,
    };
    (policy, request, authority)
}

fn card_with_description(description: &str) -> Result<CardPreview, Denial> {
    let origin = PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)?;
    let book = PublicBook {
        id: 8,
        revision: 2,
        visibility: Visibility::PublicBasic,
        canonical_url: "https://books.example/books/8",
        title: "Книга",
        description,
        published_chapters: Some(0),
        work_rating: None,
        cover_revision: None,
        observed_at: 15,
        valid_until: 25,
    };
    render_card(&origin, &book, 7, None, NOW).map_err(|_| Denial::Invalid)
}

fn preview(policy: &Policy, request: Request) -> Result<Preview, Denial> {
    prepare_preview(policy, request, &card_with_description("Описание")?, NOW)
}

#[test]
fn automatic_due_intent_is_reference_only() -> Result<(), Denial> {
    let (policy, request, auth) = fixture();
    let value = preview(&policy, request)?;
    let intent = plan_enqueue(&policy, &value, &value, &auth, None, NOW)?;
    assert_eq!(intent.request, request);
    assert_eq!(intent.controller_id, policy.community.controller_id);
    assert_eq!(value.card().book_id(), 8);
    Ok(())
}

#[test]
fn manual_requires_exact_confirmation_even_when_auto_disabled() -> Result<(), Denial> {
    let (mut policy, mut request, mut auth) = fixture();
    policy.community.settings.autopost = false;
    request.trigger = Trigger::Manual;
    auth.request = request;
    let value = preview(&policy, request)?;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    auth.manual_confirmed = true;
    assert!(plan_enqueue(&policy, &value, &value, &auth, None, NOW).is_ok());
    Ok(())
}

#[test]
fn future_manual_schedule_is_allowed_but_auto_waits_until_due() -> Result<(), Denial> {
    let (policy, mut request, mut auth) = fixture();
    request.window.due_at = 24;
    auth.request = request;
    let value = preview(&policy, request)?;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::NotDue)
    );
    request.trigger = Trigger::Manual;
    auth.request = request;
    auth.manual_confirmed = true;
    let value = preview(&policy, request)?;
    assert!(plan_enqueue(&policy, &value, &value, &auth, None, NOW).is_ok());
    Ok(())
}

#[test]
fn missed_window_and_pre_activation_facts_are_not_backfilled() -> Result<(), Denial> {
    let (mut policy, request, _) = fixture();
    let card = card_with_description("Описание")?;
    assert_eq!(
        prepare_preview(&policy, request, &card, 30),
        Err(Denial::Expired)
    );
    policy.auto_enabled_since = 13;
    assert_eq!(preview(&policy, request), Err(Denial::Historical));
    Ok(())
}

#[test]
fn auto_disabled_does_not_depend_on_guard_or_showcase() {
    let (mut policy, request, _) = fixture();
    policy.community.settings.autopost = false;
    policy.community.settings.guard = true;
    policy.community.settings.showcase = true;
    assert_eq!(preview(&policy, request), Err(Denial::AutoDisabled));
}

#[test]
fn pausing_one_scope_does_not_change_another() -> Result<(), Denial> {
    let (mut policy, request, _) = fixture();
    let mut other = policy;
    other.community.scope.chat_id = -200;
    let mut other_request = request;
    other_request.key.scope = other.community.scope;
    policy.paused = true;
    assert_eq!(preview(&policy, request), Err(Denial::Paused));
    assert!(preview(&other, other_request).is_ok());
    assert_eq!(preview(&other, request), Err(Denial::WrongScope));
    Ok(())
}

#[test]
fn stale_policy_versions_invalidate_preview() {
    let (policy, request, _) = fixture();
    for changed in [
        Request {
            community_revision: 2,
            ..request
        },
        Request {
            template_revision: 3,
            ..request
        },
        Request {
            schedule_revision: 4,
            ..request
        },
    ] {
        assert_eq!(preview(&policy, changed), Err(Denial::StaleRevision));
    }
}

#[test]
fn changed_template_does_not_create_new_logical_key() -> Result<(), Denial> {
    let (mut policy, mut request, mut auth) = fixture();
    let old = preview(&policy, request)?;
    policy.template = Template::Announcement;
    policy.template_revision += 1;
    request.template_revision += 1;
    auth.request = request;
    let new = preview(&policy, request)?;
    assert_ne!(old.html(), new.html());
    assert_eq!(old.request().key, new.request().key);
    assert_eq!(
        plan_enqueue(&policy, &old, &new, &auth, None, NOW),
        Err(Denial::PreviewChanged)
    );
    let existing = ExistingIntent {
        key: old.request().key,
        state: LedgerState::Confirmed,
    };
    assert_eq!(
        plan_enqueue(&policy, &new, &new, &auth, Some(existing), NOW),
        Err(Denial::Duplicate)
    );
    Ok(())
}

#[test]
fn manual_and_auto_share_fact_identity() -> Result<(), Denial> {
    let (policy, mut request, mut auth) = fixture();
    let old = preview(&policy, request)?;
    request.trigger = Trigger::Manual;
    auth.request = request;
    auth.manual_confirmed = true;
    let new = preview(&policy, request)?;
    assert_eq!(old.request().key, new.request().key);
    let existing = ExistingIntent {
        key: old.request().key,
        state: LedgerState::Queued,
    };
    assert_eq!(
        plan_enqueue(&policy, &new, &new, &auth, Some(existing), NOW),
        Err(Denial::Duplicate)
    );
    Ok(())
}

#[test]
fn every_existing_state_prevents_new_intent() -> Result<(), Denial> {
    let (policy, request, auth) = fixture();
    let value = preview(&policy, request)?;
    for state in [
        LedgerState::Queued,
        LedgerState::InFlight,
        LedgerState::Confirmed,
        LedgerState::Deferred,
        LedgerState::Rejected,
        LedgerState::Unknown,
        LedgerState::Suppressed,
        LedgerState::Dead,
    ] {
        let existing = ExistingIntent {
            key: request.key,
            state,
        };
        assert_eq!(
            plan_enqueue(&policy, &value, &value, &auth, Some(existing), NOW),
            Err(Denial::Duplicate)
        );
    }
    Ok(())
}

#[test]
fn foreign_ledger_lookup_is_not_absence() -> Result<(), Denial> {
    let (policy, request, auth) = fixture();
    let value = preview(&policy, request)?;
    let mut key = request.key;
    key.scope.chat_id = -200;
    let existing = ExistingIntent {
        key,
        state: LedgerState::Confirmed,
    };
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, Some(existing), NOW),
        Err(Denial::LedgerMismatch)
    );
    Ok(())
}

#[test]
fn revocation_and_hidden_book_prevent_enqueue() -> Result<(), Denial> {
    let (policy, request, auth) = fixture();
    let value = preview(&policy, request)?;
    for changed in [
        Authority {
            controller_authorized: false,
            ..auth
        },
        Authority {
            bot_can_post: false,
            ..auth
        },
        Authority {
            public_content_in_scope: false,
            ..auth
        },
        Authority {
            source_current: false,
            ..auth
        },
    ] {
        assert_eq!(
            plan_enqueue(&policy, &value, &value, &changed, None, NOW),
            Err(Denial::Unauthorized)
        );
    }
    Ok(())
}

#[test]
fn stale_or_wrong_request_proof_fails_closed() -> Result<(), Denial> {
    let (policy, request, mut auth) = fixture();
    let value = preview(&policy, request)?;
    auth.valid_until = NOW;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::StaleAuthority)
    );
    auth.valid_until = 25;
    auth.request.key.scope.chat_id = -123;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

#[test]
fn official_channel_requires_tor_admin() -> Result<(), Denial> {
    let (mut policy, request, mut auth) = fixture();
    policy.community.selection = Selection::Official;
    let value = preview(&policy, request)?;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    auth.official_admin = true;
    auth.official_destination = true;
    assert!(plan_enqueue(&policy, &value, &value, &auth, None, NOW).is_ok());
    Ok(())
}

#[test]
fn explicit_repost_requires_manual_and_confirmed_original() -> Result<(), Denial> {
    let (policy, mut request, mut auth) = fixture();
    request.key.repost_id = Some(99);
    assert_eq!(preview(&policy, request), Err(Denial::RepostNotAllowed));
    request.trigger = Trigger::Manual;
    auth.request = request;
    auth.manual_confirmed = true;
    let value = preview(&policy, request)?;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::RepostNotAllowed)
    );
    auth.original_confirmed = true;
    assert!(plan_enqueue(&policy, &value, &value, &auth, None, NOW).is_ok());
    Ok(())
}

#[test]
fn changed_content_or_book_revision_invalidates_approval() -> Result<(), Denial> {
    let (policy, mut request, auth) = fixture();
    let old = preview(&policy, request)?;
    let card = card_with_description("Другое описание")?;
    let fresh = prepare_preview(&policy, request, &card, NOW)?;
    assert_eq!(
        plan_enqueue(&policy, &old, &fresh, &auth, None, NOW),
        Err(Denial::PreviewChanged)
    );
    request.book_revision += 1;
    assert_eq!(
        prepare_preview(&policy, request, &card, NOW),
        Err(Denial::PreviewChanged)
    );
    Ok(())
}

#[test]
fn template_uses_safe_card_html_and_enforces_combined_limit() -> Result<(), Denial> {
    let (mut policy, request, _) = fixture();
    policy.template = Template::Recommendation;
    let card = card_with_description("<script>&")?;
    let value = prepare_preview(&policy, request, &card, NOW)?;
    assert!(value.html().starts_with("Рекомендуем\n\n"));
    assert!(value.html().contains("&lt;script&gt;&amp;"));
    let card = card_with_description(&"😀".repeat(4096))?;
    assert_eq!(
        prepare_preview(&policy, request, &card, NOW),
        Err(Denial::OverLimit)
    );
    Ok(())
}

#[test]
fn schedule_occurrence_and_source_types_are_explicit() {
    let (policy, mut request, _) = fixture();
    request.key.source = Source::FirstPublicBook(9);
    assert_eq!(preview(&policy, request), Err(Denial::Invalid));
    request.key.source = Source::Slot {
        schedule_id: 1,
        occurrence_id: 2,
    };
    request.key.purpose = Purpose::Recommendation;
    assert!(preview(&policy, request).is_ok());
    request.key.source = Source::ManualDraft(12);
    assert_eq!(preview(&policy, request), Err(Denial::Invalid));
    request.trigger = Trigger::Manual;
    assert!(preview(&policy, request).is_ok());
}

#[test]
fn invalid_window_and_cross_bot_card_are_denied() -> Result<(), Denial> {
    let (mut policy, mut request, _) = fixture();
    request.window.expires_at = request.window.due_at;
    assert_eq!(preview(&policy, request), Err(Denial::Invalid));
    request.window.expires_at = 30;
    policy.community.scope.bot_id = 9;
    request.key.scope.bot_id = 9;
    assert_eq!(preview(&policy, request), Err(Denial::PreviewChanged));
    Ok(())
}

#[test]
fn first_public_activation_is_required_and_bound_to_fact() -> Result<(), Denial> {
    let (policy, request, auth) = fixture();
    let value = preview(&policy, request)?;
    for first_public in [
        None,
        Some(FirstPublicFact {
            event_id: 0,
            book_id: 8,
            activated_at: 12,
        }),
        Some(FirstPublicFact {
            event_id: 11,
            book_id: 9,
            activated_at: 12,
        }),
        Some(FirstPublicFact {
            event_id: 11,
            book_id: 8,
            activated_at: 13,
        }),
    ] {
        let changed = Authority {
            first_public,
            ..auth
        };
        assert_eq!(
            plan_enqueue(&policy, &value, &value, &changed, None, NOW),
            Err(Denial::ActivationMissing)
        );
    }
    assert!(plan_enqueue(&policy, &value, &value, &auth, None, NOW).is_ok());
    Ok(())
}

#[test]
fn official_destination_cannot_be_used_as_private_channel() -> Result<(), Denial> {
    let (policy, request, mut auth) = fixture();
    let value = preview(&policy, request)?;
    auth.official_destination = true;
    auth.official_admin = true;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    auth.official_destination = false;
    auth.channel_kind = ChatKind::Supergroup;
    assert_eq!(
        plan_enqueue(&policy, &value, &value, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    Ok(())
}
