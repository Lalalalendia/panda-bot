//! Exact integer PC presentation of TOR ledger projections.
use super::{count, timestamp, Window};
use crate::{safe_id, Error};

/// TOR displays one PC per 100 existing minor units. No FX or float math.
pub fn pc(minor: i64) -> String {
    let magnitude = minor.unsigned_abs();
    let sign = if minor < 0 { "-" } else { "" };
    if magnitude % 100 == 0 {
        format!("{sign}{} PC", magnitude / 100)
    } else {
        format!("{sign}{},{:02} PC", magnitude / 100, magnitude % 100)
    }
}

fn money(value: Option<i64>, nonnegative: bool) -> Result<String, Error> {
    if nonnegative && value.is_some_and(|v| v < 0) {
        return Err(Error::Mismatch);
    }
    Ok(value.map_or_else(|| "нет данных".to_owned(), pc))
}

/// Current authorized book-sales aggregate, not own earnings or deposits.
pub struct Sales {
    pub window: Window,
    pub purchases: Option<u64>,
    pub gross_minor: Option<i64>,
    pub refunded_minor: Option<i64>,
    pub net_minor: Option<i64>,
}

impl Sales {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        Ok(format!(
            "Продажи глав\n{}\nПокупки: {}\nПродажи до корректировок: {}\nВозвраты: {}\nПродажи после корректировок: {}",
            self.window.lines(now)?,
            count(self.purchases),
            money(self.gross_minor, true)?,
            money(self.refunded_minor, true)?,
            money(self.net_minor, false)?
        ))
    }
}

/// Point-in-time balance, distinct from period earnings.
pub struct Balance {
    pub as_of: u64,
    pub available_minor: Option<i64>,
    pub immature_minor: Option<i64>,
    pub held_minor: Option<i64>,
    pub reserved_minor: Option<i64>,
}

/// Only the authenticated historical earning recipient's own ledger facts.
pub struct Income {
    pub window: Window,
    pub gross_minor: Option<i64>,
    pub adjustment_minor: Option<i64>,
    pub net_minor: Option<i64>,
    pub balance: Option<Balance>,
}

impl Income {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        let mut text = format!(
            "Личный доход\n{}\nНачислено: {}\nКорректировки: {}\nЧистый доход: {}",
            self.window.lines(now)?,
            money(self.gross_minor, true)?,
            money(self.adjustment_minor, false)?,
            money(self.net_minor, false)?
        );
        if let Some(balance) = &self.balance {
            if balance.as_of == 0 || balance.as_of > now {
                return Err(Error::Stale);
            }
            text.push_str(&format!(
                "\n\nБаланс на {} UTC\nДоступно: {}\nОжидает созревания: {}\nУдержано: {}\nРезерв: {}",
                timestamp(balance.as_of, 0)?,
                money(balance.available_minor, true)?,
                money(balance.immature_minor, true)?,
                money(balance.held_minor, true)?,
                money(balance.reserved_minor, true)?
            ));
        } else {
            text.push_str("\n\nТекущий баланс: нет данных");
        }
        Ok(text)
    }
}

#[derive(Clone, Copy)]
pub enum PayoutState {
    Pending,
    Rejected,
    Posted,
}

impl PayoutState {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pending => "На рассмотрении",
            Self::Rejected => "Отклонена",
            Self::Posted => "Проведена в учёте TOR; внешнее перечисление не подтверждено",
        }
    }
}

pub struct Payout {
    pub id: u64,
    pub amount_minor: i64,
    pub state: PayoutState,
    pub created_at: u64,
    pub decided_at: Option<u64>,
}

impl Payout {
    pub(super) fn lines(&self, now: u64) -> Result<String, Error> {
        if !safe_id(self.id)
            || self.amount_minor <= 0
            || self.created_at == 0
            || self.created_at > now
        {
            return Err(Error::Mismatch);
        }
        let decision = match (self.state, self.decided_at) {
            (PayoutState::Pending, None) => "Решение ещё не принято".to_owned(),
            (PayoutState::Rejected | PayoutState::Posted, Some(date))
                if (self.created_at..=now).contains(&date) =>
            {
                format!("Решение: {} UTC", timestamp(date, 0)?)
            }
            _ => return Err(Error::Mismatch),
        };
        Ok(format!(
            "Заявка №{} · {}\n{}\nСоздана: {} UTC\n{decision}",
            self.id,
            pc(self.amount_minor),
            self.state.label(),
            timestamp(self.created_at, 0)?
        ))
    }
}
