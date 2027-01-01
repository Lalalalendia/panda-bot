//! Deliberately restricted HTTP(S) address grammar, not a WHATWG/IDNA parser.
//! Unsupported input is unknown, never silently rewritten or truncated.
pub const MAX_URL_BYTES: usize = 2048;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Scheme {
    Http,
    Https,
}

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Address {
    scheme: Scheme,
    pub host: String,
    port: u16,
    suffix: String,
}

pub(super) fn host(value: &str) -> Option<String> {
    let value = value.strip_suffix('.').unwrap_or(value);
    if value.len() > 253 || !value.is_ascii() || !value.contains('.') {
        return None;
    }
    let mut labels = value.split('.');
    if !labels.clone().all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return None;
    }
    // Numeric/ambiguous IP spellings are outside this DNS-only grammar.
    if !labels
        .next_back()?
        .as_bytes()
        .first()?
        .is_ascii_alphabetic()
    {
        return None;
    }
    Some(value.to_ascii_lowercase())
}

fn valid_suffix(value: &str) -> bool {
    let mut bytes = value.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            if !bytes.next().is_some_and(|x| x.is_ascii_hexdigit())
                || !bytes.next().is_some_and(|x| x.is_ascii_hexdigit())
            {
                return false;
            }
        } else if !(b.is_ascii_alphanumeric() || b"-._~:/?#[]@!            {
                return false;
            }
        } else if !(b.is_ascii_alphanumeric()
            || b"-._~:/?#[]@!$&'()*+,;=".contains(&b))
        {
            return false;
        }
    }'()*+,;=".contains(&b)) {
            return false;
        }
    }
    true
}

impl Address {
    pub fn parse(value: &str) -> Option<Self> {
        if value.len() > MAX_URL_BYTES || !value.is_ascii() {
            return None;
        }
        let (scheme, rest) = value.split_once("://")?;
        let (scheme, default_port) = if scheme.eq_ignore_ascii_case("https") {
            (Scheme::Https, 443)
        } else if scheme.eq_ignore_ascii_case("http") {
            (Scheme::Http, 80)
        } else {
            return None;
        };
        let boundary = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, suffix) = rest.split_at(boundary);
        let (name, port) = match authority.split_once(':') {
            Some((name, raw)) => {
                if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                (name, raw.parse::<u16>().ok().filter(|n| *n > 0)?)
            }
            None => (authority, default_port),
        };
        let host = host(name)?;
        if !valid_suffix(suffix) {
            return None;
        }
        // Do not guess browser/server path normalization or decoding.
        let path = suffix.split(['?', '#']).next().unwrap_or_default();
        if path.split('/').any(|segment| {
            let lower = segment.to_ascii_lowercase().replace("%2e", ".");
            lower == "." || lower == ".."
        }) {
            return None;
        }
        let suffix = if suffix.starts_with('/') {
            suffix.to_owned()
        } else {
            format!("/{suffix}")
        };
        Some(Self {
            scheme,
            host,
            port,
            suffix,
        })
    }

    pub fn differs_from_label(&self, label: &str) -> Option<bool> {
        if label.contains("://") {
            let shown = Self::parse(label)?;
            return Some(*self != shown);
        }
        // Bare DNS host only. Descriptive anchor text is not a displayed URL.
        Some(self.host != host(label)?)
    }
}

/// A deliberately limited ASCII typo comparison, not UTS #39.
/// Only compare with configured official hosts under the same last label.
pub(super) fn resembles(candidate: &str, official: &str) -> bool {
    if candidate == official || candidate.len().abs_diff(official.len()) > 1 {
        return false;
    }
    if candidate.contains("xn--") || official.contains("xn--") {
        return false;
    }
    let Some((a, suffix_a)) = candidate.rsplit_once('.') else {
        return false;
    };
    let Some((b, suffix_b)) = official.rsplit_once('.') else {
        return false;
    };
    if suffix_a != suffix_b || a.len().min(b.len()) < 4 {
        return false;
    }
    let (a, b) = if a.len() <= b.len() {
        (a.as_bytes(), b.as_bytes())
    } else {
        (b.as_bytes(), a.as_bytes())
    };
    if a.len() == b.len() {
        return a.iter().zip(b).filter(|(x, y)| x != y).count() == 1;
    }
    let first = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len());
    a.get(first..) == b.get(first + 1..)
}
