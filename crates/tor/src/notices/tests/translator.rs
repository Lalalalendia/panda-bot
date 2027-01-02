use super::*;
use crate::translator::{
    finance::PayoutState,
    notices::{Notice as CreatorNotice, SaleFact, TeamFact},
    operations::{ModerationState, Queue, QueueState, ReleaseState},
    BookRef,
};

fn creator_book() -> BookRef {
    BookRef {
        id: 11,
        revision: NonZeroU64::MIN,
        title: "Книга".to_owned(),
    }
}

fn queue() -> Queue {
    Queue {
        book: creator_book(),
        state: QueueState::Enabled,
        waiting: Some(3),
        ready: Some(2),
        legacy_timers: None,
        next: Some(200),
        last: Some(400),
        reserve_days: None,
    }
}

#[test]
fn all_translator_notices_reuse_existing_intent_fence() -> Result<(), Error> {
    let cases = [
        (
            CreatorNotice::Sales {
                book: creator_book(),
                fact: SaleFact::Purchase,
                amount_minor: 125,
            },
            "F13",
            "1,25 PC",
        ),
        (
            CreatorNotice::Income { change_minor: -10 },
            "F14",
            "-0,10 PC",
        ),
        (
            CreatorNotice::Issues {
                book: creator_book(),
                actionable: 2,
            },
            "F16",
            "/me/books/11/issues",
        ),
        (
            CreatorNotice::Moderation {
                book: creator_book(),
                state: ModerationState::Rejected,
            },
            "F17",
            "Отклонено",
        ),
        (
            CreatorNotice::Release {
                book: creator_book(),
                state: ReleaseState::RepublicationCommitted,
            },
            "F18",
            "Повторный выпуск",
        ),
        (
            CreatorNotice::Queue {
                queue: queue(),
                recovered: true,
            },
            "F19",
            "Запас очереди восстановлен",
        ),
        (
            CreatorNotice::Payout {
                state: PayoutState::Posted,
                amount_minor: 125,
            },
            "F22",
            "внешнее перечисление не подтверждено",
        ),
        (
            CreatorNotice::Team {
                title: "Команда".to_owned(),
                fact: TeamFact::Withdrawn,
            },
            "F23",
            "Отозвано",
        ),
    ];
    for (notice, code, expected) in cases {
        let mut tor = Tor::new(Notice::Translator(notice));
        tor.run()?;
        let (text, feature) = tor.staged.ok_or(Error::Unavailable)?;
        assert_eq!(feature, code);
        assert!(Profile::Tor.owns(code));
        assert!(text.contains(expected));
    }
    Ok(())
}

#[test]
fn transient_or_impossible_events_do_not_stage() {
    for value in [
        CreatorNotice::Sales {
            book: creator_book(),
            fact: SaleFact::Refund,
            amount_minor: -1,
        },
        CreatorNotice::Issues {
            book: creator_book(),
            actionable: 0,
        },
        CreatorNotice::Moderation {
            book: creator_book(),
            state: ModerationState::Pending,
        },
        CreatorNotice::Release {
            book: creator_book(),
            state: ReleaseState::Waiting,
        },
        CreatorNotice::Payout {
            state: PayoutState::Pending,
            amount_minor: 100,
        },
    ] {
        let mut tor = Tor::new(Notice::Translator(value));
        assert_eq!(tor.run(), Err(Error::Mismatch));
        assert!(tor.staged.is_none());
    }
    let mut tor = Tor::new(Notice::Translator(CreatorNotice::Income {
        change_minor: 100,
    }));
    tor.revoked = true;
    assert_eq!(tor.run(), Err(Error::Denied));
    assert!(tor.staged.is_none());
}
