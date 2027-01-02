use super::*;
use crate::translator::{finance, operations, statistics, BookRef, Coverage, Days, Report, Window};

fn creator_book() -> BookRef {
    BookRef {
        id: 11,
        revision: NonZeroU64::MIN,
        title: "Книга".to_owned(),
    }
}

fn window() -> Window {
    Window {
        start: 10,
        end: 100,
        coverage: Coverage::Partial,
    }
}

fn rating() -> statistics::Rating {
    statistics::Rating {
        hundredths: None,
        votes: Some(0),
    }
}

fn stats() -> statistics::BookStats {
    statistics::BookStats {
        book: creator_book(),
        days: Days::Thirty,
        window: window(),
        opens: Some(1),
        readers: None,
        bookmarks: Some(0),
        follows: None,
        thanks: Some(0),
        work_rating: rating(),
        translation_rating: rating(),
    }
}

fn queue() -> operations::Queue {
    operations::Queue {
        book: creator_book(),
        state: operations::QueueState::Enabled,
        waiting: Some(9),
        ready: Some(4),
        legacy_timers: Some(1),
        next: Some(200),
        last: Some(400),
        reserve_days: None,
    }
}

fn income() -> finance::Income {
    finance::Income {
        window: window(),
        gross_minor: Some(125),
        adjustment_minor: Some(-200),
        net_minor: Some(-75),
        balance: Some(finance::Balance {
            as_of: 105,
            available_minor: Some(0),
            immature_minor: None,
            held_minor: Some(150),
            reserved_minor: None,
        }),
    }
}

fn report(command: ReadCommand, value: Report) -> Tor {
    Tor::new(bound(), command, Projection::Translator(value))
}

#[test]
fn every_translator_command_uses_the_existing_handler() -> Result<(), Error> {
    let cases = [
        (
            ReadCommand::Sales,
            "/sales",
            Report::Sales(finance::Sales {
                window: window(),
                purchases: Some(0),
                gross_minor: Some(0),
                refunded_minor: None,
                net_minor: None,
            }),
            "Продажи глав",
        ),
        (
            ReadCommand::Income,
            "/income",
            Report::Income(income()),
            "-0,75 PC",
        ),
        (
            ReadCommand::Audience,
            "/audience",
            Report::Audience(statistics::Audience {
                window: window(),
                distinct_readers: None,
                book_opens: Some(20),
                creator_follows: Some(5),
                book_follow_relations: Some(10),
            }),
            "Уникальные зарегистрированные читатели: нет данных",
        ),
        (
            ReadCommand::Issues,
            "/issues",
            Report::Issues(page(operations::IssueSummary {
                book: creator_book(),
                actionable: Some(2),
            })),
            "/me/books/11/issues",
        ),
        (
            ReadCommand::Moderation,
            "/moderation_status",
            Report::Moderation(page(operations::ModerationSummary {
                book: creator_book(),
                state: operations::ModerationState::Approved,
            })),
            "Одобрено",
        ),
        (
            ReadCommand::Releases,
            "/releases",
            Report::Releases(page(operations::ReleaseSummary {
                book: creator_book(),
                occurrence: 5,
                state: operations::ReleaseState::Waiting,
            })),
            "не окончательный сбой",
        ),
        (
            ReadCommand::Queue,
            "/queue",
            Report::Queue(page(queue())),
            "Ожидают: 9 · готовы: 4",
        ),
        (
            ReadCommand::Import,
            "/import",
            Report::Import(page(creator_book())),
            "/chapters/import",
        ),
        (
            ReadCommand::BookStats,
            "/book_stats",
            Report::BookSelector(page(creator_book())),
            "/book_stats 11 30",
        ),
        (
            ReadCommand::BookStats,
            "/book_stats 11 30",
            Report::BookStats(stats()),
            "Выбранный период: 30",
        ),
        (
            ReadCommand::Payouts,
            "/payouts",
            Report::Payouts(page(finance::Payout {
                id: 7,
                amount_minor: 125,
                state: finance::PayoutState::Posted,
                created_at: 20,
                decided_at: Some(100),
            })),
            "внешнее перечисление не подтверждено",
        ),
        (
            ReadCommand::Teams,
            "/teams",
            Report::Teams(operations::Teams {
                incoming_invitations: Some(1),
                own_applications: None,
                page: page(operations::Team {
                    id: 3,
                    title: "Команда".to_owned(),
                    role: operations::TeamRole::Member,
                    public_members: Some(0),
                    applications_to_review: None,
                }),
            }),
            "/me/teams/3",
        ),
        (
            ReadCommand::Campaigns,
            "/campaigns",
            Report::Campaigns(page(statistics::Campaign {
                id: 6,
                book: creator_book(),
                state: statistics::CampaignState::Active,
                window: window(),
                opportunities: Some(0),
                dom_confirmed: None,
                verified_views: None,
                verified_clicks: None,
            })),
            "Проверенные клики: нет данных",
        ),
    ];
    for (command, input, value, expected) in cases {
        let mut tor = report(command, value);
        tor.run(input)?;
        assert!(tor.answer()?.contains(expected));
        assert_eq!(tor.reads, 1);
    }
    Ok(())
}

