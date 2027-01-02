//! F01–F03, F06–F08, F12. Presentation of existing authorized TOR intents.
//! No fanout, event generation, local subscriptions, pricing or network send.
use crate::reader::Book;
use crate::{fresh, safe_id, site::label, valid_endpoint, Error, Site};
use panda_core::{commands::validate_text, delivery::Endpoint};
use std::num::NonZeroU64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IntentRef {
    pub endpoint: Endpoint,
    pub id: NonZeroU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NoticeContext {
    pub intent: IntentRef,
    pub actor: u64,
    pub binding_revision: NonZeroU64,
    pub policy_revision: NonZeroU64,
    pub evidence: NonZeroU64,
}

pub struct Chapter {
    pub id: u64,
    pub title: String,
}

pub enum CommentReason {
    Reply,
    Mention,
    Both,
}

pub enum CommentTarget {
    Book(u64),
    Chapter(u64),
}

pub enum Notice {
    /// Canonical first release only; no edit or republication.
    FirstChapter {
        book: Book,
        chapter: Chapter,
        paid: bool,
    },
    /// Canonical first public activation, not creation or first chapter.
    FirstBook {
        book: Book,
    },
    /// Committed PAID -> FREE receipt with the exact current edition.
    OpenedFree {
        book: Book,
        chapter: Chapter,
    },
    Comment {
        reason: CommentReason,
        target: CommentTarget,
    },
    /// No message body or attachment; preview opt-in is a separate slice.
    Mail,
    /// Currently eligible canonical volume offer. No local price math.
    VolumeOffer {
        book: Book,
        percent: u8,
        minimum_chapters: u32,
    },
    SupportReply,
    Security(panda_core::security::Alert),
    Translator(crate::translator::notices::Notice),
}

impl Notice {
    pub fn feature(&self) -> &'static str {
        match self {
            Self::FirstChapter { .. } => "F01",
            Self::FirstBook { .. } => "F02",
            Self::OpenedFree { .. } => "F03",
            Self::Comment { .. } => "F06",
            Self::Mail => "F07",
            Self::VolumeOffer { .. } => "F08",
            Self::SupportReply => "F12",
            Self::Security(_) => "F58",
            Self::Translator(notice) => notice.feature(),
        }
    }

    fn render(&self, site: &Site, now: u64) -> Result<String, Error> {
        fn book_label(book: &Book) -> Result<&str, Error> {
            if !safe_id(book.id) {
                return Err(Error::Invalid);
            }
            // The grant is for a bound actor; both visibility variants are
            // explicit live metadata projections from TOR.
            label(&book.title)
        }
        fn chapter_text(
            site: &Site,
            book: &Book,
            chapter: &Chapter,
            heading: &str,
        ) -> Result<String, Error> {
            Ok(format!(
                "{heading}\n{} · {}\n{}",
                book_label(book)?,
                label(&chapter.title)?,
                site.chapter(chapter.id)?
            ))
        }
        match self {
            Self::FirstChapter { book, chapter, paid } => chapter_text(
                site,
                book,
                chapter,
                if *paid { "Новая платная глава" } else { "Новая глава" },
            ),
            Self::FirstBook { book } => Ok(format!(
                "Новая книга избранного переводчика\n{}\n{}",
                book_label(book)?,
                site.book(book.id)?
            )),
            Self::OpenedFree { book, chapter } => {
                chapter_text(site, book, chapter, "Глава открыта бесплатно")
            }
            Self::Comment { reason, target } => {
                let text = match reason {
                    CommentReason::Reply => "Ответ на ваш комментарий",
                    CommentReason::Mention => "Вас упомянули в комментарии",
                    CommentReason::Both => "Ответ и упоминание в комментарии",
                };
                let destination = match target {
                    CommentTarget::Book(id) => site.comments(*id)?,
                    CommentTarget::Chapter(id) => site.chapter(*id)?,
                };
                Ok(format!("{text}\n{destination}"))
            }
            Self::Mail => Ok(format!("Новое личное сообщение на TOR\n{}", site.mail())),
            Self::VolumeOffer { book, percent, minimum_chapters }
                if (1..=100).contains(percent) && *minimum_chapters > 0 =>
            {
                Ok(format!(
                    "Доступна скидка TOR\n{}\n{}% при покупке от {} подходящих глав. Актуальные условия и итоговая стоимость — на сайте.\n{}",
                    book_label(book)?,
                    percent,
                    minimum_chapters,
                    site.book(book.id)?
                ))
            }
            Self::VolumeOffer { .. } => Err(Error::Mismatch),
            Self::Translator(notice) => notice.render(site),
            Self::Security(alert) => Ok(format!("{}\n{}", alert.text(now).ok_or(Error::Stale)?, site.security())),
            Self::SupportReply => Ok(format!("Получен ответ службы поддержки TOR\n{}", site.support())),
        }
    }
}

pub struct NoticeGrant {
    pub context: NoticeContext,
    pub observed_at: u64,
    pub expires_at: u64,
    pub immediate: bool,
    pub notice: Notice,
}

pub struct PreparedNotice {
    pub context: NoticeContext,
    pub feature: &'static str,
    pub expires_at: u64,
    pub text: String,
}

/// A trusted adapter reads an existing recipient intent and exact current
/// source/version, live binding/access, category consent and expiry. It must
/// not infer eligibility from Telegram or create a new business event.
/// Final stage attaches this projection to that intent with an atomic recheck;
/// delivery, retries and unknown receipts remain in CORE-003.
pub trait Authority {
    fn read(&mut self, intent: IntentRef) -> Result<NoticeGrant, Error>;
    fn stage(&mut self, notice: &PreparedNotice) -> Result<(), Error>;
}

pub fn prepare(
    intent: IntentRef,
    site: &Site,
    authority: &mut impl Authority,
    now: impl Fn() -> u64,
) -> Result<(), Error> {
    if !valid_endpoint(intent.endpoint) || !safe_id(intent.id.get()) {
        return Err(Error::Denied);
    }
    let started = now();
    let grant = authority.read(intent)?;
    if grant.context.intent != intent || !safe_id(grant.context.actor) {
        return Err(Error::Mismatch);
    }
    if !grant.immediate {
        return Err(Error::Denied);
    }
    let checked = now();
    if checked < started || !fresh(grant.observed_at, grant.expires_at, checked) {
        return Err(Error::Stale);
    }
    if matches!(&grant.notice, Notice::Security(alert) if alert.occurred_at > grant.observed_at) {
        return Err(Error::Stale);
    }
    let feature = grant.notice.feature();
    let text = grant.notice.render(site, checked)?;
    validate_text(&text).map_err(|_| Error::Invalid)?;
    let finished = now();
    if finished < checked || !fresh(grant.observed_at, grant.expires_at, finished) {
        return Err(Error::Stale);
    }
    authority.stage(&PreparedNotice {
        context: grant.context,
        feature,
        expires_at: grant.expires_at,
        text,
    })
}

#[cfg(test)]
mod tests;
