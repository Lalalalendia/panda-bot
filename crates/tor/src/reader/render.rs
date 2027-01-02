use super::*;
use crate::{safe_id, site::label};
use std::collections::BTreeSet;

const PAGE_LIMIT: usize = 6;

fn page_info<T>(page: &Page<T>) -> Result<String, Error> {
    let len = page.rows.len() as u64;
    if page.rows.len() > PAGE_LIMIT || (len == 0 && page.more) {
        return Err(Error::Mismatch);
    }
    let count = match page.total {
        Count::Exact(n) if n >= len && (n > len) == page.more => format!("Всего: {n}"),
        Count::Approximate(n) if n >= len => format!("Примерно: {n}"),
        Count::Unknown => "Общее количество неизвестно".to_owned(),
        _ => return Err(Error::Mismatch),
    };
    Ok(if page.more {
        format!("{count} · показана первая часть")
    } else {
        count
    })
}

fn unique(mut ids: impl Iterator<Item = u64>) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    if ids.all(|id| safe_id(id) && seen.insert(id)) {
        Ok(())
    } else {
        Err(Error::Mismatch)
    }
}

fn book_title(book: &Book, viewer: Viewer) -> Result<&str, Error> {
    if !safe_id(book.id) || (book.visibility == Visibility::LinkedOnly && !viewer.bound()) {
        return Err(Error::Denied);
    }
    label(&book.title)
}

fn list(title: &str, info: String, rows: Vec<String>, destination: String) -> String {
    let contents = if rows.is_empty() {
        "В полученной выдаче нет записей.".to_owned()
    } else {
        rows.join("\n\n")
    };
    format!("{title}\n{info}\n\n{contents}\n\nОткрыть на TOR: {destination}")
}

