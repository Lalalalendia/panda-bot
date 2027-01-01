//! Adapted from telegram-antispam-shield (MIT), src/text.rs at 659b2fb.
//! Copyright (c) 2026 telegram-antispam-shield contributors.
//! License: docs/licenses/telegram-antispam-shield-MIT.txt.
//! The splitter set is deliberately narrower; this is weak evidence only.

fn is_word_splitter(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{200B}' | '\u{2060}' | '\u{FEFF}')
}

pub fn hides_characters_in_words(text: &str) -> bool {
    let mut before_word_char = false;
    let mut pending_splitter = false;
    for c in text.chars() {
        if is_word_splitter(c) {
            pending_splitter = before_word_char;
            continue;
        }
        let word_char = c.is_alphanumeric();
        if word_char && pending_splitter {
            return true;
        }
        pending_splitter = false;
        before_word_char = word_char;
    }
    false
}

