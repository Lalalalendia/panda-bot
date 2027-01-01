use panda_promo::{
    autopost::{self, Authority, ExistingIntent, LedgerState, Policy, Source, Template, Trigger},
    book_card::{render_card, CardPreview, PublicBook, PublicOrigin, Visibility},
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    showcase::{
        build_showcase, Access, Candidate, Context, Feed, Filter, Query, QueryKey, SelectionMode,
        Showcase, SourceBatch,
    },
    week_book::{
        current_book, plan_change, plan_post, prepare_post, ChangeAuthority, Config, Denial,
        Placement, PostAuthority, WeekPreview, WeekSlot,
    },
};

const NOW: u64 = 20;

fn fixture() -> (Config, Placement, Access, Policy) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    let community = Snapshot {
        scope,
        controller_id: 10,
        revision: 3,
        connected: true,
        selection: Selection::Thematic,
        settings: Settings {
            showcase: true,
            autopost: true,
            ..Settings::default()
        },
    };
    (
        Config {
            community,
            enabled: true,
            post_enabled: true,
        },
        Placement {
            slot: WeekSlot {
                scope,
                id: 8,
                starts_at: 10,
                ends_at: 30,
            },
            revision: 2,
            book_id: Some(1),
        },
        Access {
            key: QueryKey {
                scope,
                community_revision: 3,
                actor_id: 12,
                context: Context::GroupRequest,
                query_id: 5,
                generation: 6,
                feed: Feed::Books,
            },
            allowed: true,
            observed_at: 15,
            valid_until: 25,
        },
        Policy {
            community,
            template: Template::Card,
            template_revision: 4,
            schedule_revision: 5,
            paused: false,
            auto_enabled_since: 10,
        },
    )
}

fn candidate(id: u64) -> Candidate<'static> {
    Candidate {
        book_id: id,
        revision: 2,
        visibility: Visibility::PublicBasic,
        within_selection: true,
        rank: None,
        language: "ru",
        genres: &[],
        tags: &[],
        fandoms: &[],
    }
}

fn showcase(config: Config, access: Access, rows: &[Candidate<'_>]) -> Result<Showcase, Denial> {
    Ok(build_showcase(
        &config.community,
        &access,
        &Query {
            key: access.key,
            mode: SelectionMode::Automatic,
            filter: Filter::default(),
            page_size: 1,
        },
        &SourceBatch {
            key: access.key,
            complete: true,
            observed_at: 15,
            valid_until: 25,
            rows,
        },
        NOW,
    )?)
}

fn change_auth(config: Config, placement: Placement, book_id: Option<u64>) -> ChangeAuthority {
    ChangeAuthority {
        expected: placement,
        community_revision: config.community.revision,
        controller_id: config.community.controller_id,
        actor_id: 12,
        requested_book: book_id,
        can_manage: true,
        confirmed: true,
        observed_at: 15,
        valid_until: 25,
    }
}

fn card(id: u64) -> Result<CardPreview, Denial> {
    let origin = PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)?;
    let url = format!("https://books.example/books/{id}");
    render_card(
        &origin,
        &PublicBook {
            id,
            revision: 2,
            visibility: Visibility::PublicBasic,
            canonical_url: &url,
            title: "Книга",
            description: "",
            published_chapters: Some(0),
            work_rating: None,
            cover_revision: None,
            observed_at: 15,
            valid_until: 25,
        },
        7,
        None,
        NOW,
    )
    .map_err(|_| Denial::Unavailable)
}

fn preview(
    config: Config,
    placement: Placement,
    access: Access,
    policy: &Policy,
    trigger: Trigger,
) -> Result<WeekPreview, Denial> {
    let view = showcase(config, access, &[candidate(1), candidate(2)])?;
    let current =
        current_book(config, placement, &view, &access, NOW)?.ok_or(Denial::Unavailable)?;
    prepare_post(
        config,
        current,
        policy,
        &card(current.book().book_id)?,
        18,
        trigger,
        NOW,
    )
}

fn post_auth(placement: Placement, preview: &WeekPreview) -> PostAuthority {
    PostAuthority {
        placement,
        grant: Authority {
            request: preview.request(),
            controller_id: 10,
            controller_authorized: true,
            bot_can_post: true,
            public_content_in_scope: true,
            channel_kind: ChatKind::Supergroup,
            official_destination: false,
            first_public: None,
            source_current: true,
            official_admin: false,
            manual_confirmed: true,
            original_confirmed: false,
            observed_at: 15,
            valid_until: 25,
        },
    }
}

#[test]
fn explicit_change_preserves_slot_and_detects_stale_revision() -> Result<(), Denial> {
    let (config, placement, access, _) = fixture();
    let view = showcase(config, access, &[candidate(1), candidate(2)])?;
    let auth = change_auth(config, placement, Some(2));
    let changed = plan_change(config, placement, auth, &view, &access, NOW)?;
    assert_eq!(changed.slot, placement.slot);
    assert_eq!(changed.revision, 3);
    assert_eq!(changed.book_id, Some(2));
    assert_eq!(
        plan_change(config, changed, auth, &view, &access, NOW),
        Err(Denial::Stale)
    );
    assert_eq!(
        plan_change(
            config,
            placement,
            change_auth(config, placement, Some(3)),
            &view,
            &access,
            NOW,
        ),
        Err(Denial::Unavailable)
    );
    Ok(())
}

