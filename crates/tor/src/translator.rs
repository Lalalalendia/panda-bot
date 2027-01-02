//! PANDA-TOR-02: actor-scoped authoritative translator projections.
//! No local ledger, analytics, scheduler or account/ownership decisions.
use crate::{
    reader::{Count, Query, ReadCommand},
    safe_id, site::label, Error, Site,
};
use std::num::NonZeroU64;

pub mod finance;
pub mod operations;
pub mod statistics;
mod render;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Days {
    One,
    Seven,
    Thirty,
    Ninety,
}

impl Days {
    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw {
            "1" => Ok(Self::One),
            "7" => Ok(Self::Seven),
            "30" => Ok(Self::Thirty),
            "90" => Ok(Self::Ninety),
            _ => Err(Error::Invalid),
        }
    }

    pub fn value(self) -> u64 {
        match self {
            Self::One => 1,
            Self::Seven => 7,
            Self::Thirty => 30,
            Self::Ninety => 90,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Coverage {
    Complete,
    Partial,
    Unknown,
}

impl Coverage {
    fn label(self) -> &'static str {
        match self {
            Self::Complete => "полное",
            Self::Partial => "частичное",
            Self::Unknown => "неизвестно",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Window {
    pub start: u64,
    pub end: u64,
    pub coverage: Coverage,
}

impl Window {
    fn lines(self, now: u64) -> Result<String, Error> {
        if self.start == 0 || self.start >= self.end || self.end > now {
            return Err(Error::Stale);
        }
        Ok(format!(
            "Период (UTC): {} — {}\nПокрытие: {}",
            timestamp(self.start, 0)?,
            timestamp(self.end, 0)?,
            self.coverage.label()
        ))
    }
}

// Bounded proleptic Gregorian conversion for source timestamps; this is
// presentation only, never the canonical calculation of reporting windows.
fn timestamp(seconds: u64, offset: u64) -> Result<String, Error> {
    let seconds = seconds.checked_add(offset).filter(|v| *v <= 253_402_300_799)
        .ok_or(Error::Invalid)?;
    let day = (seconds / 86_400) as i64 + 719_468;
    let era = day / 146_097;
    let doe = day - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year + i64::from(month <= 2);
    Ok(format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02}:{:02}",
        seconds / 3_600 % 24,
        seconds / 60 % 60,
        seconds % 60
    ))
}

fn count(value: Option<u64>) -> String {
    value.map_or_else(|| "нет данных".to_owned(), |value| value.to_string())
}

pub struct BookRef {
    pub id: u64,
    pub revision: NonZeroU64,
    pub title: String,
}

impl BookRef {
    fn label(&self) -> Result<&str, Error> {
        if !safe_id(self.id) {
            return Err(Error::Invalid);
        }
        label(&self.title)
    }
}

/// A bounded page already filtered and ordered by live TOR permissions.
pub struct Page<T> {
    pub rows: Vec<T>,
    pub total: Count,
    pub more: bool,
}

impl<T> Page<T> {
    fn info(&self) -> Result<String, Error> {
        let n = self.rows.len() as u64;
        if n > 6 || (n == 0 && self.more) {
            return Err(Error::Mismatch);
        }
        let count = match self.total {
            Count::Exact(total) if total >= n && (total > n) == self.more => format!("Всего: {total}"),
            Count::Approximate(total) if total >= n => format!("Примерно: {total}"),
            Count::Unknown => "Общее количество неизвестно".to_owned(),
            _ => return Err(Error::Mismatch),
        };
        Ok(if self.more { format!("{count} · первая часть") } else { count })
    }
}

pub enum Report {
    Sales(finance::Sales),
    Income(finance::Income),
    Audience(statistics::Audience),
    Issues(Page<operations::IssueSummary>),
    Moderation(Page<operations::ModerationSummary>),
    Releases(Page<operations::ReleaseSummary>),
    Queue(Page<operations::Queue>),
    Import(Page<BookRef>),
    BookSelector(Page<BookRef>),
    BookStats(statistics::BookStats),
    Payouts(Page<finance::Payout>),
    Teams(operations::Teams),
    Campaigns(Page<statistics::Campaign>),
}

impl Report {
    pub fn command(&self) -> ReadCommand {
        match self {
            Self::Sales(_) => ReadCommand::Sales,
            Self::Income(_) => ReadCommand::Income,
            Self::Audience(_) => ReadCommand::Audience,
            Self::Issues(_) => ReadCommand::Issues,
            Self::Moderation(_) => ReadCommand::Moderation,
            Self::Releases(_) => ReadCommand::Releases,
            Self::Queue(_) => ReadCommand::Queue,
            Self::Import(_) => ReadCommand::Import,
            Self::BookSelector(_) | Self::BookStats(_) => ReadCommand::BookStats,
            Self::Payouts(_) => ReadCommand::Payouts,
            Self::Teams(_) => ReadCommand::Teams,
            Self::Campaigns(_) => ReadCommand::Campaigns,
        }
    }

    pub(crate) fn render(self, site: &Site, query: &Query, now: u64) -> Result<String, Error> {
        if self.command() != query.command() {
            return Err(Error::Mismatch);
        }
        match (&self, query) {
            (Self::BookStats(report), Query::BookStats { book_id, days })
                if report.book.id == *book_id && report.days == *days => {}
            (Self::BookStats(_), _) | (_, Query::BookStats { .. }) => return Err(Error::Mismatch),
            _ => {}
        }
        render::report(self, site, now)
    }
}

#[cfg(test)]
mod tests;
