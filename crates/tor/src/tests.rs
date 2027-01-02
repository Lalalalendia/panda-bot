use super::*;
use panda_core::{commands::COMMANDS, Environment, Scope};
use reader::*;
use std::cell::Cell;

fn endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Tor,
            environment: Environment::Test,
        },
        bot_id: NonZeroU64::MIN,
    }
}

fn bound() -> Viewer {
    Viewer::Bound {
        binding_revision: NonZeroU64::MIN,
    }
}

fn site() -> Result<Site, Error> {
    Site::from_config("https://tor.example")
}

fn update(text: &str) -> Update {
    let payload = r#"{"update_id":7,"message":{"date":100,"message_id":1,"chat":{"type":"private","id":9},"from":{"id":9,"is_bot":false},"text":"TEXT"}}"#;
    Update {
        id: 7,
        payload: payload.replace("TEXT", text).into_bytes(),
    }
}

fn book(id: u64) -> Book {
    Book {
        id,
        revision: NonZeroU64::MIN,
        title: "Книга".to_owned(),
        visibility: Visibility::Basic,
        published_chapters: Some(0),
    }
}

fn page<T>(row: T) -> Page<T> {
    Page {
        rows: vec![row],
        total: Count::Exact(1),
        more: false,
    }
}

struct Tor {
    context: Context,
    allowed: Vec<ReadCommand>,
    projection: Option<Projection>,
    wrong_query: bool,
    wrong_context: bool,
    revoked: bool,
    grants: usize,
    reads: usize,
    staged: Option<String>,
}

impl Tor {
    fn new(viewer: Viewer, command: ReadCommand, projection: Projection) -> Self {
        Self {
            context: Context {
                request: Request {
                    endpoint: endpoint(),
                    actor: 9,
                    update: 7,
                },
                viewer,
                policy_revision: NonZeroU64::MIN,
            },
            allowed: vec![command],
            projection: Some(projection),
            wrong_query: false,
            wrong_context: false,
            revoked: false,
            grants: 0,
            reads: 0,
            staged: None,
        }
    }

    fn run(&mut self, text: &str) -> Result<(), Error> {
        handle(
            endpoint(),
            "TestTorBot",
            &update(text),
            &site()?,
            self,
            || 110,
        )
    }

    fn answer(&self) -> Result<&str, Error> {
        self.staged.as_deref().ok_or(Error::Unavailable)
    }
}

impl Authority for Tor {
    fn grant(&mut self, _: Request) -> Result<Grant, Error> {
        self.grants += 1;
        Ok(Grant {
            context: self.context,
            expires_at: 170,
            commands: self.allowed.clone(),
        })
    }

    fn read(&mut self, mut context: Context, query: &Query) -> Result<Snapshot, Error> {
        self.reads += 1;
        if self.wrong_context {
            context.request.actor += 1;
        }
        let query = if self.wrong_query {
            Query::Search("Другой запрос".to_owned())
        } else {
            query.clone()
        };
        Ok(Snapshot {
            context,
            query,
            evidence: NonZeroU64::MIN,
            observed_at: 105,
            expires_at: 150,
            projection: self.projection.take().ok_or(Error::Unavailable)?,
        })
    }

    fn stage(&mut self, response: &Response) -> Result<(), Error> {
        if self.revoked || response.context != self.context {
            return Err(Error::Denied);
        }
        match &response.kind {
            ResponseKind::Menu(commands) => {
                if commands != &self.allowed {
                    return Err(Error::Denied);
                }
                assert_eq!(response.expires_at, 170);
            }
            ResponseKind::Answer { query, evidence } => {
                if !self.allowed.contains(&query.command()) || *evidence != NonZeroU64::MIN {
                    return Err(Error::Denied);
                }
                assert_eq!(response.expires_at, 150);
            }
        }
        self.staged = Some(response.text.clone());
        Ok(())
    }
}

fn search() -> Tor {
    Tor::new(
        Viewer::Guest,
        ReadCommand::Search,
        Projection::Books {
            basis: BookBasis::Search,
            page: page(book(11)),
        },
    )
}

