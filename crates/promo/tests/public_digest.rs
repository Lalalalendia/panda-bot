use panda_promo::{
    autopost::{
        Authority, Denial, ExistingIntent, LedgerState, Policy, PostContext, PostKey, Purpose,
        Source, Template, Trigger, Window,
    },
    book_card::{PublicBook, PublicOrigin, Visibility},
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    public_digest::{
        plan_digest, prepare_collection, prepare_ranking, BookEntry, CollectionBatch,
        DigestPreview, DigestRequest, DigestSource, RankBatch, RankPeriod, RankedEntry,
        MAX_COLLECTION, MAX_SCANNED_RANK,
    },
};

const NOW: u64 = 7320;

fn origin() -> Result<PublicOrigin, Denial> {
    PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)
}

fn fixture() -> (Policy, DigestRequest) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    (
        Policy {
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
            auto_enabled_since: 7000,
        },
        DigestRequest {
            context: PostContext {
                key: PostKey {
                    scope,
                    source: Source::Slot {
                        schedule_id: 1,
                        occurrence_id: 2,
                    },
                    purpose: Purpose::Collection,
                    repost_id: None,
                },
                trigger: Trigger::Automatic,
                window: Window {
                    source_at: 7200,
                    due_at: 7310,
                    expires_at: 7500,
                },
                community_revision: 3,
                template_revision: 4,
                schedule_revision: 5,
            },
            source: DigestSource::Collection {
                id: 8,
                revision: 2,
            },
        },
    )
}

fn authority(request: DigestRequest) -> Authority<DigestRequest> {
    Authority {
        request,
        controller_id: 10,
        controller_authorized: true,
        bot_can_post: true,
        public_content_in_scope: true,
        channel_kind: ChatKind::Channel,
        official_destination: false,
        first_public: None,
        source_current: true,
        official_admin: false,
        manual_confirmed: false,
        original_confirmed: false,
        observed_at: 7310,
        valid_until: 7400,
    }
}

fn book(id: u64) -> PublicBook<'static> {
    let canonical_url = match id {
        1 => "https://books.example/books/1",
        2 => "https://books.example/books/2",
        3 => "https://books.example/books/3",
        4 => "https://books.example/books/4",
        5 => "https://books.example/books/5",
        6 => "https://books.example/books/6",
        _ => "",
    };
    PublicBook {
        id,
        revision: 1,
        visibility: Visibility::PublicBasic,
        canonical_url,
        title: "Книга <&>",
        description: "",
        published_chapters: Some(0),
        work_rating: None,
        cover_revision: None,
        observed_at: 7310,
        valid_until: 7400,
    }
}

fn entry<'a>(book: &'a PublicBook<'a>) -> BookEntry<'a> {
    BookEntry {
        book,
        within_selection: true,
    }
}

fn collection<'a>(
    request: DigestRequest,
    rows: &'a [BookEntry<'a>],
) -> CollectionBatch<'a> {
    CollectionBatch {
        request,
        complete: true,
        public_metadata_verified: true,
        canonical_url: "https://books.example/collections/8",
        title: "Подборка <&>",
        description: "Описание <script>",
        observed_at: 7310,
        valid_until: 7400,
        rows,
    }
}

