use panda_promo::{
    book_card::{PublicBook, PublicOrigin, Visibility},
    book_commands::{
        open, parse, route, Action, Callback, CardInput, Command, CommandAccess, CommandBatch,
        Denial, Interaction, ReadRoute, ReplyBody, ReplyTarget, Session,
    },
    community::Scope,
    community_settings::{Selection, Settings, Snapshot},
    showcase::{
        Access, Candidate, Context, Feed, Filter, Query, QueryKey, SelectionMode, SourceBatch,
        MAX_BATCH,
    },
};

const NOW: u64 = 20;

fn fixture(feed: Feed) -> (Snapshot, Access) {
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
            settings: Settings {
                showcase: true,
                ..Settings::default()
            },
        },
        Access {
            key: QueryKey {
                scope,
                community_revision: 3,
                actor_id: 12,
                context: Context::GroupRequest,
                query_id: 5,
                generation: 6,
                feed,
            },
            allowed: true,
            observed_at: 15,
            valid_until: 25,
        },
    )
}

fn proof(command: &Command, access: Access) -> CommandAccess<'_> {
    CommandAccess {
        command,
        access,
        enabled: true,
        explicitly_addressed: true,
        rate_allowed: true,
    }
}

fn row(book_id: u64) -> Candidate<'static> {
    Candidate {
        book_id,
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

fn session(
    state: &Snapshot,
    proof: &CommandAccess<'_>,
    rows: &[Candidate<'_>],
) -> Result<Session, Denial> {
    let query = Query {
        key: proof.access.key,
        mode: SelectionMode::Automatic,
        filter: Filter::default(),
        page_size: 1,
    };
    let source = SourceBatch {
        key: query.key,
        complete: true,
        observed_at: 15,
        valid_until: 25,
        rows,
    };
    open(
        state,
        proof.command,
        proof,
        &query,
        &CommandBatch {
            command: proof.command,
            source: &source,
        },
        NOW,
    )
}

fn initial() -> Interaction<'static> {
    Interaction::Initial { update_id: 1 }
}

fn callback(key: QueryKey, action: Action) -> Callback {
    Callback {
        key,
        action,
        update_id: 2,
        message_id: 30,
        expires_at: 25,
        confirmed_own_message: true,
        unused: true,
    }
}

#[test]
fn explicit_commands_and_search_bounds() {
    assert_eq!(
        parse("/search@PandaBot  Книга  ", "pandabot", false),
        Ok(Command::Search("Книга".to_owned()))
    );
    assert_eq!(
        parse("/random@PandaBot", "pandabot", false),
        Ok(Command::Random)
    );
    assert_eq!(parse("/new", "pandabot", true), Ok(Command::New));
    assert_eq!(parse("/new", "pandabot", false), Err(Denial::WrongContext));
    assert_eq!(
        parse("/books@otherbot", "pandabot", true),
        Err(Denial::WrongContext)
    );
    for raw in [
        "ищу книгу",
        "/search",
        "/books abc",
        "/search\nbook",
        "/random@",
        "/unknown",
    ] {
        assert!(parse(raw, "pandabot", true).is_err());
    }
    let max = format!("/search {}", "😀".repeat(80));
    assert!(parse(&max, "pandabot", true).is_ok());
    let over = format!("/search {}", "я".repeat(81));
    assert!(parse(&over, "pandabot", true).is_err());
}

#[test]
fn owner_opt_in_addressing_and_rate_budget_are_separate() {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Books;
    let mut auth = proof(&command, access);
    auth.enabled = false;
    assert_eq!(
        route(&state, &command, access.key, &auth, NOW),
        Err(Denial::Unauthorized)
    );
    auth.enabled = true;
    auth.explicitly_addressed = false;
    assert_eq!(
        route(&state, &command, access.key, &auth, NOW),
        Err(Denial::Unauthorized)
    );
    auth.explicitly_addressed = true;
    auth.rate_allowed = false;
    assert_eq!(
        route(&state, &command, access.key, &auth, NOW),
        Err(Denial::RateLimited)
    );
}

#[test]
fn all_routes_use_exact_feed_and_collections_are_not_books() {
    for (command, feed) in [
        (Command::Books, Feed::Books),
        (Command::New, Feed::LatestAdded),
        (Command::Updates, Feed::RecentUpdates),
        (Command::Popular, Feed::Popular { from: 1, to: 20 }),
        (Command::Search("роман".to_owned()), Feed::Search),
        (Command::Random, Feed::Books),
    ] {
        let (state, access) = fixture(feed);
        assert_eq!(
            route(&state, &command, access.key, &proof(&command, access), NOW),
            Ok(ReadRoute::Books(access.key))
        );
    }
    let (state, access) = fixture(Feed::Books);
    let command = Command::Collections;
    assert_eq!(
        route(&state, &command, access.key, &proof(&command, access), NOW),
        Ok(ReadRoute::Collections(access.key))
    );
    assert_eq!(
        session(&state, &proof(&command, access), &[]),
        Err(Denial::WrongSource)
    );
    let command = Command::Updates;
    assert_eq!(
        route(&state, &command, access.key, &proof(&command, access), NOW),
        Err(Denial::WrongSource)
    );
}

#[test]
fn search_preserves_tor_relevance_after_public_scope_filter() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Search);
    let command = Command::Search("Цзян Хэн".to_owned());
    let auth = proof(&command, access);
    let rows = [
        Candidate {
            visibility: Visibility::Adult,
            ..row(9)
        },
        Candidate {
            within_selection: false,
            ..row(8)
        },
        row(3),
        row(1),
        row(2),
    ];
    let view = session(&state, &auth, &rows)?;
    let plan = view.plan_reply(&state, &auth, Action::Page(None), initial(), NOW, || 0)?;
    let ReplyBody::Page(page) = plan.body() else {
        return Err(Denial::WrongAction);
    };
    assert_eq!(page.books[0].book_id, 3);
    assert_eq!(plan.target(), ReplyTarget::New);
    let action = Action::Page(page.next);
    let next = view.plan_reply(
        &state,
        &auth,
        action,
        Interaction::Callback(&callback(access.key, action)),
        NOW,
        || 0,
    )?;
    let ReplyBody::Page(page) = next.body() else {
        return Err(Denial::WrongAction);
    };
    assert_eq!(page.books[0].book_id, 1);
    assert_eq!(next.target(), ReplyTarget::Edit { message_id: 30 });
    Ok(())
}