#[test]
fn hidden_book_has_no_fallback_and_can_be_cleared() -> Result<(), Denial> {
    let (config, placement, access, _) = fixture();
    let hidden = Candidate {
        visibility: Visibility::Held,
        ..candidate(1)
    };
    let view = showcase(config, access, &[hidden, candidate(2)])?;
    assert_eq!(current_book(config, placement, &view, &access, NOW)?, None);
    let cleared = plan_change(
        config,
        placement,
        change_auth(config, placement, None),
        &view,
        &access,
        NOW,
    )?;
    assert_eq!(cleared.book_id, None);
    assert_eq!(current_book(config, cleared, &view, &access, NOW)?, None);
    Ok(())
}

#[test]
fn read_and_post_opt_in_are_independent() -> Result<(), Denial> {
    let (mut config, placement, access, policy) = fixture();
    config.post_enabled = false;
    let view = showcase(config, access, &[candidate(1)])?;
    let current =
        current_book(config, placement, &view, &access, NOW)?.ok_or(Denial::Unavailable)?;
    assert_eq!(
        prepare_post(
            config,
            current,
            &policy,
            &card(1)?,
            18,
            Trigger::Manual,
            NOW
        ),
        Err(Denial::Disabled)
    );
    config.enabled = false;
    assert_eq!(
        current_book(config, placement, &view, &access, NOW),
        Err(Denial::Disabled)
    );
    Ok(())
}

#[test]
fn period_and_scope_are_not_guessed() -> Result<(), Denial> {
    let (config, mut placement, access, _) = fixture();
    let view = showcase(config, access, &[candidate(1)])?;
    assert_eq!(
        current_book(config, placement, &view, &access, 30),
        Err(Denial::OutsidePeriod)
    );
    assert_eq!(
        current_book(config, placement, &view, &access, 9),
        Err(Denial::OutsidePeriod)
    );
    placement.slot.scope.chat_id = -200;
    assert_eq!(
        current_book(config, placement, &view, &access, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

#[test]
fn selection_requires_owner_and_current_confirmation() -> Result<(), Denial> {
    let (config, placement, access, _) = fixture();
    let view = showcase(config, access, &[candidate(1), candidate(2)])?;
    let auth = change_auth(config, placement, Some(2));
    for auth in [
        ChangeAuthority {
            controller_id: 99,
            ..auth
        },
        ChangeAuthority {
            actor_id: 99,
            ..auth
        },
        ChangeAuthority {
            confirmed: false,
            ..auth
        },
        ChangeAuthority {
            can_manage: false,
            ..auth
        },
    ] {
        assert_eq!(
            plan_change(config, placement, auth, &view, &access, NOW),
            Err(Denial::Unauthorized)
        );
    }
    Ok(())
}

#[test]
fn replacement_keeps_single_week_key_and_needs_new_approval() -> Result<(), Denial> {
    let (config, placement, access, policy) = fixture();
    let approved = preview(config, placement, access, &policy, Trigger::Automatic)?;
    assert!(approved.html().starts_with("Книга недели"));
    assert_eq!(approved.request().key.source, Source::WeekSlot(8));
    let replacement = Placement {
        revision: 3,
        book_id: Some(2),
        ..placement
    };
    let fresh = preview(config, replacement, access, &policy, Trigger::Manual)?;
    assert_eq!(approved.request().key, fresh.request().key);
    let auth = post_auth(replacement, &fresh);
    assert_eq!(
        plan_post(config, &policy, &approved, &fresh, &auth, None, NOW),
        Err(Denial::PreviewChanged)
    );
    for state in [LedgerState::Confirmed, LedgerState::Unknown] {
        let existing = ExistingIntent {
            key: approved.request().key,
            state,
        };
        assert_eq!(
            plan_post(config, &policy, &fresh, &fresh, &auth, Some(existing), NOW),
            Err(Denial::Posting(autopost::Denial::Duplicate))
        );
    }
    Ok(())
}

#[test]
fn group_post_requires_week_wrapper_and_live_authority() -> Result<(), Denial> {
    let (config, placement, access, policy) = fixture();
    let value = preview(config, placement, access, &policy, Trigger::Manual)?;
    let mut auth = post_auth(placement, &value);
    assert!(plan_post(config, &policy, &value, &value, &auth, None, NOW).is_ok());
    assert_eq!(
        autopost::prepare_preview(&policy, value.request(), &card(1)?, NOW),
        Err(autopost::Denial::Invalid)
    );
    auth.grant.bot_can_post = false;
    assert_eq!(
        plan_post(config, &policy, &value, &value, &auth, None, NOW),
        Err(Denial::Posting(autopost::Denial::Unauthorized))
    );
    assert_eq!(
        plan_post(config, &policy, &value, &value, &auth, None, 25),
        Err(Denial::Stale)
    );
    Ok(())
}

#[test]
fn automatic_week_post_does_not_backfill_or_bypass_pause() {
    let (config, placement, access, mut policy) = fixture();
    policy.auto_enabled_since = 11;
    assert_eq!(
        preview(config, placement, access, &policy, Trigger::Automatic),
        Err(Denial::Posting(autopost::Denial::Historical))
    );
    policy.auto_enabled_since = 10;
    policy.paused = true;
    assert_eq!(
        preview(config, placement, access, &policy, Trigger::Automatic),
        Err(Denial::Posting(autopost::Denial::Paused))
    );
}