fn collection_preview(
    policy: &Policy,
    request: DigestRequest,
    rows: &[BookEntry<'_>],
) -> Result<DigestPreview, Denial> {
    prepare_collection(&origin()?, policy, request, &collection(request, rows), NOW)
}

fn rank_request(mut request: DigestRequest) -> DigestRequest {
    request.context.key.purpose = Purpose::Ranking;
    request.source = DigestSource::Ranking {
        period: RankPeriod::Week,
        generation: 4,
        until_epoch: 7200,
    };
    request
}

fn ranked<'a>(book: &'a PublicBook<'a>, rank: u32, readers: u64) -> RankedEntry<'a> {
    RankedEntry {
        entry: entry(book),
        rank,
        verified_readers: readers,
        live_free_publication: true,
    }
}

fn ranking<'a>(request: DigestRequest, rows: &'a [RankedEntry<'a>]) -> RankBatch<'a> {
    RankBatch {
        request,
        complete: true,
        organic: true,
        scanned_books: 100,
        generated_at: 7250,
        observed_at: 7310,
        valid_until: 7400,
        rows,
    }
}

#[test]
fn collection_filters_before_count_and_escaping() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let hidden = PublicBook {
        title: "HIDDEN",
        visibility: Visibility::Adult,
        ..book(2)
    };
    let foreign = PublicBook {
        title: "FOREIGN",
        ..book(3)
    };
    let visible = book(1);
    let rows = [
        entry(&hidden),
        BookEntry {
            within_selection: false,
            ..entry(&foreign)
        },
        entry(&visible),
    ];
    let preview = collection_preview(&policy, request, &rows)?;
    assert_eq!(preview.visible_books().len(), 1);
    assert_eq!(preview.visible_books()[0].id, 1);
    assert!(preview.html().contains("Публичных книг в выбранной области: 1"));
    assert!(preview.html().contains("&lt;script&gt;"));
    assert!(preview.html().contains("Книга &lt;&amp;&gt;"));
    assert!(!preview.html().contains("HIDDEN"));
    assert!(!preview.html().contains("FOREIGN"));
    assert!(!preview.html().contains("/books/2"));
    assert_eq!(
        preview.collection_url(),
        Some("https://books.example/collections/8")
    );
    Ok(())
}

#[test]
fn private_or_unverified_collection_and_empty_selection_are_suppressed() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let value = book(1);
    let rows = [entry(&value)];
    let batch = CollectionBatch {
        public_metadata_verified: false,
        ..collection(request, &rows)
    };
    assert_eq!(
        prepare_collection(&origin()?, &policy, request, &batch, NOW),
        Err(Denial::Unauthorized)
    );
    let hidden = PublicBook {
        visibility: Visibility::Held,
        ..book(1)
    };
    assert_eq!(
        collection_preview(&policy, request, &[entry(&hidden)]),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn collection_rejects_duplicate_members_and_truncated_batches() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let value = book(1);
    assert_eq!(
        collection_preview(&policy, request, &[entry(&value), entry(&value)]),
        Err(Denial::Invalid)
    );
    let rows = vec![entry(&value); MAX_COLLECTION + 1];
    assert_eq!(
        collection_preview(&policy, request, &rows),
        Err(Denial::Invalid)
    );
    let rows = [entry(&value)];
    let batch = CollectionBatch {
        complete: false,
        ..collection(request, &rows)
    };
    assert_eq!(
        prepare_collection(&origin()?, &policy, request, &batch, NOW),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn public_subset_keeps_order_and_shows_only_five_cards() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let books = [book(6), book(5), book(4), book(3), book(2), book(1)];
    let rows = books.iter().map(entry).collect::<Vec<_>>();
    let preview = collection_preview(&policy, request, &rows)?;
    assert_eq!(preview.visible_books().len(), 6);
    assert_eq!(preview.visible_books()[0].id, 6);
    assert_eq!(preview.visible_books()[5].id, 1);
    assert!(preview.html().contains("/books/6"));
    assert!(!preview.html().contains("/books/1"));
    assert!(preview.visible_units() <= 4096);
    Ok(())
}

#[test]
fn exact_book_scope_and_canonical_collection_link() -> Result<(), Denial> {
    let (mut policy, request) = fixture();
    policy.community.selection = Selection::Book(2);
    let one = book(1);
    let two = book(2);
    let rows = [entry(&one), entry(&two)];
    let preview = collection_preview(&policy, request, &rows)?;
    assert_eq!(preview.visible_books().len(), 1);
    assert_eq!(preview.visible_books()[0].id, 2);
    let batch = CollectionBatch {
        canonical_url: "https://books.example/collections/8?secret=x",
        ..collection(request, &rows)
    };
    assert_eq!(
        prepare_collection(&origin()?, &policy, request, &batch, NOW),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn foreign_book_link_and_stale_book_facts_are_rejected() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let wrong = PublicBook {
        canonical_url: "https://books.example/books/9",
        ..book(1)
    };
    assert_eq!(
        collection_preview(&policy, request, &[entry(&wrong)]),
        Err(Denial::Invalid)
    );
    let stale = PublicBook {
        valid_until: NOW,
        ..book(1)
    };
    assert_eq!(
        collection_preview(&policy, request, &[entry(&stale)]),
        Err(Denial::StaleAuthority)
    );
    Ok(())
}

#[test]
fn ranking_keeps_global_positions_after_live_filtering() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let request = rank_request(request);
    let three = book(3);
    let two = PublicBook {
        visibility: Visibility::Deleted,
        title: "SECRET",
        ..book(2)
    };
    let one = book(1);
    let rows = [
        ranked(&three, 1, 20),
        ranked(&two, 2, 20),
        ranked(&one, 3, 3),
    ];
    let value = prepare_ranking(&origin()?, &policy, request, &ranking(request, &rows), NOW)?;
    assert_eq!(value.visible_books().len(), 2);
    assert_eq!(value.visible_books()[0].rank, Some(1));
    assert_eq!(value.visible_books()[1].rank, Some(3));
    assert_eq!(value.visible_books()[1].verified_readers, Some(3));
    assert!(!value.html().contains("SECRET"));
    assert!(value.html().contains("7 дней"));
    assert!(value.html().contains("7200"));
    Ok(())
}

#[test]
fn rank_excludes_books_without_current_free_publication() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let request = rank_request(request);
    let two = book(2);
    let one = book(1);
    let rows = [
        RankedEntry {
            live_free_publication: false,
            ..ranked(&two, 1, 20)
        },
        ranked(&one, 2, 3),
    ];
    let value = prepare_ranking(&origin()?, &policy, request, &ranking(request, &rows), NOW)?;
    assert_eq!(value.visible_books().len(), 1);
    assert_eq!(value.visible_books()[0].rank, Some(2));
    Ok(())
}

#[test]
fn rank_rejects_partial_editorial_and_over_budget_generations() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let request = rank_request(request);
    let value = book(1);
    let rows = [ranked(&value, 1, 3)];
    for batch in [
        RankBatch {
            complete: false,
            ..ranking(request, &rows)
        },
        RankBatch {
            organic: false,
            ..ranking(request, &rows)
        },
        RankBatch {
            scanned_books: MAX_SCANNED_RANK + 1,
            ..ranking(request, &rows)
        },
    ] {
        assert_eq!(
            prepare_ranking(&origin()?, &policy, request, &batch, NOW),
            Err(Denial::Invalid)
        );
    }
    Ok(())
}