#[test]
fn commands_are_a_read_only_subset_of_the_shared_registry() {
    for command in COMMANDS
        .iter()
        .filter(|command| command.profile == Profile::Tor)
    {
        if let Some(id) = ReadCommand::from_name(command.name) {
            assert_eq!(id.feature(), command.feature);
            assert!(command.registered());
            assert_eq!(
                id.public(),
                command.access == panda_core::commands::Access::Public
            );
        }
    }
    assert_eq!(
        COMMANDS
            .iter()
            .filter(|c| c.profile == Profile::Tor && ReadCommand::from_name(c.name).is_some())
            .count(),
        ReadCommand::ALL.len()
    );
}

#[test]
fn guest_menu_and_search_do_not_require_binding() -> Result<(), Error> {
    let mut tor = search();
    tor.allowed = ReadCommand::ALL
        .into_iter()
        .filter(|c| c.public())
        .collect();
    tor.run("/help")?;
    assert!(tor.answer()?.contains("/search"));
    assert!(tor.answer()?.contains("/collections"));
    assert!(!tor.answer()?.contains("/library"));
    assert!(!tor.answer()?.contains("/income"));
    assert_eq!(tor.reads, 0);
    tor.run("/search@testtorbot Книга")?;
    let text = tor.answer()?;
    assert!(text.contains("Всего: 1"));
    assert!(text.contains("Опубликовано глав: 0"));
    assert!(text.contains("https://tor.example/books/11"));
    Ok(())
}

#[test]
fn guest_cannot_read_private_or_restricted_metadata() {
    let mut tor = search();
    assert_eq!(tor.run("/library"), Err(Error::Denied));
    assert_eq!(tor.run("/search"), Err(Error::Invalid));
    assert_eq!(tor.run("/search@OtherBot Книга"), Err(Error::Denied));
    assert_eq!(tor.reads, 0);
    tor.allowed.push(ReadCommand::Library);
    assert_eq!(tor.run("/help"), Err(Error::Mismatch));
    let mut hidden = book(11);
    hidden.visibility = Visibility::LinkedOnly;
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::Search,
        Projection::Books {
            basis: BookBasis::Search,
            page: page(hidden),
        },
    );
    assert_eq!(tor.run("/search Книга"), Err(Error::Denied));
    assert!(tor.staged.is_none());
}

#[test]
fn catalog_and_collection_outputs_preserve_authoritative_counts() -> Result<(), Error> {
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::Popular,
        Projection::Books {
            basis: BookBasis::Popular {
                generation: NonZeroU64::MIN,
                window_minutes: NonZeroU64::MIN,
            },
            page: Page {
                rows: vec![book(11)],
                total: Count::Unknown,
                more: true,
            },
        },
    );
    tor.run("/popular")?;
    assert!(tor.answer()?.contains("Общее количество неизвестно"));
    assert!(tor.answer()?.contains("показана первая часть"));
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::Collections,
        Projection::Collections(page(Collection {
            id: 8,
            title: "Подборка".to_owned(),
            public_basic: true,
        })),
    );
    tor.run("/collections")?;
    assert!(tor.answer()?.contains("/collections/8"));
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::New,
        Projection::Books {
            basis: BookBasis::New,
            page: Page {
                rows: vec![],
                total: Count::Exact(0),
                more: false,
            },
        },
    );
    tor.run("/new")?;
    assert!(tor.answer()?.contains("Всего: 0"));
    Ok(())
}

#[test]
fn library_preserves_archive_and_capped_unread_updates() -> Result<(), Error> {
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Library,
        Projection::Library(page(LibraryEntry {
            book_id: 18,
            title: "Архив".to_owned(),
            kind: LibraryKind::SavedFreeArchive,
            unread_updates: Unread::Capped,
        })),
    );
    tor.run("/library")?;
    assert!(tor.answer()?.contains("Непрочитанные обновления: 100+"));
    assert!(tor.answer()?.contains("/me/library/18/saved"));
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Continue,
        Projection::Continue(Some(Position {
            title: "Архив".to_owned(),
            chapter: None,
            target: ContinueTarget::Purchases,
        })),
    );
    tor.run("/continue")?;
    assert!(tor.answer()?.contains("/me/purchases"));
    assert!(tor.answer()?.contains("Точная позиция не указана"));
    Ok(())
}

