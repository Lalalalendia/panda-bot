//! CORE-009: one menu and command registry. Resolution is not a TOR grant.
//! The caller must consult current TOR permissions and feature availability.
use crate::Profile;

mod private;
pub use private::{private_document, private_message, PrivateDocument, PrivateMessage};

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

impl Command {
    /// Explicit registry mapping for one shared feature. This does not
    /// turn all Core capabilities into commands or broaden profile access.
    pub fn registered(&self) -> bool {
        self.profile.owns(self.feature)
            || (self.profile == Profile::Tor
                && self.name == "login"
                && self.feature == "F57"
                && self.access == Access::Bound
                && !self.group
                && !self.query
                && panda_contracts::shared_feature(self.feature))
    }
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

macro_rules! admin {
    ($name:literal, $feature:literal, $title:literal) => {
        command!(Admin, $name, $feature, $title, Administrator, false, false)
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
    command!(
        Tor,
        "login",
        "F57",
        "Вход через Telegram",
        Bound,
        false,
        false
    ),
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
    command!(Tor, "sales", "F13", "Продажи", Translator, false, false),
    command!(Tor, "income", "F14", "Доходы", Translator, false, false),
    command!(
        Tor,
        "audience",
        "F15",
        "Аудитория",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "issues",
        "F16",
        "Ошибки текста",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "moderation_status",
        "F17",
        "Решения модерации",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "releases",
        "F18",
        "Отложенный выпуск",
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
        "import",
        "F20",
        "Импорт глав",
        Translator,
        false,
        false
    ),
    command!(
        Tor,
        "book_stats",
        "F21",
        "Статистика книги",
        Translator,
        false,
        true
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
        Tor,
        "campaigns",
        "F24",
        "Кампании",
        Translator,
        false,
        false
    ),
    admin!("moderation", "F25", "Модерация"),
    admin!("reports", "F26", "Жалобы"),
    admin!("support", "F27", "Обращения"),
    admin!("turnover", "F28", "Оборот и комиссии"),
    admin!("payouts", "F29", "Заявки на выплаты"),
    admin!("registrations", "F30", "Регистрации"),
    admin!("activity", "F31", "Активность"),
    admin!("overdue", "F32", "Просроченные обращения"),
    admin!("anomalies", "F33", "Аномалии"),
    admin!("security", "F34", "Безопасность"),
    admin!("bans", "F35", "Fail2ban"),
    admin!("vps", "F36", "Состояние VPS"),
    admin!("github", "F37", "GitHub"),
    admin!("ci", "F38", "CI/CD"),
    admin!("deployments", "F39", "Развёртывания"),
    admin!("backups", "F40", "Резервные копии"),
    admin!("errors", "F41", "Ошибки сайта"),
    admin!("latency", "F42", "Время ответа"),
    admin!("seo", "F43", "SEO"),
    admin!("queues", "F44", "Фоновые задачи"),
    admin!("dependencies", "F45", "Зависимости и уязвимости"),
    admin!("certificates", "F46", "Сроки сертификатов"),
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
    command.registered() && command.profile == profile && (chat == Chat::Private || command.group)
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
