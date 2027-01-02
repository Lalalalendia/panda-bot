//! Current book and team facts from TOR, not a local workflow engine.
use super::{count, timestamp, BookRef, Page};
use crate::{safe_id, site::label, Error};

pub struct IssueSummary {
    pub book: BookRef,
    pub actionable: Option<u64>,
}

#[derive(Clone, Copy)]
pub enum ModerationState {
    Pending,
    Approved,
    Rejected,
}

impl ModerationState {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pending => "На рассмотрении",
            Self::Approved => "Одобрено",
            Self::Rejected => "Отклонено",
        }
    }
}

pub struct ModerationSummary {
    pub book: BookRef,
    /// Current registration review only, not inferred catalog visibility.
    pub state: ModerationState,
}

#[derive(Clone, Copy)]
pub enum ReleaseState {
    FirstCommitted,
    RepublicationCommitted,
    Blocked,
    Waiting,
    Paused,
    Empty,
    Unavailable,
}

impl ReleaseState {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::FirstCommitted => "Первый выпуск подтверждён",
            Self::RepublicationCommitted => "Повторный выпуск подтверждён",
            Self::Blocked => "Выпуск заблокирован",
            Self::Waiting => "Ожидает или изменён порядок; не окончательный сбой",
            Self::Paused => "Расписание приостановлено",
            Self::Empty => "Пустой слот",
            Self::Unavailable => "Источник состояния недоступен",
        }
    }
}

pub struct ReleaseSummary {
    pub book: BookRef,
    pub occurrence: u64,
    pub state: ReleaseState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QueueState {
    Enabled,
    Disabled,
    Blocked,
}

pub struct Queue {
    pub book: BookRef,
    pub state: QueueState,
    pub waiting: Option<u64>,
    pub ready: Option<u64>,
    pub legacy_timers: Option<u64>,
    /// Canonical preview; Panda never calculates the next slot or reserve.
    pub next: Option<u64>,
    pub last: Option<u64>,
    pub reserve_days: Option<u64>,
}

impl Queue {
    pub(super) fn lines(&self) -> Result<String, Error> {
        if matches!((self.ready, self.waiting), (Some(ready), Some(waiting)) if ready > waiting)
            || (self.state != QueueState::Enabled
                && (self.next.is_some() || self.last.is_some() || self.reserve_days.is_some()))
            || self.next.is_some_and(|next| next == 0)
            || self.last.is_some_and(|last| last == 0)
            || matches!((self.next, self.last), (Some(next), Some(last)) if next > last)
            || (self.waiting == Some(0) && (self.next.is_some() || self.last.is_some()))
        {
            return Err(Error::Mismatch);
        }
        let state = match self.state {
            QueueState::Enabled => "Включено",
            QueueState::Disabled => "Выключено",
            QueueState::Blocked => "Фронтир заблокирован",
        };
        let msk = |value: Option<u64>| {
            value.map_or_else(
                || Ok("нет данных".to_owned()),
                |date| timestamp(date, 10_800),
            )
        };
        Ok(format!(
            "{}\nРасписание: {state}\nОжидают: {} · готовы: {}\nСтарые индивидуальные таймеры: {}\nБлижайший слот (МСК): {}\nПоследний слот (МСК): {}\nЗапас дней: {}",
            self.book.label()?, count(self.waiting), count(self.ready),
            count(self.legacy_timers), msk(self.next)?, msk(self.last)?,
            count(self.reserve_days)
        ))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TeamRole {
    Member,
    Owner,
}

pub struct Team {
    pub id: u64,
    pub title: String,
    pub role: TeamRole,
    pub public_members: Option<u64>,
    /// Only an authorized owner may receive this count, never a member list.
    pub applications_to_review: Option<u64>,
}

impl Team {
    pub(super) fn lines(&self) -> Result<String, Error> {
        if !safe_id(self.id)
            || (self.role != TeamRole::Owner && self.applications_to_review.is_some())
        {
            return Err(Error::Denied);
        }
        let role = match self.role {
            TeamRole::Member => "Участник",
            TeamRole::Owner => "Владелец",
        };
        let mut text = format!(
            "{} · {role}\nПубличные участники: {}",
            label(&self.title)?,
            count(self.public_members)
        );
        if self.role == TeamRole::Owner {
            text.push_str(&format!(
                "\nЗаявки на рассмотрении: {}",
                count(self.applications_to_review)
            ));
        }
        Ok(text)
    }
}

pub struct Teams {
    pub incoming_invitations: Option<u64>,
    pub own_applications: Option<u64>,
    pub page: Page<Team>,
}
