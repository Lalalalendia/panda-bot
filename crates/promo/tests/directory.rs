use panda_promo::{
    attribution::{Campaign, CampaignId, PublicUsername, ResolveProof, Target},
    book_card::{PublicOrigin, Visibility},
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    directory::{
        detail, page, Batch, Book, Denial, Entry, Filter, Kind, MemberSnapshot, Proof, QueryKey,
        Row, Taxonomy, MAX_PAGE, MAX_ROWS,
    },
    directory_placements::{
        recommendations, resolve_transition, Candidate, PageContext, PageKey, PlacementBatch,
        PlacementKind, Relation, Subject, Transition,
    },
};

const NOW: u64 = 20;

fn username(raw: &str) -> Result<PublicUsername, Denial> {
    PublicUsername::parse(raw).ok_or(Denial::Invalid)
}

fn scope(id: u64) -> Scope {
    Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -(id as i64) - 100,
    }
}

fn row<'a>(id: u64, slug: &'a str, name: &'a PublicUsername) -> Row<'a> {
    let scope = scope(id);
    Row {
        entry: Entry {
            snapshot: Snapshot {
                scope,
                controller_id: 12,
                revision: 3,
                connected: true,
                selection: Selection::Thematic,
                settings: Settings {
                    directory: true,
                    ..Settings::default()
                },
            },
            id,
            slug,
            metadata_revision: 4,
            title: "Книжное сообщество",
            description: "Описание <&>",
            kind: ChatKind::Supergroup,
            username: name,
            taxonomy: Taxonomy {
                languages: &[1],
                genres: &[2],
                fandoms: &[3],
                themes: &[4],
            },
            books: &[],
            cover_id: Some(5),
            members: None,
        },
        proof: Proof {
            scope,
            controller_id: 12,
            community_revision: 3,
            public_id: id,
            approved_metadata_revision: 4,
            kind: ChatKind::Supergroup,
            current_registry: true,
            owner_or_manager_current: true,
            bot_rights_current: true,
            directory_approved: true,
            metadata_public: true,
            taxonomy_current: true,
            cover_public: true,
            current_username: name,
            username_scope: scope,
            observed_at: 15,
            valid_until: 25,
        },
    }
}

fn key() -> QueryKey {
    QueryKey {
        environment: 1,
        registry_generation: 8,
        taxonomy_revision: 9,
        query_id: 10,
        filter: Filter::default(),
    }
}

fn batch<'a>(key: QueryKey, rows: &'a [Row<'a>]) -> Batch<'a> {
    Batch {
        key,
        observed_at: 15,
        valid_until: 25,
        complete: true,
        canonical_filter_verified: true,
        rows,
    }
}

fn book(id: u64, visibility: Visibility, title: &'static str) -> Book<'static> {
    Book {
        id,
        revision: 2,
        title,
        visibility,
        selected: true,
        current: true,
        observed_at: 15,
        valid_until: 25,
    }
}

#[test]
fn third_party_group_without_tor_books_or_other_enabled_features_is_eligible() -> Result<(), Denial>
{
    let name = username("Book_Group")?;
    let value = row(1, "stable-group", &name);
    let card = detail(&value, "stable-group", NOW)?.ok_or(Denial::Unavailable)?;
    assert_eq!(card.path(), "/communities/stable-group");
    assert_eq!(card.username, "book_group");
    assert_eq!(card.kind, Kind::Group);
    assert!(card.books.is_empty());
    assert_eq!(card.members, None);
    assert_eq!(card.cover_id, Some(5));
    assert!(!value.entry.snapshot.settings.autopost);
    assert!(!value.entry.snapshot.settings.showcase);
    assert!(!value.entry.snapshot.settings.guard);
    Ok(())
}

#[test]
fn hidden_or_stale_book_and_unapproved_media_are_not_public() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut value = row(1, "stable-group", &name);
    let books = [
        book(1, Visibility::PublicBasic, "Visible"),
        book(2, Visibility::Private, "HIDDEN"),
        book(3, Visibility::Adult, "AGE"),
        Book {
            valid_until: NOW,
            ..book(4, Visibility::PublicBasic, "STALE")
        },
        Book {
            selected: false,
            ..book(5, Visibility::PublicBasic, "OTHER")
        },
    ];
    value.entry.books = &books;
    value.proof.cover_public = false;
    let card = detail(&value, value.entry.slug, NOW)?.ok_or(Denial::Unavailable)?;
    assert_eq!(card.books.len(), 1);
    assert_eq!(card.books[0].id, 1);
    assert_eq!(card.cover_id, None);
    Ok(())
}

#[test]
fn opt_out_rights_loss_transfer_and_unknown_mapping_remove_detail() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let other = username("Other_Group")?;
    for action in 0..10 {
        let mut value = row(1, "stable-group", &name);
        match action {
            0 => value.entry.snapshot.settings.directory = false,
            1 => value.entry.snapshot.connected = false,
            2 => value.proof.bot_rights_current = false,
            3 => value.proof.owner_or_manager_current = false,
            4 => value.proof.current_registry = false,
            5 => value.entry.snapshot.controller_id = 99,
            6 => value.proof.username_scope = scope(2),
            7 => value.proof.current_username = &other,
            8 => value.proof.valid_until = NOW,
            _ => value.proof.directory_approved = false,
        }
        assert_eq!(detail(&value, value.entry.slug, NOW)?, None);
    }
    let value = row(1, "stable-group", &name);
    assert_eq!(detail(&value, "old-slug", NOW)?, None);
    Ok(())
}

