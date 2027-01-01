use panda_promo::{
    autopost::{self, Authority, ExistingIntent, LedgerState, Policy, Template, Trigger, Window},
    book_card::{render_card, CardPreview, PublicBook, PublicOrigin, Visibility},
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    partnership_posts::{
        context, plan, prepare, summarize, Approval, Approvals, Denial, Outcome, Placement,
        PlacementOutcome, Preview, Request, SourceProof,
    },
    partnerships::{Current, Manager, Offer, PairProof, Party, Purpose, Status},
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
        observed_at: 15,
        valid_until: 30,
    }
}

fn current(party: Party) -> Current {
    Current {
        party,
        current_registry: true,
        partnerships_enabled: true,
        receive_offers: true,
        observed_at: 15,
        valid_until: 30,
    }
}

fn fixture(reverse: bool) -> (Placement, PairProof, Policy) {
    let offer = Offer {
        id: 8,
        revision: 2,
        from: party(1),
        to: party(2),
        purpose: Purpose::Recommendations,
        created_at: 10,
        expires_at: 30,
        status: Status::Accepted,
    };
    let (source, destination) = if reverse {
        (offer.to, offer.from)
    } else {
        (offer.from, offer.to)
    };
    let placement = Placement {
        campaign_id: 10,
        campaign_revision: 2,
        id: if reverse { 12 } else { 11 },
        offer,
        source,
        destination,
        thread_id: Some(5),
        book_id: 8,
        book_revision: 2,
        context: context(
            destination.scope,
            10,
            if reverse { 12 } else { 11 },
            Trigger::Manual,
            Window {
                source_at: 10,
                due_at: 18,
                expires_at: 35,
            },
            [3, 4, 5],
        ),
        tracking: None,
    };
    (
        placement,
        PairProof {
            offer,
            from: current(offer.from),
            to: current(offer.to),
            blocked_either_way: false,
        },
        Policy {
            community: Snapshot {
                scope: destination.scope,
                controller_id: destination.controller,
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
        },
    )
}

fn card(id: u64, revision: u64, title: &str) -> Result<CardPreview, Denial> {
    let origin = PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)?;
    let url = format!("https://books.example/books/{id}");
    render_card(
        &origin,
        &PublicBook {
            id,
            revision,
            visibility: Visibility::PublicBasic,
            canonical_url: &url,
            title,
            description: "",
            published_chapters: Some(0),
            work_rating: None,
            cover_revision: None,
            observed_at: 15,
            valid_until: 30,
        },
        7,
        None,
        NOW,
    )
    .map_err(|_| Denial::Invalid)
}

fn evidence(placement: Placement) -> SourceProof {
    SourceProof {
        placement,
        in_approved_source_selection: true,
        public_current: true,
        exact_card_current: true,
        tracking_current: true,
        observed_at: 15,
        valid_until: 30,
    }
}

fn preview(placement: Placement, pair: PairProof, policy: &Policy) -> Result<Preview, Denial> {
    prepare(
        placement,
        pair,
        policy,
        &card(placement.book_id, placement.book_revision, "Book")?,
        evidence(placement),
        NOW,
    )
}

fn approvals(preview: &Preview) -> Approvals<'_> {
    let placement = preview.placement();
    Approvals {
        source: Approval {
            approved: preview,
            manager: manager(placement.source),
            not_withdrawn: true,
        },
        destination: Approval {
            approved: preview,
            manager: manager(placement.destination),
            not_withdrawn: true,
        },
    }
}

fn auth(placement: Placement) -> Authority<Request> {
    Authority {
        request: Request { placement },
        controller_id: placement.destination.controller,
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
        valid_until: 35,
    }
}

#[test]
fn directional_publications_are_independent_and_use_f52_keys() -> Result<(), Denial> {
    let (forward, pair, policy) = fixture(false);
    let value = preview(forward, pair, &policy)?;
    let first = plan(
        &value,
        pair,
        &policy,
        approvals(&value),
        &auth(forward),
        None,
        NOW,
    )?;
    let (reverse, pair, policy) = fixture(true);
    let second_value = preview(reverse, pair, &policy)?;
    let second = plan(
        &second_value,
        pair,
        &policy,
        approvals(&second_value),
        &auth(reverse),
        None,
        NOW,
    )?;
    assert_ne!(
        first.request.placement.context.key,
        second.request.placement.context.key
    );
    assert_ne!(first.destination_controller, second.destination_controller);
    assert!(value.html().starts_with("Книжная рекомендация"));
    Ok(())
}

