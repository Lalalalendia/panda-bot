//! Ephemeral, per-community keyed comparison, never exported or persisted.
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use super::{MAX_TARGETS, MAX_TARGET_BYTES, MAX_TEXT_BYTES};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Fingerprint {
    a: u64,
    b: u64,
    pub chars: usize,
}

pub(super) struct Keys {
    first: RandomState,
    second: RandomState,
}

impl Keys {
    pub fn new() -> Self {
        Self {
            first: RandomState::new(),
            second: RandomState::new(),
        }
    }

    /// Adapted from telegram-antispam-shield, MIT, src/text.rs at 659b2fbd
    /// (copyright 2026 contributors). License retained in docs/licenses.
    /// Keep punctuation, case, combining characters and joiners; normalize
    /// whitespace only. Unlike the donor, use independent local keys and
    /// include exact link targets. This is not a cryptographic digest.
    pub fn fingerprint(
        &self,
        text: &str,
        targets: &[&str],
        min_chars: usize,
    ) -> Result<Option<Fingerprint>, ()> {
        if text.len() > MAX_TEXT_BYTES
            || targets.len() > MAX_TARGETS
            || targets.iter().any(|target| target.len() > MAX_TARGET_BYTES)
        {
            return Err(());
        }
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let chars = normalized.chars().filter(|c| !c.is_whitespace()).count();
        if chars < min_chars {
            return Ok(None);
        }
        let input = (&normalized, targets);
        Ok(Some(Fingerprint {
            a: self.first.hash_one(input),
            b: self.second.hash_one(input),
            chars,
        }))
    }
}