#[test]
fn rename_preserves_public_identity_but_requires_current_approval() -> Result<(), Denial> {
    let old_name = username("Book_Group")?;
    let new_name = username("Renamed_Group")?;
    let mut value = row(1, "stable-group", &old_name);
    value.proof.current_username = &new_name;
    assert_eq!(detail(&value, value.entry.slug, NOW)?, None);
    value.entry.username = &new_name;
    value.entry.metadata_revision += 1;
    assert_eq!(detail(&value, value.entry.slug, NOW)?, None);
    value.proof.approved_metadata_revision += 1;
    let card = detail(&value, value.entry.slug, NOW)?.ok_or(Denial::Unavailable)?;
    assert_eq!(card.id, 1);
    assert_eq!(card.path(), "/communities/stable-group");
    assert_eq!(card.username, "renamed_group");
    Ok(())
}

#[test]
fn only_fresh_exact_membership_snapshot_is_shown_including_real_zero() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut value = row(1, "stable-group", &name);
    let count = MemberSnapshot {
        scope: scope(1),
        members: 0,
        as_of: 18,
        valid_until: 25,
    };
    value.entry.members = Some(count);
    let card = detail(&value, value.entry.slug, NOW)?.ok_or(Denial::Unavailable)?;
    assert_eq!(card.members.map(|member| member.members), Some(0));
    for count in [
        MemberSnapshot {
            valid_until: NOW,
            ..count
        },
        MemberSnapshot {
            scope: scope(2),
            ..count
        },
        MemberSnapshot {
            as_of: NOW + 1,
            ..count
        },
    ] {
        value.entry.members = Some(count);
        let card = detail(&value, value.entry.slug, NOW)?.ok_or(Denial::Unavailable)?;
        assert_eq!(card.members, None);
    }
    Ok(())
}

#[test]
fn invalid_slug_taxonomy_or_unapproved_metadata_cannot_be_exposed() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    for slug in ["../books/8", "a?b", "new", "ab-", "ABCD"] {
        let value = row(1, slug, &name);
        assert_eq!(detail(&value, slug, NOW), Err(Denial::Invalid));
    }
    let mut value = row(1, "stable-group", &name);
    value.entry.taxonomy.genres = &[2, 2];
    assert_eq!(detail(&value, value.entry.slug, NOW), Err(Denial::Invalid));
    value.entry.taxonomy.genres = &[2];
    value.proof.metadata_public = false;
    assert_eq!(detail(&value, value.entry.slug, NOW)?, None);
    Ok(())
}