#[test]
fn accepted_partnership_alone_is_not_publication_approval() -> Result<(), Denial> {
    let (placement, pair, policy) = fixture(false);
    let value = preview(placement, pair, &policy)?;
    let mut approval = approvals(&value);
    approval.destination.not_withdrawn = false;
    assert_eq!(
        plan(&value, pair, &policy, approval, &auth(placement), None, NOW),
        Err(Denial::Unauthorized)
    );
    let mut approval = approvals(&value);
    approval.destination.manager = manager(placement.source);
    assert_eq!(
        plan(&value, pair, &policy, approval, &auth(placement), None, NOW),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn book_content_revision_and_time_change_require_exact_new_approval() -> Result<(), Denial> {
    let (placement, pair, policy) = fixture(false);
    let approved = preview(placement, pair, &policy)?;
    let fresh = prepare(
        placement,
        pair,
        &policy,
        &card(8, 2, "Changed")?,
        evidence(placement),
        NOW,
    )?;
    assert_eq!(
        plan(
            &fresh,
            pair,
            &policy,
            approvals(&approved),
            &auth(placement),
            None,
            NOW
        ),
        Err(Denial::Changed)
    );
    let mut changed = placement;
    changed.campaign_revision += 1;
    changed.context.window.due_at = 19;
    let fresh = preview(changed, pair, &policy)?;
    assert_eq!(
        plan(
            &fresh,
            pair,
            &policy,
            approvals(&approved),
            &auth(changed),
            None,
            NOW
        ),
        Err(Denial::Changed)
    );
    assert_eq!(
        fresh.placement().context.key,
        approved.placement().context.key
    );
    Ok(())
}

#[test]
fn hidden_book_revocation_and_destination_rights_block_new_intent() -> Result<(), Denial> {
    let (placement, pair, policy) = fixture(false);
    let hidden = SourceProof {
        public_current: false,
        ..evidence(placement)
    };
    assert_eq!(
        prepare(placement, pair, &policy, &card(8, 2, "Book")?, hidden, NOW),
        Err(Denial::Unauthorized)
    );
    let value = preview(placement, pair, &policy)?;
    let mut revoked = pair;
    revoked.to.partnerships_enabled = false;
    assert_eq!(
        plan(
            &value,
            revoked,
            &policy,
            approvals(&value),
            &auth(placement),
            None,
            NOW
        ),
        Err(Denial::Pair(panda_promo::partnerships::Denial::Stale))
    );
    let denied = Authority {
        bot_can_post: false,
        ..auth(placement)
    };
    assert_eq!(
        plan(&value, pair, &policy, approvals(&value), &denied, None, NOW),
        Err(Denial::Posting(autopost::Denial::Unauthorized))
    );
    Ok(())
}

#[test]
fn due_expiry_and_stable_existing_ledger_prevent_resend() -> Result<(), Denial> {
    let (mut placement, pair, policy) = fixture(false);
    placement.context.window.due_at = 22;
    let value = preview(placement, pair, &policy)?;
    assert_eq!(
        plan(
            &value,
            pair,
            &policy,
            approvals(&value),
            &auth(placement),
            None,
            NOW
        ),
        Err(Denial::Posting(autopost::Denial::NotDue))
    );
    for state in [
        LedgerState::Confirmed,
        LedgerState::Unknown,
        LedgerState::Deferred,
        LedgerState::InFlight,
    ] {
        let existing = ExistingIntent {
            key: placement.context.key,
            state,
        };
        assert_eq!(
            plan(
                &value,
                pair,
                &policy,
                approvals(&value),
                &auth(placement),
                Some(existing),
                22
            ),
            Err(Denial::Posting(autopost::Denial::Duplicate))
        );
    }
    assert!(plan(
        &value,
        pair,
        &policy,
        approvals(&value),
        &auth(placement),
        None,
        22
    )
    .is_ok());
    Ok(())
}

#[test]
fn stale_preview_and_changed_manager_do_not_pass() -> Result<(), Denial> {
    let (placement, pair, policy) = fixture(false);
    let proof = SourceProof {
        valid_until: 21,
        ..evidence(placement)
    };
    let value = prepare(placement, pair, &policy, &card(8, 2, "Book")?, proof, NOW)?;
    assert_eq!(
        plan(
            &value,
            pair,
            &policy,
            approvals(&value),
            &auth(placement),
            None,
            21
        ),
        Err(Denial::Stale)
    );
    let fresh = preview(placement, pair, &policy)?;
    assert!(plan(
        &fresh,
        pair,
        &policy,
        approvals(&value),
        &auth(placement),
        None,
        21
    )
    .is_ok());
    let mut changed = policy;
    changed.community.controller_id = 99;
    assert_eq!(
        plan(
            &fresh,
            pair,
            &changed,
            approvals(&fresh),
            &auth(placement),
            None,
            NOW
        ),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn mixed_results_preserve_unknown_and_published_independently() -> Result<(), Denial> {
    let (one, _, _) = fixture(false);
    let (two, _, _) = fixture(true);
    let three = context(
        one.destination.scope,
        10,
        13,
        Trigger::Manual,
        one.context.window,
        [3, 4, 5],
    );
    let keys = [one.context.key, two.context.key, three.key];
    let published = PlacementOutcome {
        id: 11,
        key: one.context.key,
        outcome: Outcome::Published,
    };
    let cancelled = PlacementOutcome {
        id: 12,
        key: two.context.key,
        outcome: Outcome::Cancelled,
    };
    let summary = summarize(10, &keys, &[published, cancelled])?;
    assert_eq!(summary.published, 1);
    assert_eq!(summary.cancelled, 1);
    assert_eq!(summary.unknown, 1);
    assert_eq!(
        summarize(10, &keys, &[published, published]),
        Err(Denial::Duplicate)
    );
    Ok(())
}