#[test]
fn exact_search_term_cannot_be_substituted() {
    let (state, access) = fixture(Feed::Search);
    let command = Command::Search("one".to_owned());
    let foreign = Command::Search("two".to_owned());
    assert_eq!(
        route(&state, &command, access.key, &proof(&foreign, access), NOW),
        Err(Denial::WrongSource)
    );
    let query = Query {
        key: access.key,
        mode: SelectionMode::Automatic,
        filter: Filter::default(),
        page_size: 1,
    };
    let source = SourceBatch {
        key: access.key,
        complete: true,
        observed_at: 15,
        valid_until: 25,
        rows: &[],
    };
    assert_eq!(
        open(
            &state,
            &command,
            &proof(&command, access),
            &query,
            &CommandBatch {
                command: &foreign,
                source: &source,
            },
            NOW
        ),
        Err(Denial::WrongSource)
    );
}

#[test]
fn empty_scope_and_single_book_need_no_entropy() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    let action = Action::Random { previous: None };
    let mut draws = 0;
    for rows in [
        vec![Candidate {
            visibility: Visibility::Held,
            ..row(1)
        }],
        vec![row(2)],
    ] {
        let view = session(&state, &auth, &rows)?;
        let reply = view.plan_reply(&state, &auth, action, initial(), NOW, || {
            draws += 1;
            0
        })?;
        let ReplyBody::Random(book) = reply.body() else {
            return Err(Denial::WrongAction);
        };
        assert_eq!(
            book.map(|value| value.book_id),
            (rows[0].book_id == 2).then_some(2)
        );
    }
    assert_eq!(draws, 0);
    Ok(())
}

#[test]
fn uniform_selection_has_no_modulo_bias_on_accepted_words() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    let view = session(&state, &auth, &[row(1), row(2), row(3)])?;
    let mut counts = [0; 3];
    for word in 1..=300 {
        let reply = view.plan_reply(
            &state,
            &auth,
            Action::Random { previous: None },
            initial(),
            NOW,
            || word,
        )?;
        let ReplyBody::Random(Some(book)) = reply.body() else {
            return Err(Denial::WrongAction);
        };
        counts[book.book_id as usize - 1] += 1;
    }
    assert_eq!(counts, [100, 100, 100]);
    assert_eq!(
        view.plan_reply(
            &state,
            &auth,
            Action::Random { previous: None },
            initial(),
            NOW,
            || 0
        ),
        Err(Denial::EntropyUnavailable)
    );
    Ok(())
}

