//! CORE-009: one menu and command registry. Resolution is not a TOR grant.
//! The caller must consult current TOR permissions and feature availability.
use crate::Profile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Chat {
    Private,
    Group,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    Public,
    Bound,
    Translator,
    Administrator,
    CommunityManager,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Command {
    pub profile: Profile,
    pub name: &'static str,
    pub feature: &'static str,
    pub title: &'static str,
    pub access: Access,
    pub group: bool,
    pub query: bool,
}

macro_rules! command {
    ($profile:ident, $name:literal, $feature:literal, $title:literal, $access:ident, $group:literal, $query:literal) => {
        Command {
            profile: Profile::$profile,
            name: $name,
            feature: $feature,
            title: $title,
            access: Access::$access,
            group: $group,
            query: $query,
        }
    };
}

pub const COMMANDS: &[Command] = &[
    command!(Tor, "search", "F09", "Поиск книг", Public, true, true),
    command!(Tor, "new", "TOR-GUEST-001", "Новинки", Public, true, false),
    command!(
        Tor,
        "popular",
        "TOR-GUEST-001",
        "Популярное",
        Public,
        true,
        false
    ),
    command!(
        Tor,
        "collections",
        "TOR-GUEST-001",
        "Подборки",
        Public,
        true,
        false
    ),
    command!(Tor, "support", "F12", "Поддержка", Public, false, false),
    command!(Tor, "library", "F04", "Библиотека", Bound, false, false),
    command!(
        Tor,
        "continue",
        "F10",
        "Продолжить чтение",
        Bound,
        false,
        false
    ),
    command!(
        Tor,
        "recommendations",
        "F05",
        "Рекомендации",
        Bound,
        false,
        false
    ),
    command!(Tor, "digest", "F11", "Дайджест", Bound, false, false),
    command!(Tor, "income", "F14", "Доходы", Translator, false, false),
    command!(
        Tor,
        "book_stats",
        "F21",
        "Статистика книги",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "queue",
        "F19",
        "Очередь глав",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "payouts",
        "F22",
        "Статусы выплат",
        Translator,
        false,
        false
    ),
    command!(Tor, "teams", "F23", "Команды", Translator, false, false),
    command!(
        Admin,
        "moderation",
        "F25",
        "Модерация",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "reports",
        "F26",
        "Жалобы",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "support",
        "F27",
        "Обращения",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "activity",
        "F31",
        "Активность",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "security",
        "F34",
        "Безопасность",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "bans",
        "F35",
        "Fail2ban",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "vps",
        "F36",
        "Состояние VPS",
        Administrator,
        false,
        false
    ),
    command!(
        Admin,
        "github",
        "F37",
        "GitHub",
        Administrator,
        false,
        false
    ),
    command!(Admin, "ci", "F38", "CI/CD", Administrator, false, false),
    command!(
        Admin,
        "deployments",
        "F39",
        "Развёртывания",
        Administrator,
        false,
        false
    ),
    command!(Admin, "seo", "F43", "SEO", Administrator, false, false),
    command!(
        Admin,
        "queues",
        "F44",
        "Фоновые задачи",
        Administrator,
        false,
        false
    ),
    command!(
        Promo,
        "channels",
        "PROMO-CHANNEL-001",
        "Сообщества",
        CommunityManager,
        false,
        false
    ),
    command!(
        Promo,
        "guard",
        "PROMO-GUARD-016",
        "Модерация сообщества",
        CommunityManager,
        false,
        false
    ),
    command!(
        Promo,
        "audience",
        "PROMO-AUD-001",
        "Аудитория",
        CommunityManager,
        false,
        false
    ),
    command!(
        Promo,
        "directory",
        "PROMO-DIR-001",
        "Каталог сообществ",
        Public,
        false,
        false
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandError {
    Invalid,
    ForeignBot,
    Unknown,
    Denied,
}

pub enum Invocation<'a> {
    Menu,
    Feature {
        command: &'static Command,
        argument: &'a str,
    },
}

fn visible(command: &Command, profile: Profile, chat: Chat) -> bool {
    command.profile == profile && (chat == Chat::Private || command.group)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn valid_bot_name(name: &str) -> bool {
    (5..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Strict parsing. Never dispatch commands addressed to another bot.
/// `allowed` must check current TOR feature state and actor/object permissions;
/// it is called afresh for direct invocation even when the menu was displayed.
pub fn resolve<'a>(
    profile: Profile,
    chat: Chat,
    bot_name: &str,
    text: &'a str,
    mut allowed: impl FnMut(&Command) -> bool,
) -> Result<Invocation<'a>, CommandError> {
    if !valid_bot_name(bot_name)
        || text.len() > 16384
        || text.encode_utf16().count() > 4096
        || text.chars().any(char::is_control)
    {
        return Err(CommandError::Invalid);
    }
    let raw = text.strip_prefix('/').ok_or(CommandError::Invalid)?;
    let (token, argument) = raw
        .split_once(char::is_whitespace)
        .map_or((raw, ""), |(token, rest)| (token, rest.trim()));
    let name = if let Some((name, target)) = token.split_once('@') {
        if !valid_bot_name(target) || !target.eq_ignore_ascii_case(bot_name) {
            return Err(CommandError::ForeignBot);
        }
        name
    } else {
        token
    };
    if !valid_name(name) {
        return Err(CommandError::Invalid);
    }
    // No implicit deep-link binding. That is a separate F56 flow.
    if matches!(name, "start" | "help") {
        if argument.is_empty() && (chat == Chat::Private || profile == Profile::Tor) {
            return Ok(Invocation::Menu);
        }
        return Err(CommandError::Denied);
    }
    let command = COMMANDS
        .iter()
        .find(|c| c.profile == profile && c.name == name)
        .ok_or(CommandError::Unknown)?;
    if !visible(command, profile, chat) || !allowed(command) {
        return Err(CommandError::Denied);
    }
    if (!command.query && !argument.is_empty()) || argument.encode_utf16().count() > 256 {
        return Err(CommandError::Invalid);
    }
    Ok(Invocation::Feature { command, argument })
}

/// Menu is only a projection of currently authorized features, not a grant.
/// Render as plain text with no Telegram parse_mode.
pub fn menu(profile: Profile, chat: Chat, mut allowed: impl FnMut(&Command) -> bool) -> String {
    COMMANDS
        .iter()
        .filter(|command| visible(command, profile, chat) && allowed(command))
        .map(|command| format!("/{} — {}", command.name, command.title))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Enforce the transport's text bounds; never silently truncate business data.
pub fn validate_text(text: &str) -> Result<&str, CommandError> {
    if text.trim().is_empty()
        || text.len() > 16384
        || text.encode_utf16().count() > 4096
        || text.chars().any(|c| c.is_control() && c != '\n')
    {
        Err(CommandError::Invalid)
    } else {
        Ok(text)
    }
}

#[cfg(test)]
mod tests;
