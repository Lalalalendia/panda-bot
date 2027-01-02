use super::{count, finance, operations, statistics, BookRef, Page, Report};
use crate::{safe_id, Error, Site};
use std::collections::BTreeSet;

fn listed<T>(
    title: &str,
    page: Page<T>,
    key: impl Fn(&T) -> u64,
    render: impl Fn(&T) -> Result<String, Error>,
    destination: String,
) -> Result<String, Error> {
    let info = page.info()?;
    let mut ids = BTreeSet::new();
    let rows = page
        .rows
        .iter()
        .map(|row| {
            let id = key(row);
            if !safe_id(id) || !ids.insert(id) {
                return Err(Error::Mismatch);
            }
            render(row)
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let contents = if rows.is_empty() {
        "В полученной выдаче нет записей.".to_owned()
    } else {
        rows.join("\n\n")
    };
    Ok(format!(
        "{title}\n{info}\n\n{contents}\n\nПодробнее на TOR: {destination}"
    ))
}

pub(super) fn report(value: Report, site: &Site, now: u64) -> Result<String, Error> {
    match value {
        Report::Sales(report) => Ok(format!("{}\n{}", report.lines(now)?, site.finance())),
        Report::Income(report) => Ok(format!("{}\n{}", report.lines(now)?, site.finance())),
        Report::Audience(report) => Ok(format!("{}\n{}", report.lines(now)?, site.creator_books())),
        Report::Issues(page) => listed(
            "Сообщения об ошибках текста",
            page,
            |row| row.book.id,
            |row| {
                Ok(format!(
                    "{}\nОжидают рассмотрения: {}\n{}",
                    row.book.label()?,
                    count(row.actionable),
                    site.issues(row.book.id)?
                ))
            },
            site.creator_books(),
        ),
        Report::Moderation(page) => listed(
            "Модерация регистрации книг",
            page,
            |row| row.book.id,
            |row| {
                Ok(format!(
                    "{} · {}\n{}",
                    row.book.label()?,
                    row.state.label(),
                    site.author_book(row.book.id)?
                ))
            },
            site.creator_books(),
        ),
        Report::Releases(page) => listed(
            "Результаты отложенного выпуска",
            page,
            |row| row.occurrence,
            |row| {
                Ok(format!(
                    "{} · {}\n{}",
                    row.book.label()?,
                    row.state.label(),
                    site.queue(row.book.id)?
                ))
            },
            site.creator_books(),
        ),
        Report::Queue(page) => listed(
            "Очереди публикаций",
            page,
            |row| row.book.id,
            |row: &operations::Queue| Ok(format!("{}\n{}", row.lines()?, site.queue(row.book.id)?)),
            site.creator_books(),
        ),
        Report::Import(page) => listed(
            "Предварительный импорт: выберите свою книгу на TOR",
            page,
            |row| row.id,
            |row: &BookRef| Ok(format!("{}\n{}", row.label()?, site.import(row.id)?)),
            site.creator_books(),
        ),
        Report::BookSelector(page) => listed(
            "Статистика: выберите книгу и период 1/7/30/90 дней",
            page,
            |row| row.id,
            |row| {
                Ok(format!(
                    "{}\n/book_stats {} 30\n{}",
                    row.label()?,
                    row.id,
                    site.stats(row.id)?
                ))
            },
            site.creator_books(),
        ),
        Report::BookStats(report) => Ok(format!(
            "{}\n{}",
            report.lines(now)?,
            site.stats(report.book.id)?
        )),
        Report::Payouts(page) => listed(
            "Мои заявки на выплаты",
            page,
            |row| row.id,
            |row: &finance::Payout| row.lines(now),
            site.finance(),
        ),
        Report::Teams(teams) => {
            let prefix = format!(
                "Мои команды\nВходящие приглашения: {}\nМои заявки: {}",
                count(teams.incoming_invitations),
                count(teams.own_applications)
            );
            listed(
                &prefix,
                teams.page,
                |row| row.id,
                |row| Ok(format!("{}\n{}", row.lines()?, site.team(row.id)?)),
                site.teams(),
            )
        }
        Report::Campaigns(page) => listed(
            "Собственные редакционные кампании",
            page,
            |row| row.id,
            |row: &statistics::Campaign| {
                Ok(format!(
                    "{}\n{}",
                    row.lines(now)?,
                    site.author_book(row.book.id)?
                ))
            },
            site.creator_books(),
        ),
    }
}
