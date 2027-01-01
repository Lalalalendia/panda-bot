use crate::guard::policy::Community;

pub const MAX_TEXT_BYTES: usize = 16384;
pub const MAX_LINKS: usize = 128;
const MAX_NORMALIZED_BYTES: usize = 32768;
const MAX_PHRASES: usize = 32;
const MAX_PHRASE_BYTES: usize = 128;

#[derive(Clone, Copy)]
pub struct Phrase<'a> {
    pub id: u64,
    pub text: &'a str,
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub community: Community,
    pub policy_revision: u64,
    /// Number of distinct evidence families required (2 or 3).
    pub min_families: u8,
    /// None disables this feature; no production defaults.
    pub link_threshold: Option<usize>,
    pub word_splitter: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigError {
    Scope,
    Limits,
    InvalidPhrase,
    DuplicatePhrase,
}

pub struct Rules {
    pub(super) settings: Settings,
    phrases: Vec<(u64, String)>,
}

impl Rules {
    pub fn compile(settings: Settings, phrases: &[Phrase<'_>]) -> Result<Self, ConfigError> {
        if !settings.community.valid() || settings.policy_revision == 0 {
            return Err(ConfigError::Scope);
        }
        if !(2..=3).contains(&settings.min_families)
            || settings
                .link_threshold
                .is_some_and(|n| !(2..=MAX_LINKS).contains(&n))
            || phrases.len() > MAX_PHRASES
        {
            return Err(ConfigError::Limits);
        }
        let mut compiled: Vec<(u64, String)> = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            if phrase.id == 0 || phrase.text.len() > MAX_PHRASE_BYTES {
                return Err(ConfigError::InvalidPhrase);
            }
            let normalized = normalize(phrase.text).ok_or(ConfigError::InvalidPhrase)?;
            if normalized.split_whitespace().count() < 2 {
                return Err(ConfigError::InvalidPhrase);
            }
            if compiled
                .iter()
                .any(|(id, text)| *id == phrase.id || *text == normalized)
            {
                return Err(ConfigError::DuplicatePhrase);
            }
            compiled.push((phrase.id, normalized));
        }
        compiled.sort_unstable_by_key(|(id, _)| *id);
        Ok(Self {
            settings,
            phrases: compiled,
        })
    }

    pub(super) fn matched_ids(&self, normalized: &str) -> Vec<u64> {
        self.phrases
            .iter()
            .filter(|(_, phrase)| normalized.contains(phrase.as_str()))
            .map(|(id, _)| *id)
            .collect()
    }
}

/// A bounded word-sequence representation. Do not retain or log it.
/// Not full Unicode normalization, transliteration, or confusable folding.
pub(super) fn normalize(text: &str) -> Option<String> {
    if text.len() > MAX_TEXT_BYTES {
        return None;
    }
    let mut result = String::with_capacity(text.len() + 2);
    result.push(' ');
    for c in text.chars() {
        if c.is_alphanumeric() {
            result.extend(c.to_lowercase());
        } else if !result.ends_with(' ') {
            result.push(' ');
        }
        if result.len() >= MAX_NORMALIZED_BYTES {
            return None;
        }
    }
    if !result.ends_with(' ') {
        result.push(' ');
    }
    Some(result)
}
