//! Private translator notification projections of committed TOR facts.
//! The existing notices::prepare owns scope, freshness, consent and staging.
use super::{
    finance::{pc, PayoutState},
    operations::{ModerationState, Queue, ReleaseState},
    BookRef,
};
use crate::{site::label, Error, Site};

#[derive(Clone, Copy)]
pub enum SaleFact {
    Purchase,
    Refund,
    Swap,
}

#[derive(Clone, Copy)]
pub enum TeamFact {
    Invitation,
    Application,
    Accepted,
    Rejected,
    Withdrawn,
    Superseded,
}

pub enum Notice {
    Sales {
        book: BookRef,
        fact: SaleFact,
        amount_minor: i64,
    },
    Income {
        change_minor: i64,
    },
    Issues {
        book: BookRef,
        actionable: u64,
    },
    Moderation {
        book: BookRef,
        state: ModerationState,
    },
    Release {
        book: BookRef,
        state: ReleaseState,
    },
    /// TOR supplies the exact current low/recovered episode. No local threshold.
    Queue {
        queue: Queue,
        recovered: bool,
    },
    Payout {
        state: PayoutState,
        amount_minor: i64,
    },
    Team {
        title: String,
        fact: TeamFact,
    },
}

impl Notice {
    pub fn feature(&self) -> &'static str {
        match self {
            Self::Sales { .. } => "F13",
            Self::Income { .. } => "F14",
            Self::Issues { .. } => "F16",
            Self::Moderation { .. } => "F17",
            Self::Release { .. } => "F18",
            Self::Queue { .. } => "F19",
            Self::Payout { .. } => "F22",
            Self::Team { .. } => "F23",
        }
    }

    pub(crate) fn render(&self, site: &Site) -> Result<String, Error> {
        match self {
            Self::Sales {
                book,
                fact,
                amount_minor,
            } if *amount_minor >= 0 => {
                let event = match fact {
                    SaleFact::Purchase => "Зафиксирована покупка",
                    SaleFact::Refund => "Зафиксирован возврат",
                    SaleFact::Swap => "Зафиксирован обмен редакции",
                };
                Ok(format!(
                    "{event}\n{}\nСумма операции: {}\n{}",
                    book.label()?,
                    pc(*amount_minor),
                    site.stats(book.id)?
                ))
            }
            Self::Income { change_minor } => Ok(format!(
                "Изменение личного дохода\n{}\n{}",
                pc(*change_minor),
                site.finance()
            )),
            Self::Issues { book, actionable } if *actionable > 0 => Ok(format!(
                "Новые сообщения об ошибках текста\n{}\nОжидают рассмотрения: {actionable}\n{}",
                book.label()?,
                site.issues(book.id)?
            )),
            Self::Moderation {
                book,
                state: state @ (ModerationState::Approved | ModerationState::Rejected),
            } => Ok(format!(
                "Решение по регистрации книги\n{} · {}\n{}",
                book.label()?,
                state.label(),
                site.author_book(book.id)?
            )),
            Self::Release {
                book,
                state:
                    state @ (ReleaseState::FirstCommitted
                    | ReleaseState::RepublicationCommitted
                    | ReleaseState::Blocked),
            } => Ok(format!(
                "Отложенный выпуск\n{} · {}\n{}",
                book.label()?,
                state.label(),
                site.queue(book.id)?
            )),
            Self::Queue { queue, recovered } => {
                if queue.state != super::operations::QueueState::Enabled {
                    return Err(Error::Mismatch);
                }
                let heading = if *recovered {
                    "Запас очереди восстановлен"
                } else {
                    "Малый запас очереди"
                };
                Ok(format!(
                    "{heading}\n{}\n{}",
                    queue.lines()?,
                    site.queue(queue.book.id)?
                ))
            }
            Self::Payout {
                state: state @ (PayoutState::Rejected | PayoutState::Posted),
                amount_minor,
            } if *amount_minor > 0 => Ok(format!(
                "Решение по моей выплате\n{}\n{}\n{}",
                state.label(),
                pc(*amount_minor),
                site.finance()
            )),
            Self::Team { title, fact } => {
                let status = match fact {
                    TeamFact::Invitation => "Новое приглашение",
                    TeamFact::Application => "Новая заявка",
                    TeamFact::Accepted => "Принято",
                    TeamFact::Rejected => "Отклонено",
                    TeamFact::Withdrawn => "Отозвано",
                    TeamFact::Superseded => "Заменено новым состоянием",
                };
                Ok(format!(
                    "Команда: {}\n{status}\n{}",
                    label(title)?,
                    site.teams()
                ))
            }
            _ => Err(Error::Mismatch),
        }
    }
}