#[test]
fn rank_rejects_fake_positions_scores_and_wrong_tie_order() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let request = rank_request(request);
    let one = book(1);
    let two = book(2);
    for rows in [
        [ranked(&one, 1, 10), ranked(&two, 2, 10)],
        [ranked(&two, 1, 2), ranked(&one, 2, 1)],
        [ranked(&two, 1, 10), ranked(&one, 3, 5)],
        [ranked(&two, 1, 10), ranked(&two, 2, 5)],
    ] {
        assert_eq!(
            prepare_ranking(&origin()?, &policy, request, &ranking(request, &rows), NOW),
            Err(Denial::Invalid)
        );
    }
    Ok(())
}

#[test]
fn stale_rank_generation_is_not_an_empty_top() -> Result<(), Denial> {
    let (mut policy, mut request) = fixture();
    request = rank_request(request);
    request.context.window.expires_at = 9000;
    policy.auto_enabled_since = 7000;
    let value = PublicBook {
        observed_at: 8100,
        valid_until: 8300,
        ..book(1)
    };
    let rows = [ranked(&value, 1, 3)];
    let batch = RankBatch {
        observed_at: 8100,
        valid_until: 8300,
        ..ranking(request, &rows)
    };
    assert_eq!(
        prepare_ranking(&origin()?, &policy, request, &batch, 8150),
        Err(Denial::StaleAuthority)
    );
    Ok(())
}

#[test]
fn collection_revision_or_visibility_change_requires_new_preview() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let one = book(1);
    let two = book(2);
    let approved = collection_preview(&policy, request, &[entry(&one), entry(&two)])?;
    let fresh = collection_preview(&policy, request, &[entry(&one)])?;
    assert_eq!(
        plan_digest(&policy, &approved, &fresh, &authority(request), None, NOW),
        Err(Denial::PreviewChanged)
    );
    let mut changed = request;
    changed.source = DigestSource::Collection {
        id: 8,
        revision: 3,
    };
    let fresh = collection_preview(&policy, changed, &[entry(&one), entry(&two)])?;
    assert_eq!(
        plan_digest(&policy, &approved, &fresh, &authority(changed), None, NOW),
        Err(Denial::PreviewChanged)
    );
    assert_eq!(approved.request().context.key, fresh.request().context.key);
    Ok(())
}

#[test]
fn digest_uses_same_stable_ledger_and_destination_fence() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let value = book(1);
    let preview = collection_preview(&policy, request, &[entry(&value)])?;
    let mut auth = authority(request);
    assert!(plan_digest(&policy, &preview, &preview, &auth, None, NOW).is_ok());
    let existing = ExistingIntent {
        key: request.context.key,
        state: LedgerState::Unknown,
    };
    assert_eq!(
        plan_digest(&policy, &preview, &preview, &auth, Some(existing), NOW),
        Err(Denial::Duplicate)
    );
    auth.official_destination = true;
    auth.official_admin = true;
    assert_eq!(
        plan_digest(&policy, &preview, &preview, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    Ok(())
}

#[test]
fn manual_digest_requires_confirmation_and_expired_preview_cannot_enqueue() -> Result<(), Denial> {
    let (policy, mut request) = fixture();
    request.context.trigger = Trigger::Manual;
    let value = book(1);
    let preview = collection_preview(&policy, request, &[entry(&value)])?;
    let mut auth = authority(request);
    assert_eq!(
        plan_digest(&policy, &preview, &preview, &auth, None, NOW),
        Err(Denial::Unauthorized)
    );
    auth.manual_confirmed = true;
    assert!(plan_digest(&policy, &preview, &preview, &auth, None, NOW).is_ok());
    auth.valid_until = 7450;
    assert_eq!(
        plan_digest(&policy, &preview, &preview, &auth, None, 7400),
        Err(Denial::StaleAuthority)
    );
    Ok(())
}

#[test]
fn updated_evidence_may_preserve_exact_payload_without_new_identity() -> Result<(), Denial> {
    let (policy, request) = fixture();
    let old = book(1);
    let approved = collection_preview(&policy, request, &[entry(&old)])?;
    let new = PublicBook {
        observed_at: 7320,
        valid_until: 7490,
        ..book(1)
    };
    let rows = [entry(&new)];
    let batch = CollectionBatch {
        valid_until: 7490,
        ..collection(request, &rows)
    };
    let fresh = prepare_collection(&origin()?, &policy, request, &batch, NOW)?;
    assert!(plan_digest(&policy, &approved, &fresh, &authority(request), None, NOW).is_ok());
    Ok(())
}
