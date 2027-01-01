use super::super::policy::{
    authorize, AccessError, AccessRequest, Capability, Community, Current, Grant,
};
use super::super::scam::address::{host, Address};

pub const MAX_RULES: usize = 48;
pub const MAX_WORD_BYTES: usize = 128;
pub const MAX_MATCHES: usize = 256;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Effect {
    Deny,
    /// Explicit exception to one existing deny, not a global bypass.
    Except(u64),
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum WordMode {
    WholeWord,
    Literal,
    /// Unicode lowercasing is conservative review-only evidence.
    FoldedWord,
}

#[derive(Clone, Copy)]
pub enum Pattern<'a> {
    Host(&'a str),
    Domain(&'a str),
    Subdomains(&'a str),
    Url(&'a str),
    Word { text: &'a str, mode: WordMode },
}

#[derive(Clone, Copy)]
pub struct Rule<'a> {
    pub id: u64,
    pub pattern: Pattern<'a>,
    pub effect: Effect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigError {
    Access(AccessError),
    Scope,
    Capacity,
    InvalidRule,
    DuplicateId,
    Conflict,
}

#[derive(Eq, PartialEq)]
pub(super) enum Compiled {
    Host(String),
    Domain(String),
    Subdomains(String),
    Url(Address),
    Word { text: String, mode: WordMode },
}

fn child(host: &str, parent: &str) -> bool {
    host.strip_suffix(parent)
        .is_some_and(|prefix| prefix.ends_with('.'))
}

fn strict_host(value: &str) -> Option<String> {
    let name = host(value)?;
    // IDNA validity has not been verified by the shared restricted parser.
    (!name.split('.').any(|label| label.starts_with("xn--"))).then_some(name)
}

pub(super) fn supported(address: &Address) -> bool {
    strict_host(&address.host).is_some()
}

pub(super) fn word_boundary(c: char) -> bool {
    c.is_whitespace()
        || (c.is_ascii_punctuation() && c != '_')
        || matches!(
            c,
            '«' | '»' | '“' | '”' | '‘' | '’' | '—' | '–' | '。' | '，' | '！' | '？'
        )
}

pub(super) fn matches_at(text: &str, start: usize, pattern: &str, mode: WordMode) -> bool {
    let Some(tail) = text.get(start..) else {
        return false;
    };
    if !tail.starts_with(pattern) {
        return false;
    }
    if mode == WordMode::Literal {
        return true;
    }
    text.get(..start)
        .and_then(|prefix| prefix.chars().next_back())
        .is_none_or(word_boundary)
        && tail
            .get(pattern.len()..)
            .and_then(|suffix| suffix.chars().next())
            .is_none_or(word_boundary)
}

impl Compiled {
    fn new(pattern: Pattern<'_>) -> Option<Self> {
        match pattern {
            Pattern::Host(name) => Some(Self::Host(strict_host(name)?)),
            Pattern::Domain(name) => Some(Self::Domain(strict_host(name)?)),
            Pattern::Subdomains(name) => Some(Self::Subdomains(strict_host(name)?)),
            Pattern::Url(url) => {
                let address = Address::parse(url)?;
                supported(&address).then_some(Self::Url(address))
            }
            Pattern::Word { text, mode } => {
                if text.len() > MAX_WORD_BYTES
                    || text.trim() != text
                    || !text.chars().any(char::is_alphanumeric)
                    || text.chars().any(char::is_control)
                {
                    return None;
                }
                let text = if mode == WordMode::FoldedWord {
                    text.to_lowercase()
                } else {
                    text.to_owned()
                };
                if text.len() > MAX_WORD_BYTES {
                    return None;
                }
                Some(Self::Word { text, mode })
            }
        }
    }

    pub fn matches_link(&self, address: &Address) -> bool {
        match self {
            Self::Host(name) => address.host == *name,
            Self::Domain(name) => address.host == *name || child(&address.host, name),
            Self::Subdomains(name) => child(&address.host, name),
            Self::Url(url) => *url == *address,
            Self::Word { .. } => false,
        }
    }

    fn narrower_than(&self, deny: &Self) -> bool {
        if self == deny {
            return false;
        }
        match (self, deny) {
            (Self::Url(url), _) => deny.matches_link(url),
            (Self::Host(name), Self::Domain(parent)) => name == parent || child(name, parent),
            (Self::Host(name), Self::Subdomains(parent)) => child(name, parent),
            (Self::Domain(name), Self::Domain(parent) | Self::Subdomains(parent)) => {
                child(name, parent)
            }
            (Self::Subdomains(name), Self::Domain(parent)) => name == parent || child(name, parent),
            (Self::Subdomains(name), Self::Subdomains(parent)) => child(name, parent),
            (
                Self::Word { text, mode },
                Self::Word {
                    text: denied,
                    mode: denied_mode,
                },
            ) => {
                mode == denied_mode
                    && text.len() > denied.len()
                    && text
                        .char_indices()
                        .any(|(start, _)| matches_at(text, start, denied, *mode))
            }
            _ => false,
        }
    }
}

pub(super) struct CompiledRule {
    pub id: u64,
    pub pattern: Compiled,
    pub effect: Effect,
}

pub struct Rules {
    pub(super) community: Community,
    pub(super) revision: u64,
    pub(super) entries: Vec<CompiledRule>,
}

impl Rules {
    /// Trusted adapter only. A successful compile does not activate a revision.
    pub fn compile(
        community: Community,
        revision: u64,
        rules: &[Rule<'_>],
    ) -> Result<Self, ConfigError> {
        if !community.valid() || revision == 0 {
            return Err(ConfigError::Scope);
        }
        if rules.len() > MAX_RULES {
            return Err(ConfigError::Capacity);
        }
        let mut entries: Vec<CompiledRule> = Vec::with_capacity(rules.len());
        for rule in rules {
            if rule.id == 0 {
                return Err(ConfigError::InvalidRule);
            }
            if entries.iter().any(|r| r.id == rule.id) {
                return Err(ConfigError::DuplicateId);
            }
            let pattern = Compiled::new(rule.pattern).ok_or(ConfigError::InvalidRule)?;
            entries.push(CompiledRule {
                id: rule.id,
                effect: rule.effect,
                pattern,
            });
        }
        for rule in &entries {
            if let Effect::Except(id) = rule.effect {
                if !entries.iter().any(|r| {
                    r.id == id && r.effect == Effect::Deny && rule.pattern.narrower_than(&r.pattern)
                }) {
                    return Err(ConfigError::Conflict);
                }
            }
        }
        entries.sort_unstable_by_key(|r| r.id);
        Ok(Self {
            community,
            revision,
            entries,
        })
    }

    /// Preview a proposed revision with current configuration permission.
    /// The caller still needs a durable TOR compare-and-swap and audit.
    pub fn prepare_update(
        request: AccessRequest,
        grant: Grant<'_>,
        current: Current,
        next_revision: u64,
        rules: &[Rule<'_>],
    ) -> Result<Self, ConfigError> {
        if request.capability != Capability::Configure || next_revision <= current.policy_revision {
            return Err(ConfigError::Scope);
        }
        authorize(request, grant, current).map_err(ConfigError::Access)?;
        Self::compile(current.community, next_revision, rules)
    }
}