#[test]
fn visibility_and_all_typed_facets_precede_keyset_limit() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut hidden = row(1, "hidden-group", &name);
    hidden.entry.snapshot.settings.directory = false;
    let mut wrong = row(2, "wrong-group", &name);
    wrong.entry.taxonomy.fandoms = &[9];
    let third = username("Third_Group")?;
    let fourth = username("Fourth_Group")?;
    let wrong_name = username("Wrong_Group")?;
    wrong.entry.username = &wrong_name;
    wrong.proof.current_username = &wrong_name;
    let rows = [
        row(4, "four-group", &fourth),
        hidden,
        wrong,
        row(3, "three-group", &third),
    ];
    let key = QueryKey {
        filter: Filter {
            kind: Some(Kind::Group),
            language: Some(1),
            genre: Some(2),
            fandom: Some(3),
            theme: Some(4),
        },
        ..key()
    };
    let batch = batch(key, &rows);
    let first = page(key, &batch, None, 1, NOW)?;
    assert_eq!(first.cards.len(), 1);
    assert_eq!(first.cards[0].id, 3);
    let next = first.next.ok_or(Denial::Invalid)?;
    let second = page(key, &batch, Some(next), 1, NOW)?;
    assert_eq!(second.cards[0].id, 4);
    assert!(second.next.is_none());
    let changed = QueryKey {
        query_id: 11,
        ..key
    };
    assert_eq!(
        page(changed, &batch, Some(next), 1, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

#[test]
fn incomplete_stale_or_noncanonical_catalog_is_rejected() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let rows = [row(1, "one-group", &name)];
    let key = key();
    for input in [
        Batch {
            complete: false,
            ..batch(key, &rows)
        },
        Batch {
            canonical_filter_verified: false,
            ..batch(key, &rows)
        },
    ] {
        assert_eq!(page(key, &input, None, 1, NOW), Err(Denial::Incomplete));
    }
    let stale = Batch {
        valid_until: NOW,
        ..batch(key, &rows)
    };
    assert_eq!(page(key, &stale, None, 1, NOW), Err(Denial::Stale));
    assert_eq!(
        page(key, &batch(key, &rows), None, MAX_PAGE + 1, NOW),
        Err(Denial::Invalid)
    );
    let large: Vec<_> = (0..=MAX_ROWS)
        .map(|id| row(id as u64 + 1, "one-group", &name))
        .collect();
    assert_eq!(
        page(key, &batch(key, &large), None, 1, NOW),
        Err(Denial::Incomplete)
    );
    Ok(())
}

#[test]
fn duplicate_hidden_version_and_foreign_environment_are_not_silently_accepted() -> Result<(), Denial>
{
    let name = username("Book_Group")?;
    let mut hidden = row(1, "old-group", &name);
    hidden.entry.snapshot.settings.directory = false;
    let rows = [row(1, "one-group", &name), hidden];
    let key = key();
    assert_eq!(
        page(key, &batch(key, &rows), None, 1, NOW),
        Err(Denial::ConflictingFact)
    );
    let mut foreign = row(2, "two-group", &name);
    foreign.entry.snapshot.scope.environment = 9;
    let rows = [foreign];
    assert_eq!(
        page(key, &batch(key, &rows), None, 1, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

fn page_key() -> PageKey {
    PageKey {
        directory: key(),
        subject: Subject::Book(8),
        subject_revision: 2,
        viewer_policy_revision: 3,
    }
}

fn context(key: PageKey) -> PageContext<'static> {
    PageContext {
        key,
        subject_public: true,
        taxonomy: Taxonomy {
            genres: &[2],
            ..Taxonomy::default()
        },
        observed_at: 15,
        valid_until: 25,
    }
}

fn relation(id: u64) -> Relation {
    Relation {
        subject: Subject::Book(8),
        subject_revision: 2,
        community_id: id,
        community_revision: 3,
        relation_revision: 4,
        community_approved: true,
        subject_editor_approved: true,
        current: true,
        observed_at: 15,
        valid_until: 25,
    }
}

fn placements<'a>(key: PageKey, candidates: &'a [Candidate]) -> PlacementBatch<'a> {
    PlacementBatch {
        key,
        candidates,
        complete: true,
        observed_at: 15,
        valid_until: 25,
    }
}

#[test]
fn explicit_relation_precedes_context_and_selection_is_not_reciprocal() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut selected = row(1, "one-group", &name);
    let books = [book(8, Visibility::PublicBasic, "Book")];
    selected.entry.books = &books;
    let second = username("Second_Group")?;
    let third = username("Third_Group")?;
    let mut explicit = row(3, "three-group", &third);
    explicit.entry.taxonomy.genres = &[];
    let rows = [selected, explicit, row(2, "two-group", &second)];
    let candidates = [
        Candidate {
            community_id: 1,
            viewer_eligible: true,
            relation: None,
        },
        Candidate {
            community_id: 2,
            viewer_eligible: true,
            relation: Some(Relation {
                subject_editor_approved: false,
                ..relation(2)
            }),
        },
        Candidate {
            community_id: 3,
            viewer_eligible: true,
            relation: Some(relation(3)),
        },
    ];
    let key = page_key();
    let result = recommendations(
        key,
        &context(key),
        &batch(key.directory, &rows),
        &placements(key, &candidates),
        3,
        NOW,
    )?;
    assert_eq!(
        result
            .iter()
            .map(|value| (value.card.id, value.kind))
            .collect::<Vec<_>>(),
        vec![
            (3, PlacementKind::Explicit),
            (1, PlacementKind::Contextual),
            (2, PlacementKind::Contextual)
        ]
    );
    Ok(())
}

