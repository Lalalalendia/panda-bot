//! Translate Telegram UTF-16 offsets without splitting a Unicode scalar.
pub const MAX_TEXT_BYTES: usize = 16384;
pub const MAX_ENTITIES: usize = 128;
pub const MAX_LINKS: usize = 32;

#[derive(Clone, Copy)]
pub enum EntityKind<'a> {
    Url,
    TextLink(&'a str),
    /// Adapter has explicitly classified this as a non-link entity.
    Other,
    Unsupported,
}

#[derive(Clone, Copy)]
pub struct Entity<'a> {
    pub offset: usize,
    pub length: usize,
    pub kind: EntityKind<'a>,
}

/// Shared validated source spans for all message detectors.
pub(in crate::guard) struct LinkSpan<'a> {
    pub start: usize,
    pub end: usize,
    pub target: &'a str,
}

pub(in crate::guard) fn link_spans<'a>(
    text: &'a str,
    entities: &[Entity<'a>],
) -> Result<Vec<LinkSpan<'a>>, ()> {
    if text.len() > MAX_TEXT_BYTES || entities.len() > MAX_ENTITIES {
        return Err(());
    }
    let mut offsets = vec![Some(0)];
    for (index, ch) in text.char_indices() {
        if ch.len_utf16() == 2 {
            offsets.push(None);
        }
        offsets.push(Some(index + ch.len_utf8()));
    }
    let mut links = Vec::new();
    for entity in entities {
        let end = entity.offset.checked_add(entity.length).ok_or(())?;
        let start = offsets.get(entity.offset).copied().flatten().ok_or(())?;
        let end = offsets.get(end).copied().flatten().ok_or(())?;
        if start >= end {
            return Err(());
        }
        let target = match entity.kind {
            EntityKind::Url => text.get(start..end).ok_or(())?,
            EntityKind::TextLink(target) => target,
            EntityKind::Other => continue,
            EntityKind::Unsupported => return Err(()),
        };
        links.push((start, end, target));
        if links.len() > MAX_LINKS {
            return Err(());
        }
    }
    links.sort_unstable_by_key(|(start, _, _)| *start);
    if links.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(());
    }
    Ok(links
        .into_iter()
        .map(|(start, end, target)| LinkSpan { start, end, target })
        .collect())
}

pub(super) fn targets<'a>(text: &'a str, entities: &[Entity<'a>]) -> Result<Vec<&'a str>, ()> {
    Ok(link_spans(text, entities)?
        .into_iter()
        .map(|link| link.target)
        .collect())
}
