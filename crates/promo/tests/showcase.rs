use panda_promo::{
    book_card::Visibility,
    community::Scope,
    community_settings::{Selection, Settings, Snapshot},
    showcase::{
        build_showcase, Access, Candidate, Context, Denial, Feed, Filter, Query, QueryKey,
        SelectionMode, Showcase, SourceBatch, MAX_BATCH, MAX_PAGE,
    },
};

const NOW: u64 = 20;

fn fixture() -> (Snapshot, Access) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    let snapshot = Snapshot {
        scope,
        controller_id: 10,
        revision: 3,
        connected: true,
        selection: Selection::Thematic,
        settings: Settings {
            showcase: true,
            ..Settings::default()
        },
    };
    let access = Access {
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
    };
    (snapshot, access)
}

fn row(book_id: u64) -> Candidate<'static> {
    Candidate {
        book_id,
        revision: 2,
        visibility: Visibility::PublicBasic,
        within_selection: true,
        rank: None,
        language: "ru",
        genres: &["fantasy"],
        tags: &["magic"],
        fandoms: &[],
    }
}

fn query(key: QueryKey) -> Query<'static> {
    Query {
        key,
        mode: SelectionMode::Automatic,
        filter: Filter::default(),
        page_size: 2,
    }
}

fn source<'a>(key: QueryKey, rows: &'a [Candidate<'a>]) -> SourceBatch<'a> {
    SourceBatch {
        key,
        complete: true,
        observed_at: 15,
        valid_until: 26,
        rows,
    }
}

fn build(
    state: &Snapshot,
    access: &Access,
    query: &Query<'_>,
    rows: &[Candidate<'_>],
) -> Result<Showcase, Denial> {
    build_showcase(state, access, query, &source(query.key, rows), NOW)
}

#[test]
fn filters_and_visibility_precede_limit() -> Result<(), Denial> {
    let (state, access) = fixture();
    let mut request = query(access.key);
    request.filter.genre = Some("fantasy");
    let rows = [
        Candidate {
            visibility: Visibility::Adult,
            ..row(1)
        },
        Candidate {
            genres: &["history"],
            ..row(2)
        },
        Candidate {
            within_selection: false,
            ..row(3)
        },
        row(4),
        row(5),
        row(6),
    ];
    let showcase = build(&state, &access, &request, &rows)?;
    let first = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(
        first
            .books
            .iter()
            .map(|book| book.book_id)
            .collect::<Vec<_>>(),
        vec![4, 5]
    );
    let next = first.next.ok_or(Denial::InvalidCursor)?;
    let last = showcase.page(&state, &access, Some(next), NOW)?;
    assert_eq!(last.books.len(), 1);
    assert_eq!(last.books[0].book_id, 6);
    assert!(last.next.is_none());
    Ok(())
}

#[test]
fn all_facets_match_exactly() -> Result<(), Denial> {
    let (state, access) = fixture();
    let mut request = query(access.key);
    request.filter = Filter {
        language: Some("ru"),
        genre: Some("fantasy"),
        tag: Some("magic"),
        fandom: Some("world"),
    };
    let rows = [
        row(1),
        Candidate {
            fandoms: &["world"],
            ..row(2)
        },
        Candidate {
            fandoms: &["world"],
            language: "en",
            ..row(3)
        },
        Candidate {
            fandoms: &["world"],
            tags: &["magic2"],
            ..row(4)
        },
    ];
    let showcase = build(&state, &access, &request, &rows)?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(page.books.len(), 1);
    assert_eq!(page.books[0].book_id, 2);
    Ok(())
}

#[test]
fn no_hidden_or_age_restricted_books() -> Result<(), Denial> {
    let (state, access) = fixture();
    let rows = [
        Visibility::Private,
        Visibility::Held,
        Visibility::PendingDeletion,
        Visibility::Deleted,
        Visibility::Adult,
        Visibility::ProAdult,
        Visibility::Unknown,
    ]
    .map(|visibility| Candidate {
        visibility,
        ..row(1)
    });
    let rows: Vec<_> = rows
        .into_iter()
        .enumerate()
        .map(|(index, item)| Candidate {
            book_id: index as u64 + 1,
            ..item
        })
        .collect();
    let showcase = build(&state, &access, &query(access.key), &rows)?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert!(page.books.is_empty());
    assert!(page.next.is_none());
    Ok(())
}

#[test]
fn manual_order_without_ownership_or_foreign_fallback() -> Result<(), Denial> {
    let (state, access) = fixture();
    let mut request = query(access.key);
    request.mode = SelectionMode::Manual(&[3, 2, 1, 8]);
    let rows = [
        row(1),
        Candidate {
            visibility: Visibility::Held,
            ..row(2)
        },
        row(3),
        row(4),
    ];
    let showcase = build(&state, &access, &request, &rows)?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(page.books[0].book_id, 3);
    assert_eq!(page.books[1].book_id, 1);
    assert!(page.next.is_none());
    request.mode = SelectionMode::Manual(&[]);
    let empty = build(&state, &access, &request, &rows)?;
    assert!(empty.page(&state, &access, None, NOW)?.books.is_empty());
    Ok(())
}

#[test]
fn book_selector_is_exact() -> Result<(), Denial> {
    let (mut state, access) = fixture();
    state.selection = Selection::Book(2);
    let showcase = build(&state, &access, &query(access.key), &[row(1), row(2)])?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(page.books.len(), 1);
    assert_eq!(page.books[0].book_id, 2);
    Ok(())
}

#[test]
fn duplicate_or_invalid_source_rows_are_rejected() {
    let (state, access) = fixture();
    let request = query(access.key);
    for rows in [
        vec![row(1), row(1)],
        vec![row(0)],
        vec![Candidate {
            revision: 0,
            ..row(1)
        }],
    ] {
        assert_eq!(
            build(&state, &access, &request, &rows),
            Err(Denial::InvalidSource)
        );
    }
}

#[test]
fn invalid_manual_list_or_page_budget_is_rejected() {
    let (state, access) = fixture();
    let mut request = query(access.key);
    request.mode = SelectionMode::Manual(&[1, 1]);
    assert_eq!(
        build(&state, &access, &request, &[row(1)]),
        Err(Denial::Invalid)
    );
    request.mode = SelectionMode::Manual(&[0]);
    assert_eq!(
        build(&state, &access, &request, &[row(1)]),
        Err(Denial::Invalid)
    );
    request.mode = SelectionMode::Automatic;
    for size in [0, MAX_PAGE + 1] {
        request.page_size = size;
        assert_eq!(
            build(&state, &access, &request, &[row(1)]),
            Err(Denial::Invalid)
        );
    }
}

#[test]
fn incomplete_or_over_budget_batch_is_not_a_complete_showcase() {
    let (state, access) = fixture();
    let request = query(access.key);
    let rows = [row(1)];
    let batch = SourceBatch {
        complete: false,
        ..source(access.key, &rows)
    };
    assert_eq!(
        build_showcase(&state, &access, &request, &batch, NOW),
        Err(Denial::Incomplete)
    );
    let rows = vec![row(1); MAX_BATCH + 1];
    assert_eq!(
        build(&state, &access, &request, &rows),
        Err(Denial::Incomplete)
    );
}

#[test]
fn showcase_off_does_not_depend_on_guard() {
    let (mut state, access) = fixture();
    state.settings.guard = true;
    state.settings.showcase = false;
    assert_eq!(
        build(&state, &access, &query(access.key), &[row(1)]),
        Err(Denial::Disabled)
    );
}

#[test]
fn revoked_context_or_stale_access_prevents_read() {
    let (state, mut access) = fixture();
    access.allowed = false;
    assert_eq!(
        build(&state, &access, &query(access.key), &[row(1)]),
        Err(Denial::Unauthorized)
    );
    access.allowed = true;
    access.valid_until = NOW;
    assert_eq!(
        build(&state, &access, &query(access.key), &[row(1)]),
        Err(Denial::Stale)
    );
}

#[test]
fn cursor_is_bound_to_actor_query_and_generation() -> Result<(), Denial> {
    let (state, access) = fixture();
    let rows = [row(1), row(2), row(3)];
    let showcase = build(&state, &access, &query(access.key), &rows)?;
    let first = showcase.page(&state, &access, None, NOW)?;
    let cursor = first.next.ok_or(Denial::InvalidCursor)?;
    for key in [
        QueryKey {
            actor_id: 99,
            ..access.key
        },
        QueryKey {
            query_id: 99,
            ..access.key
        },
        QueryKey {
            generation: 99,
            ..access.key
        },
        QueryKey {
            context: Context::PrivateRequest,
            ..access.key
        },
    ] {
        let foreign = Access { key, ..access };
        assert_eq!(
            showcase.page(&state, &foreign, Some(cursor), NOW),
            Err(Denial::ContextMismatch)
        );
        let other = build(&state, &foreign, &query(key), &rows)?;
        assert_eq!(
            other.page(&state, &foreign, Some(cursor), NOW),
            Err(Denial::InvalidCursor)
        );
    }
    assert_eq!(
        showcase.page(&state, &access, Some(cursor), NOW)?,
        showcase.page(&state, &access, Some(cursor), NOW)?
    );
    Ok(())
}

#[test]
fn configuration_changes_or_expired_snapshot_invalidate_page() -> Result<(), Denial> {
    let (mut state, access) = fixture();
    let showcase = build(&state, &access, &query(access.key), &[row(1)])?;
    state.revision += 1;
    assert_eq!(
        showcase.page(&state, &access, None, NOW),
        Err(Denial::Stale)
    );
    state.revision -= 1;
    let refreshed = Access {
        valid_until: 40,
        ..access
    };
    assert_eq!(
        showcase.page(&state, &refreshed, None, 26),
        Err(Denial::Stale)
    );
    Ok(())
}

#[test]
fn latest_added_is_not_recent_updates() -> Result<(), Denial> {
    let (state, mut access) = fixture();
    access.key.feed = Feed::LatestAdded;
    let rows = [row(2), row(9)];
    assert_eq!(
        build(&state, &access, &query(access.key), &rows),
        Err(Denial::InvalidSource)
    );
    let other_key = QueryKey {
        feed: Feed::RecentUpdates,
        ..access.key
    };
    assert_eq!(
        build_showcase(
            &state,
            &access,
            &query(access.key),
            &source(other_key, &rows),
            NOW
        ),
        Err(Denial::ContextMismatch)
    );
    access.key = other_key;
    let showcase = build(&state, &access, &query(access.key), &rows)?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(page.books[0].book_id, 2);
    Ok(())
}

#[test]
fn filtered_popularity_preserves_tor_rank_and_order() -> Result<(), Denial> {
    let (state, mut access) = fixture();
    access.key.feed = Feed::Popular { from: 1, to: 20 };
    let rows = [
        Candidate {
            rank: Some(1),
            ..row(1)
        },
        Candidate {
            rank: Some(2),
            ..row(2)
        },
        Candidate {
            rank: Some(4),
            ..row(3)
        },
    ];
    let mut request = query(access.key);
    request.mode = SelectionMode::Manual(&[3, 1]);
    let showcase = build(&state, &access, &request, &rows)?;
    let page = showcase.page(&state, &access, None, NOW)?;
    assert_eq!(page.books[0].book_id, 1);
    assert_eq!(page.books[0].rank, Some(1));
    assert_eq!(page.books[1].book_id, 3);
    assert_eq!(page.books[1].rank, Some(4));
    Ok(())
}

#[test]
fn malformed_ranking_and_stale_source_are_rejected() {
    let (state, mut access) = fixture();
    access.key.feed = Feed::Popular { from: 1, to: 20 };
    let request = query(access.key);
    let rows = [
        Candidate {
            rank: Some(2),
            ..row(1)
        },
        Candidate {
            rank: Some(2),
            ..row(2)
        },
    ];
    assert_eq!(
        build(&state, &access, &request, &rows),
        Err(Denial::InvalidSource)
    );
    let batch = SourceBatch {
        valid_until: NOW,
        ..source(access.key, &rows)
    };
    assert_eq!(
        build_showcase(&state, &access, &request, &batch, NOW),
        Err(Denial::Stale)
    );
}