#[test]
fn grant_is_required_for_translator_menu_and_direct_invocation() -> Result<(), Error> {
    let mut guest = Tor::new(
        Viewer::Guest,
        ReadCommand::Income,
        Projection::Translator(Report::Income(income())),
    );
    assert_eq!(guest.run("/income"), Err(Error::Mismatch));
    assert_eq!(guest.reads, 0);
    let mut tor = report(ReadCommand::Income, Report::Income(income()));
    tor.allowed.clear();
    assert_eq!(tor.run("/income"), Err(Error::Denied));
    assert_eq!(tor.reads, 0);
    tor.allowed.push(ReadCommand::Income);
    tor.run("/help")?;
    assert!(tor.answer()?.contains("/income"));
    assert!(!tor.answer()?.contains("/payouts"));
    tor.staged = None;
    tor.revoked = true;
    assert_eq!(tor.run("/income"), Err(Error::Denied));
    assert!(tor.staged.is_none());
    Ok(())
}

#[test]
fn selected_book_and_period_must_match_canonical_response() {
    for input in [
        "/book_stats 0 30",
        "/book_stats +11 30",
        "/book_stats 11 31",
        "/book_stats 11",
        "/book_stats 11 30 extra",
    ] {
        let mut tor = report(ReadCommand::BookStats, Report::BookStats(stats()));
        assert_eq!(tor.run(input), Err(Error::Invalid));
        assert_eq!(tor.reads, 0);
    }
    for input in ["/book_stats 12 30", "/book_stats 11 7", "/book_stats"] {
        let mut tor = report(ReadCommand::BookStats, Report::BookStats(stats()));
        assert_eq!(tor.run(input), Err(Error::Mismatch));
        assert!(tor.staged.is_none());
    }
}

#[test]
fn impossible_metrics_payouts_and_team_access_do_not_stage() {
    let mut broken = queue();
    broken.ready = Some(10);
    let mut tor = report(ReadCommand::Queue, Report::Queue(page(broken)));
    assert_eq!(tor.run("/queue"), Err(Error::Mismatch));

    let mut disabled = queue();
    disabled.state = operations::QueueState::Disabled;
    let mut tor = report(ReadCommand::Queue, Report::Queue(page(disabled)));
    assert_eq!(tor.run("/queue"), Err(Error::Mismatch));

    let mut invalid = stats();
    invalid.work_rating.hundredths = Some(450);
    let mut tor = report(ReadCommand::BookStats, Report::BookStats(invalid));
    assert_eq!(tor.run("/book_stats 11 30"), Err(Error::Mismatch));

    let mut tor = report(
        ReadCommand::Payouts,
        Report::Payouts(page(finance::Payout {
            id: 7,
            amount_minor: 125,
            state: finance::PayoutState::Pending,
            created_at: 20,
            decided_at: Some(100),
        })),
    );
    assert_eq!(tor.run("/payouts"), Err(Error::Mismatch));

    let mut tor = report(
        ReadCommand::Teams,
        Report::Teams(operations::Teams {
            incoming_invitations: None,
            own_applications: None,
            page: page(operations::Team {
                id: 3,
                title: "Команда".to_owned(),
                role: operations::TeamRole::Member,
                public_members: None,
                applications_to_review: Some(1),
            }),
        }),
    );
    assert_eq!(tor.run("/teams"), Err(Error::Denied));
    assert!(tor.staged.is_none());
}

#[test]
fn unknowns_and_periods_are_not_invented() -> Result<(), Error> {
    let mut tor = report(ReadCommand::Income, Report::Income(income()));
    tor.run("/income")?;
    assert!(tor.answer()?.contains("Чистый доход: -0,75 PC"));
    assert!(tor.answer()?.contains("Доступно: 0 PC"));
    assert!(tor.answer()?.contains("Резерв: нет данных"));
    assert!(tor.answer()?.contains("Покрытие: частичное"));
    let mut value = income();
    value.window.end = 111;
    let mut tor = report(ReadCommand::Income, Report::Income(value));
    assert_eq!(tor.run("/income"), Err(Error::Stale));
    Ok(())
}
