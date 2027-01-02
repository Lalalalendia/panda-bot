use super::*;
use crate::reader::Visibility;
use panda_core::{Environment, Profile, Scope};

fn intent() -> IntentRef {
    IntentRef {
        endpoint: Endpoint {
            scope: Scope {
                profile: Profile::Tor,
                environment: Environment::Test,
            },
            bot_id: NonZeroU64::MIN,
        },
        id: NonZeroU64::MIN,
    }
}

fn book() -> Book {
    Book {
        id: 11,
        revision: NonZeroU64::MIN,
        title: "Книга".to_owned(),
        visibility: Visibility::Basic,
        published_chapters: Some(0),
    }
}

fn chapter() -> Chapter {
    Chapter {
        id: 12,
        title: "Глава".to_owned(),
    }
}

struct Tor {
    grant: Option<NoticeGrant>,
    context: NoticeContext,
    revoked: bool,
    staged: Option<(String, &'static str)>,
}

impl Tor {
    fn new(notice: Notice) -> Self {
        let context = NoticeContext {
            intent: intent(),
            actor: 9,
            binding_revision: NonZeroU64::MIN,
            policy_revision: NonZeroU64::MIN,
            evidence: NonZeroU64::MIN,
        };
        Self {
            grant: Some(NoticeGrant {
                context,
                observed_at: 105,
                expires_at: 150,
                immediate: true,
                notice,
            }),
            context,
            revoked: false,
            staged: None,
        }
    }

    fn run(&mut self) -> Result<(), Error> {
        prepare(
            intent(),
            &Site::from_config("https://tor.example")?,
            self,
            || 110,
        )
    }
}

impl Authority for Tor {
    fn read(&mut self, _: IntentRef) -> Result<NoticeGrant, Error> {
        self.grant.take().ok_or(Error::Unavailable)
    }

    fn stage(&mut self, notice: &PreparedNotice) -> Result<(), Error> {
        if self.revoked || notice.context != self.context {
            return Err(Error::Denied);
        }
        assert_eq!(notice.expires_at, 150);
        self.staged = Some((notice.text.clone(), notice.feature));
        Ok(())
    }
}

#[test]
fn every_reader_notice_uses_existing_intent_and_canonical_navigation() -> Result<(), Error> {
    let cases = [
        (
            Notice::FirstChapter {
                book: book(),
                chapter: chapter(),
                paid: true,
            },
            "F01",
            "/reader/12",
        ),
        (Notice::FirstBook { book: book() }, "F02", "/books/11"),
        (
            Notice::OpenedFree {
                book: book(),
                chapter: chapter(),
            },
            "F03",
            "/reader/12",
        ),
        (
            Notice::Comment {
                reason: CommentReason::Both,
                target: CommentTarget::Book(11),
            },
            "F06",
            "/books/11/comments",
        ),
        (Notice::Mail, "F07", "/mail"),
        (
            Notice::VolumeOffer {
                book: book(),
                percent: 15,
                minimum_chapters: 10,
            },
            "F08",
            "/books/11",
        ),
        (Notice::SupportReply, "F12", "/support"),
    ];
    for (notice, code, path) in cases {
        let mut tor = Tor::new(notice);
        tor.run()?;
        let (text, feature) = tor.staged.ok_or(Error::Unavailable)?;
        assert_eq!(feature, code);
        assert!(Profile::Tor.owns(code));
        assert!(text.contains(&format!("https://tor.example{path}")));
    }
    Ok(())
}

#[test]
fn notices_refuse_digest_mode_stale_grants_and_revoked_delivery() -> Result<(), Error> {
    for case in 0..5 {
        let mut tor = Tor::new(Notice::Mail);
        let grant = tor.grant.as_mut().ok_or(Error::Unavailable)?;
        match case {
            0 => grant.immediate = false,
            1 => grant.expires_at = 110,
            2 => grant.context.intent.endpoint.scope.environment = Environment::Production,
            3 => grant.context.actor = 0,
            _ => tor.revoked = true,
        }
        assert!(tor.run().is_err());
        assert!(tor.staged.is_none());
    }
    Ok(())
}

#[test]
fn invalid_offer_and_chapter_id_fail_without_staging() {
    let mut tor = Tor::new(Notice::VolumeOffer {
        book: book(),
        percent: 101,
        minimum_chapters: 10,
    });
    assert_eq!(tor.run(), Err(Error::Mismatch));
    let mut tor = Tor::new(Notice::OpenedFree {
        book: book(),
        chapter: Chapter {
            id: 0,
            title: "Глава".to_owned(),
        },
    });
    assert_eq!(tor.run(), Err(Error::Invalid));
    assert!(tor.staged.is_none());
}

mod translator;

mod security;
