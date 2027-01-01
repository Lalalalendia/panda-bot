use super::address::{host, Address};
use crate::guard::policy::{Community, Subject};

pub const MAX_RULES: usize = 64;
pub const MAX_OFFICIAL_ACCOUNTS: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Effect {
    Allow,
    Deny,
    Official,
}

#[derive(Clone, Copy)]
pub enum Match<'a> {
    Host(&'a str),
    Url(&'a str),
}

#[derive(Clone, Copy)]
pub struct Rule<'a> {
    pub id: u64,
    pub pattern: Match<'a>,
    pub effect: Effect,
}

#[derive(Clone, Copy)]
pub struct OfficialAccount<'a> {
    pub id: u64,
    pub handle: &'a str,
    pub subject: Subject,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigError {
    Scope,
    Capacity,
    InvalidRule,
    DuplicateId,
}

pub(super) enum Pattern {
    Host(String),
    Url(Address),
}

pub(super) struct CompiledRule {
    pub id: u64,
    pub pattern: Pattern,
    pub effect: Effect,
}

impl CompiledRule {
    pub fn matches(&self, address: &Address) -> bool {
        match &self.pattern {
            Pattern::Host(name) => *name == address.host,
            Pattern::Url(url) => *url == *address,
        }
    }
}

pub(super) struct Account {
    pub id: u64,
    pub handle: String,
    pub subject: Subject,
}

pub struct Rules {
    pub(super) community: Community,
    pub(super) revision: u64,
    pub(super) links: Vec<CompiledRule>,
    pub(super) accounts: Vec<Account>,
}

/// Adapted account-key validation from telegram-antispam-shield, MIT,
/// src/links.rs at 659b2fbd. Copyright (c) 2026 contributors.
/// Full license: docs/licenses/telegram-antispam-shield-MIT.txt.
/// No built-in account exemptions; accept at most one leading @.
pub(super) fn account_key(name: &str) -> Option<String> {
    let name = name.strip_prefix('@').unwrap_or(name).to_ascii_lowercase();
    let valid = (4..=32).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some(name)
}

impl Rules {
    pub fn compile(
        community: Community,
        revision: u64,
        links: &[Rule<'_>],
        accounts: &[OfficialAccount<'_>],
    ) -> Result<Self, ConfigError> {
        if !community.valid() || revision == 0 {
            return Err(ConfigError::Scope);
        }
        if links.len() > MAX_RULES || accounts.len() > MAX_OFFICIAL_ACCOUNTS {
            return Err(ConfigError::Capacity);
        }
        let mut compiled: Vec<CompiledRule> = Vec::with_capacity(links.len());
        let mut identities: Vec<Account> = Vec::with_capacity(accounts.len());
        for rule in links {
            if rule.id == 0 {
                return Err(ConfigError::InvalidRule);
            }
            if compiled.iter().any(|other| other.id == rule.id) {
                return Err(ConfigError::DuplicateId);
            }
            let pattern = match rule.pattern {
                Match::Host(name) => Pattern::Host(host(name).ok_or(ConfigError::InvalidRule)?),
                Match::Url(url) if rule.effect != Effect::Official => {
                    Pattern::Url(Address::parse(url).ok_or(ConfigError::InvalidRule)?)
                }
                Match::Url(_) => return Err(ConfigError::InvalidRule),
            };
            compiled.push(CompiledRule {
                id: rule.id,
                pattern,
                effect: rule.effect,
            });
        }
        for account in accounts {
            if account.id == 0 || !account.subject.valid() {
                return Err(ConfigError::InvalidRule);
            }
            let handle = account_key(account.handle).ok_or(ConfigError::InvalidRule)?;
            if compiled.iter().any(|r| r.id == account.id)
                || identities
                    .iter()
                    .any(|r| r.id == account.id || r.handle == handle)
            {
                return Err(ConfigError::DuplicateId);
            }
            identities.push(Account {
                id: account.id,
                handle,
                subject: account.subject,
            });
        }
        Ok(Self {
            community,
            revision,
            links: compiled,
            accounts: identities,
        })
    }
}