#[test]
fn transfer_hidden_subject_and_exclusion_never_preserve_explicit_placement() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut hidden = row(1, "one-group", &name);
    hidden.entry.snapshot.settings.directory = false;
    let second = username("Second_Group")?;
    let third = username("Third_Group")?;
    let rows = [
        hidden,
        row(2, "two-group", &second),
        row(3, "three-group", &third),
    ];
    let candidates = [
        Candidate {
            community_id: 1,
            viewer_eligible: true,
            relation: Some(relation(1)),
        },
        Candidate {
            community_id: 2,
            viewer_eligible: false,
            relation: Some(relation(2)),
        },
        Candidate {
            community_id: 3,
            viewer_eligible: true,
            relation: Some(relation(3)),
        },
    ];
    let key = PageKey {
        subject_revision: 3,
        ..page_key()
    };
    let mut context = context(key);
    let catalog = batch(key.directory, &rows);
    let result = recommendations(
        key,
        &context,
        &catalog,
        &placements(key, &candidates),
        3,
        NOW,
    )?;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].card.id, 3);
    assert_eq!(result[0].kind, PlacementKind::Contextual);
    context.subject_public = false;
    assert_eq!(
        recommendations(
            key,
            &context,
            &catalog,
            &placements(key, &candidates),
            3,
            NOW
        ),
        Err(Denial::Unavailable)
    );
    Ok(())
}

#[test]
fn mismatched_relation_without_context_and_unknown_viewer_are_not_recommended() -> Result<(), Denial>
{
    let name = username("Book_Group")?;
    let mut value = row(1, "one-group", &name);
    value.entry.taxonomy.genres = &[9];
    let rows = [value];
    let key = page_key();
    let candidates = [Candidate {
        community_id: 1,
        viewer_eligible: true,
        relation: Some(Relation {
            subject: Subject::Team(8),
            ..relation(1)
        }),
    }];
    assert!(recommendations(
        key,
        &context(key),
        &batch(key.directory, &rows),
        &placements(key, &candidates),
        1,
        NOW
    )?
    .is_empty());
    assert!(recommendations(
        key,
        &context(key),
        &batch(key.directory, &rows),
        &placements(key, &[]),
        1,
        NOW
    )?
    .is_empty());
    Ok(())
}

