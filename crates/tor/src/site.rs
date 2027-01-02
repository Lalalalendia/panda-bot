//! Construct links only from a configured canonical TOR origin and typed IDs.
use crate::{safe_id, Error};

pub struct Site(String);

impl Site {
    pub fn from_config(value: &str) -> Result<Self, Error> {
        let host = value.strip_prefix("https://").ok_or(Error::Invalid)?;
        if host.len() > 253
            || !host.contains('.')
            || host
                .rsplit('.')
                .next()
                .is_none_or(|last| last.bytes().all(|byte| byte.is_ascii_digit()))
            || !host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && label.as_bytes()[0].is_ascii_alphanumeric()
                    && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                    && label.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            })
        {
            return Err(Error::Invalid);
        }
        Ok(Self(value.to_owned()))
    }

    pub(crate) fn home(&self) -> &str {
        &self.0
    }

    pub(crate) fn catalog(&self) -> String {
        format!("{}/catalog", self.0)
    }

    pub(crate) fn library(&self) -> String {
        format!("{}/me/library", self.0)
    }

    pub(crate) fn recommendations(&self) -> String {
        format!("{}/me/recommendations", self.0)
    }

    pub(crate) fn purchases(&self) -> String {
        format!("{}/me/purchases", self.0)
    }

    pub(crate) fn support(&self) -> String {
        format!("{}/support", self.0)
    }

    pub(crate) fn mail(&self) -> String {
        format!("{}/mail", self.0)
    }

    pub(crate) fn book(&self, id: u64) -> Result<String, Error> {
        self.object("books", id, "")
    }

    pub(crate) fn collection(&self, id: u64) -> Result<String, Error> {
        self.object("collections", id, "")
    }

    pub(crate) fn chapter(&self, id: u64) -> Result<String, Error> {
        self.object("reader", id, "")
    }

    pub(crate) fn saved(&self, id: u64) -> Result<String, Error> {
        self.object("me/library/saved", id, "")
    }

    pub(crate) fn saved_list(&self, id: u64) -> Result<String, Error> {
        self.object("me/library", id, "/saved")
    }

    pub(crate) fn comments(&self, id: u64) -> Result<String, Error> {
        self.object("books", id, "/comments")
    }

    pub(crate) fn login(&self) -> String {
        format!("{}/login", self.0)
    }

    pub(crate) fn security(&self) -> String {
        format!("{}/me/security/sessions", self.0)
    }

    pub(crate) fn creator_books(&self) -> String {
        format!("{}/me/books", self.0)
    }

    pub(crate) fn finance(&self) -> String {
        format!("{}/me/finance", self.0)
    }

    pub(crate) fn teams(&self) -> String {
        format!("{}/me/teams", self.0)
    }

    pub(crate) fn author_book(&self, id: u64) -> Result<String, Error> {
        self.object("me/books", id, "")
    }

    pub(crate) fn stats(&self, id: u64) -> Result<String, Error> {
        self.object("books", id, "/stats")
    }

    pub(crate) fn issues(&self, id: u64) -> Result<String, Error> {
        self.object("me/books", id, "/issues")
    }

    pub(crate) fn queue(&self, id: u64) -> Result<String, Error> {
        self.object("me/books", id, "/settings/delayed-publication")
    }

    pub(crate) fn import(&self, id: u64) -> Result<String, Error> {
        self.object("me/books", id, "/chapters/import")
    }

    pub(crate) fn team(&self, id: u64) -> Result<String, Error> {
        self.object("me/teams", id, "")
    }

    fn object(&self, path: &str, id: u64, suffix: &str) -> Result<String, Error> {
        if !safe_id(id) {
            return Err(Error::Invalid);
        }
        Ok(format!("{}/{path}/{id}{suffix}", self.0))
    }
}

/// User-created titles are untrusted even after access checks. Keep them on
/// one plain-text line and reject bidi override and embedded URL schemes.
/// Canonical links are emitted separately; Telegram previews stay disabled.
pub(crate) fn label(value: &str) -> Result<&str, Error> {
    if value.trim().is_empty()
        || value.len() > 640
        || value.encode_utf16().count() > 160
        || value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || value.contains("://")
    {
        return Err(Error::Invalid);
    }
    Ok(value)
}