fn books(
    site: &Site,
    viewer: Viewer,
    command: ReadCommand,
    basis: BookBasis,
    page: Page<Book>,
) -> Result<String, Error> {
    let title = match (command, basis) {
        (ReadCommand::Search, BookBasis::Search) => "Результаты поиска".to_owned(),
        (ReadCommand::New, BookBasis::New) => "Новые книги".to_owned(),
        (ReadCommand::Popular, BookBasis::Popular { window_minutes, .. }) => {
            format!("Популярные книги · период {window_minutes} мин.")
        }
        (ReadCommand::Recommendations, BookBasis::Personalized { .. }) if viewer.bound() => {
            "Персональные рекомендации TOR".to_owned()
        }
        _ => return Err(Error::Mismatch),
    };
    let info = page_info(&page)?;
    unique(page.rows.iter().map(|book| book.id))?;
    let rows = page
        .rows
        .iter()
        .map(|book| {
            let title = book_title(book, viewer)?;
            let chapters = book.published_chapters.map_or_else(
                || "Количество глав неизвестно".to_owned(),
                |count| format!("Опубликовано глав: {count}"),
            );
            Ok(format!("{title}\n{chapters}\n{}", site.book(book.id)?))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let destination = if command == ReadCommand::Recommendations {
        site.recommendations()
    } else {
        site.catalog()
    };
    Ok(list(&title, info, rows, destination))
}

fn collections(site: &Site, page: Page<Collection>) -> Result<String, Error> {
    let info = page_info(&page)?;
    unique(page.rows.iter().map(|row| row.id))?;
    let rows = page
        .rows
        .iter()
        .map(|row| {
            if !row.public_basic {
                return Err(Error::Denied);
            }
            Ok(format!(
                "{}\n{}",
                label(&row.title)?,
                site.collection(row.id)?
            ))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(list(
        "Публичные подборки",
        info,
        rows,
        site.home().to_owned(),
    ))
}

fn library(site: &Site, page: Page<LibraryEntry>) -> Result<String, Error> {
    let info = page_info(&page)?;
    // One row per book in the first-page projection; category selection and
    // canonical overlap resolution belong to TOR.
    unique(page.rows.iter().map(|row| row.book_id))?;
    let rows = page
        .rows
        .iter()
        .map(|row| {
            let (category, destination) = match row.kind {
                LibraryKind::Saved => ("Сохранено", site.book(row.book_id)?),
                LibraryKind::Reading => ("Читаю", site.book(row.book_id)?),
                LibraryKind::Purchased => ("Купленные главы", site.purchases()),
                LibraryKind::SavedFreeArchive => {
                    ("Архив сохранённых глав", site.saved_list(row.book_id)?)
                }
            };
            let unread = match row.unread_updates {
                Unread::Exact(n) if n < 100 => n.to_string(),
                Unread::Capped => "100+".to_owned(),
                Unread::Unknown => "нет данных".to_owned(),
                _ => return Err(Error::Mismatch),
            };
            Ok(format!(
                "{} · {category}\nНепрочитанные обновления: {unread}\n{destination}",
                label(&row.title)?
            ))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(list("Моя библиотека", info, rows, site.library()))
}

fn position(site: &Site, value: Option<Position>) -> Result<String, Error> {
    let Some(value) = value else {
        return Ok(format!(
            "Нет доступной сохранённой позиции.\n{}",
            site.library()
        ));
    };
    let title = label(&value.title)?;
    let chapter = value.chapter.as_deref().map(label).transpose()?;
    let destination = match value.target {
        ContinueTarget::Reader(id) => site.chapter(id)?,
        ContinueTarget::SavedFree(id) => site.saved(id)?,
        ContinueTarget::Purchases if chapter.is_none() => site.purchases(),
        ContinueTarget::Purchases => return Err(Error::Mismatch),
    };
    let detail = chapter.map_or_else(
        || "Точная позиция не указана TOR".to_owned(),
        |value| value.to_owned(),
    );
    Ok(format!(
        "Продолжить чтение\n{title}\n{detail}\n{destination}"
    ))
}

fn digest(site: &Site, viewer: Viewer, digest: Digest, now: u64) -> Result<String, Error> {
    if digest.start == 0 || digest.start >= digest.end || digest.end > now {
        return Err(Error::Stale);
    }
    let title = match digest.cadence {
        Cadence::Daily => "Предпросмотр ежедневной сводки библиотеки",
        Cadence::Weekly => "Предпросмотр еженедельной сводки библиотеки",
    };
    let page = digest.updates;
    let info = page_info(&page)?;
    unique(page.rows.iter().map(|row| row.book.id))?;
    let rows = page
        .rows
        .iter()
        .map(|row| {
            if row.new_chapters == 0 && row.new_books == 0 && row.opened_free == 0 {
                return Err(Error::Mismatch);
            }
            Ok(format!(
                "{}\nНовые главы: {} · новые книги: {} · открыто бесплатно: {}\n{}",
                book_title(&row.book, viewer)?,
                row.new_chapters,
                row.new_books,
                row.opened_free,
                site.book(row.book.id)?
            ))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(list(title, info, rows, site.library()))
}

pub(super) fn projection(
    value: Projection,
    site: &Site,
    viewer: Viewer,
    command: ReadCommand,
    now: u64,
) -> Result<String, Error> {
    if !viewer.bound() && !command.public() {
        return Err(Error::Denied);
    }
    match (command, value) {
        (id, Projection::Unavailable(actual)) if id == actual => Err(Error::Unavailable),
        (
            ReadCommand::Search
            | ReadCommand::New
            | ReadCommand::Popular
            | ReadCommand::Recommendations,
            Projection::Books { basis, page },
        ) => books(site, viewer, command, basis, page),
        (ReadCommand::Collections, Projection::Collections(page)) => collections(site, page),
        (ReadCommand::Library, Projection::Library(page)) => library(site, page),
        (ReadCommand::Continue, Projection::Continue(value)) => position(site, value),
        (ReadCommand::Digest, Projection::Digest(value)) => digest(site, viewer, value, now),
        (ReadCommand::Support, Projection::Support) => Ok(format!(
            "Поддержка TOR\nОбращения и ответы доступны на сайте.\n{}",
            site.support()
        )),
        _ => Err(Error::Mismatch),
    }
}