#[test]
fn another_book_excludes_previous_only_if_possible() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    let action = Action::Random { previous: Some(2) };
    let callback = callback(access.key, action);
    let interaction = Interaction::Callback(&callback);
    let view = session(&state, &auth, &[row(1), row(2), row(3)])?;
    for (word, expected) in [(0, 1), (1, 3)] {
        let reply = view.plan_reply(&state, &auth, action, interaction, NOW, || word)?;
        let ReplyBody::Random(Some(book)) = reply.body() else {
            return Err(Denial::WrongAction);
        };
        assert_eq!(book.book_id, expected);
        assert_eq!(reply.target(), ReplyTarget::Edit { message_id: 30 });
    }
    let view = session(&state, &auth, &[row(2)])?;
    let reply = view.plan_reply(&state, &auth, action, interaction, NOW, || 0)?;
    let ReplyBody::Random(Some(book)) = reply.body() else {
        return Err(Denial::WrongAction);
    };
    assert_eq!(book.book_id, 2);
    Ok(())
}

#[test]
fn random_requires_complete_distinct_bounded_set() {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    assert_eq!(
        session(&state, &auth, &[row(1), row(1)]),
        Err(Denial::Showcase(
            panda_promo::showcase::Denial::InvalidSource
        ))
    );
    let oversized = vec![row(1); MAX_BATCH + 1];
    assert_eq!(
        session(&state, &auth, &oversized),
        Err(Denial::Showcase(panda_promo::showcase::Denial::Incomplete))
    );
}

#[test]
fn callbacks_require_exact_actor_action_owned_message_and_unused_state() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    let action = Action::Random { previous: Some(1) };
    let base = callback(access.key, action);
    let view = session(&state, &auth, &[row(1), row(2)])?;
    for changed in [
        Callback {
            key: QueryKey {
                actor_id: 99,
                ..base.key
            },
            ..base
        },
        Callback {
            action: Action::Random { previous: Some(2) },
            ..base
        },
        Callback {
            unused: false,
            ..base
        },
        Callback {
            confirmed_own_message: false,
            ..base
        },
        Callback {
            message_id: 0,
            ..base
        },
        Callback {
            expires_at: NOW,
            ..base
        },
    ] {
        assert_eq!(
            view.plan_reply(
                &state,
                &auth,
                action,
                Interaction::Callback(&changed),
                NOW,
                || 0
            ),
            Err(Denial::InvalidCallback)
        );
    }
    assert_eq!(
        view.plan_reply(&state, &auth, action, initial(), NOW, || 0),
        Err(Denial::InvalidCallback)
    );
    Ok(())
}

#[test]
fn reply_never_bypasses_revoked_scope_or_command() -> Result<(), Denial> {
    let (mut state, access) = fixture(Feed::Books);
    let command = Command::Books;
    let mut auth = proof(&command, access);
    let view = session(&state, &auth, &[row(1)])?;
    let action = Action::Page(None);
    auth.enabled = false;
    assert_eq!(
        view.plan_reply(&state, &auth, action, initial(), NOW, || 0),
        Err(Denial::Unauthorized)
    );
    auth.enabled = true;
    state.revision += 1;
    assert_eq!(
        view.plan_reply(&state, &auth, action, initial(), NOW, || 0),
        Err(Denial::Showcase(panda_promo::showcase::Denial::Stale))
    );
    Ok(())
}

#[test]
fn hidden_after_random_selection_or_wrong_book_never_renders() -> Result<(), Denial> {
    let (state, access) = fixture(Feed::Books);
    let command = Command::Random;
    let auth = proof(&command, access);
    let view = session(&state, &auth, &[row(1)])?;
    let plan = view.plan_reply(
        &state,
        &auth,
        Action::Random { previous: None },
        initial(),
        NOW,
        || 0,
    )?;
    let origin =
        PublicOrigin::from_config("https://books.example").ok_or(Denial::CardUnavailable)?;
    let book = PublicBook {
        id: 1,
        revision: 2,
        visibility: Visibility::PublicBasic,
        canonical_url: "https://books.example/books/1",
        title: "Книга",
        description: "",
        published_chapters: Some(0),
        work_rating: None,
        cover_revision: None,
        observed_at: 15,
        valid_until: 25,
    };
    let input = |book| CardInput {
        origin: &origin,
        book,
        cover: None,
    };
    let card = view.render_selected(&state, &auth, &plan, input(&book), NOW)?;
    assert_eq!(card.book_id(), 1);
    assert!(card.html().contains("Опубликовано глав: 0"));
    let hidden = session(
        &state,
        &auth,
        &[Candidate {
            visibility: Visibility::Private,
            ..row(1)
        }],
    )?;
    assert_eq!(
        hidden.render_selected(&state, &auth, &plan, input(&book), NOW),
        Err(Denial::StaleBook)
    );
    let restricted = PublicBook {
        visibility: Visibility::Adult,
        ..book
    };
    assert_eq!(
        view.render_selected(&state, &auth, &plan, input(&restricted), NOW),
        Err(Denial::CardUnavailable)
    );
    Ok(())
}