#[test]
fn recommendations_never_substitute_public_ranking() -> Result<(), Error> {
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Recommendations,
        Projection::Books {
            basis: BookBasis::New,
            page: page(book(11)),
        },
    );
    assert_eq!(tor.run("/recommendations"), Err(Error::Mismatch));
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Recommendations,
        Projection::Books {
            basis: BookBasis::Personalized {
                generation: NonZeroU64::MIN,
                exclusions_revision: NonZeroU64::MIN,
            },
            page: page(book(11)),
        },
    );
    tor.run("/recommendations")?;
    assert!(tor.answer()?.contains("Персональные рекомендации TOR"));
    Ok(())
}

#[test]
fn digest_is_preview_and_support_is_navigation_only() -> Result<(), Error> {
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Digest,
        Projection::Digest(Digest {
            cadence: Cadence::Daily,
            start: 50,
            end: 100,
            updates: page(DigestRow {
                book: book(11),
                new_chapters: 3,
                new_books: 0,
                opened_free: 2,
            }),
        }),
    );
    tor.run("/digest")?;
    assert!(tor.answer()?.contains("Предпросмотр"));
    assert!(tor.answer()?.contains("Новые главы: 3"));
    let mut tor = Tor::new(Viewer::Guest, ReadCommand::Support, Projection::Support);
    tor.run("/support")?;
    assert!(tor
        .answer()?
        .contains("Обращения и ответы доступны на сайте"));
    assert!(tor.answer()?.contains("/support"));
    Ok(())
}

#[test]
fn rejects_stale_mismatched_and_revoked_contexts() -> Result<(), Error> {
    for case in 0..4 {
        let mut tor = search();
        match case {
            0 => tor.context.request.endpoint.scope.environment = Environment::Production,
            1 => tor.wrong_query = true,
            2 => tor.wrong_context = true,
            _ => tor.revoked = true,
        }
        assert!(tor.run("/search Книга").is_err());
        assert!(tor.staged.is_none());
    }
    let mut tor = search();
    let clock = Cell::new(100);
    assert_eq!(
        handle(
            endpoint(),
            "TestTorBot",
            &update("/search Книга"),
            &site()?,
            &mut tor,
            || clock.replace(clock.get() + 30)
        ),
        Err(Error::Stale)
    );
    assert!(tor.staged.is_none());
    Ok(())
}

#[test]
fn groups_forwarded_events_and_wrong_profiles_fail_before_access() -> Result<(), Error> {
    let mut tor = search();
    for (before, after) in [
        ("private", "group"),
        ("false", "true"),
        ("update_id\":7", "update_id\":8"),
        ("\"date\":100", "\"forward_origin\":{},\"date\":100"),
    ] {
        let mut event = update("/search Книга");
        event.payload = String::from_utf8_lossy(&event.payload)
            .replace(before, after)
            .into_bytes();
        assert_eq!(
            handle(endpoint(), "TestTorBot", &event, &site()?, &mut tor, || 110),
            Err(Error::Denied)
        );
    }
    let mut other = endpoint();
    other.scope.profile = Profile::Admin;
    assert_eq!(
        handle(
            other,
            "TestTorBot",
            &update("/search Книга"),
            &site()?,
            &mut tor,
            || 110
        ),
        Err(Error::Denied)
    );
    assert_eq!(tor.grants, 0);
    Ok(())
}

#[test]
fn inconsistent_pages_and_noncanonical_text_are_rejected() -> Result<(), Error> {
    for origin in [
        "http://tor.example",
        "https://tor.example/path",
        "https://tor.example@other.example",
        "https://tor.example?key=1",
        "https://127.0.0.1",
        "https://tor.example:8080",
    ] {
        assert!(Site::from_config(origin).is_err());
    }
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::Search,
        Projection::Books {
            basis: BookBasis::Search,
            page: Page {
                rows: vec![book(11), book(11)],
                total: Count::Exact(2),
                more: false,
            },
        },
    );
    assert_eq!(tor.run("/search Книга"), Err(Error::Mismatch));
    let mut invalid = book(11);
    invalid.title = "Книга\nhttps://else.example".to_owned();
    let mut tor = Tor::new(
        Viewer::Guest,
        ReadCommand::Search,
        Projection::Books {
            basis: BookBasis::Search,
            page: page(invalid),
        },
    );
    assert_eq!(tor.run("/search Книга"), Err(Error::Invalid));
    assert!(tor.staged.is_none());
    Ok(())
}

mod translator;

mod security;