fn transition(key: PageKey) -> Result<(Transition, ResolveProof), Denial> {
    let campaign_id = CampaignId::parse("pc_abcdefghijklmnopqrstuvwxyz").ok_or(Denial::Invalid)?;
    let campaign = Campaign {
        id: campaign_id,
        source: scope(1),
        owner_id: 12,
        placement_id: 11,
        revision: 1,
        target: Target::Telegram(scope(1)),
        active: true,
    };
    Ok((
        Transition {
            campaign_id,
            community_id: 1,
            community_revision: 3,
            metadata_revision: 4,
            placement_id: 11,
            page: key,
            placement_current: true,
            viewer_eligible: true,
            observed_at: 15,
            valid_until: 25,
        },
        ResolveProof {
            campaign,
            source_current: true,
            observed_at: 15,
            valid_until: 25,
        },
    ))
}

fn origin() -> Result<PublicOrigin, Denial> {
    PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)
}

#[test]
fn public_transition_reuses_f51_exact_campaign_and_current_username() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let value = row(1, "one-group", &name);
    for subject in [
        Subject::Book(8),
        Subject::Team(8),
        Subject::Translator(8),
        Subject::Directory,
        Subject::Community(1),
    ] {
        let key = PageKey {
            subject,
            ..page_key()
        };
        let (proof, campaign) = transition(key)?;
        assert_eq!(
            resolve_transition(&origin()?, &context(key), &value, proof, campaign, NOW)?,
            "https://t.me/book_group"
        );
    }
    Ok(())
}

#[test]
fn stale_or_revoked_placement_and_username_reassignment_block_transition() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let mut value = row(1, "one-group", &name);
    let key = page_key();
    let (proof, campaign) = transition(key)?;
    for proof in [
        Transition {
            placement_current: false,
            ..proof
        },
        Transition {
            viewer_eligible: false,
            ..proof
        },
    ] {
        assert_eq!(
            resolve_transition(&origin()?, &context(key), &value, proof, campaign, NOW),
            Err(Denial::Unavailable)
        );
    }
    let revoked = ResolveProof {
        source_current: false,
        ..campaign
    };
    assert_eq!(
        resolve_transition(&origin()?, &context(key), &value, proof, revoked, NOW),
        Err(Denial::Unavailable)
    );
    value.proof.username_scope = scope(2);
    assert_eq!(
        resolve_transition(&origin()?, &context(key), &value, proof, campaign, NOW),
        Err(Denial::Unavailable)
    );
    value.proof.username_scope = scope(1);
    value.entry.snapshot.settings.directory = false;
    assert_eq!(
        resolve_transition(&origin()?, &context(key), &value, proof, campaign, NOW),
        Err(Denial::Unavailable)
    );
    Ok(())
}

#[test]
fn foreign_campaign_target_revision_or_placement_cannot_redirect() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let value = row(1, "one-group", &name);
    let key = page_key();
    let (proof, campaign) = transition(key)?;
    for changed in [
        Campaign {
            target: Target::Book(8),
            ..campaign.campaign
        },
        Campaign {
            owner_id: 99,
            ..campaign.campaign
        },
        Campaign {
            placement_id: 99,
            ..campaign.campaign
        },
        Campaign {
            source: scope(2),
            ..campaign.campaign
        },
    ] {
        let changed = ResolveProof {
            campaign: changed,
            ..campaign
        };
        assert_eq!(
            resolve_transition(&origin()?, &context(key), &value, proof, changed, NOW),
            Err(Denial::WrongScope)
        );
    }
    let stale = Transition {
        metadata_revision: 3,
        ..proof
    };
    assert_eq!(
        resolve_transition(&origin()?, &context(key), &value, stale, campaign, NOW),
        Err(Denial::WrongScope)
    );
    let foreign = PageKey {
        subject: Subject::Community(2),
        ..key
    };
    let (proof, campaign) = transition(foreign)?;
    assert_eq!(
        resolve_transition(&origin()?, &context(foreign), &value, proof, campaign, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

#[test]
fn conflicting_public_username_mapping_never_exposes_two_communities() -> Result<(), Denial> {
    let name = username("Book_Group")?;
    let rows = [row(1, "one-group", &name), row(2, "two-group", &name)];
    let key = key();
    assert_eq!(
        page(key, &batch(key, &rows), None, 2, NOW),
        Err(Denial::ConflictingFact)
    );
    Ok(())
}
