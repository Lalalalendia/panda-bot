//! Read-only canonical audience, selected-book and editorial campaign metrics.
use super::{count, BookRef, Days, Window};
use crate::{safe_id, Error};

pub struct Rating {
    pub hundredths: Option<u16>,
    pub votes: Option<u64>,
}

impl Rating {
    fn lines(&self) -> Result<String, Error> {
        match (self.hundredths, self.votes) {
            (Some(value), Some(votes)) if (100..=500).contains(&value) && votes > 0 => Ok(format!(
                "{}.{:02}/5 · голосов: {votes}",
                value / 100,
                value % 100
            )),
            (None, votes) => Ok(format!("нет оценки · голосов: {}", count(votes))),
            _ => Err(Error::Mismatch),
        }
    }
}

pub struct Audience {
    pub window: Window,
    /// Authoritative distinct aggregate, never a sum of per-book readers.
    pub distinct_readers: Option<u64>,
    pub book_opens: Option<u64>,
    pub creator_follows: Option<u64>,
    /// Book-follow relations, not unique people or creator subscribers.
    pub book_follow_relations: Option<u64>,
}

impl Audience {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        Ok(format!(
            "Аудитория переводчика\n{}\nУникальные зарегистрированные читатели: {}\nОткрытия книг: {}\nПодписчики переводчика: {}\nПодписки на книги (связи): {}",
            self.window.lines(now)?,
            count(self.distinct_readers), count(self.book_opens),
            count(self.creator_follows), count(self.book_follow_relations)
        ))
    }
}

pub struct BookStats {
    pub book: BookRef,
    pub days: Days,
    pub window: Window,
    pub opens: Option<u64>,
    pub readers: Option<u64>,
    pub bookmarks: Option<u64>,
    pub follows: Option<u64>,
    pub thanks: Option<u64>,
    pub work_rating: Rating,
    pub translation_rating: Rating,
}

impl BookStats {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        Ok(format!(
            "Статистика книги: {}\nВыбранный период: {} дн.\n{}\nОткрытия: {}\nЧитатели: {}\nЗакладки: {}\nПодписки: {}\nБлагодарности: {}\nОценка произведения: {}\nОценка перевода: {}",
            self.book.label()?, self.days.value(), self.window.lines(now)?,
            count(self.opens), count(self.readers), count(self.bookmarks), count(self.follows),
            count(self.thanks), self.work_rating.lines()?, self.translation_rating.lines()?
        ))
    }
}

#[derive(Clone, Copy)]
pub enum CampaignState {
    Active,
    Paused,
    Ended,
}

/// Initial editorial source only. No external Telegram/referral attribution
/// or local calculations of unique people, conversions, CTR or ROI.
pub struct Campaign {
    pub id: u64,
    pub book: BookRef,
    pub state: CampaignState,
    pub window: Window,
    pub opportunities: Option<u64>,
    pub dom_confirmed: Option<u64>,
    pub verified_views: Option<u64>,
    pub verified_clicks: Option<u64>,
}

impl Campaign {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        if !safe_id(self.id) {
            return Err(Error::Invalid);
        }
        let state = match self.state {
            CampaignState::Active => "Активна",
            CampaignState::Paused => "Приостановлена",
            CampaignState::Ended => "Завершена",
        };
        Ok(format!(
            "Кампания №{} · {}\nРедакционная кампания TOR · {state}\n{}\nВозможности показа: {}\nПодтверждения DOM: {}\nПроверенные просмотры: {}\nПроверенные клики: {}",
            self.id, self.book.label()?, self.window.lines(now)?,
            count(self.opportunities), count(self.dom_confirmed),
            count(self.verified_views), count(self.verified_clicks)
        ))
    }
}
