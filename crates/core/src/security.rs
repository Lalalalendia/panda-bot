//! PANDA-IDENTITY-01. The bot never creates a TOR account, session or action.
pub mod approval;

use crate::clock::timestamp;
use std::num::NonZeroU64;

/// F57: authoritative state of the already linked actor's external identity.
/// The OIDC client, provider validation and session issuance belong to TOR.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginStatus {
    Disabled,
    Enabled { identity_revision: NonZeroU64 },
    Unavailable,
}

impl LoginStatus {
    pub fn description(self) -> &'static str {
        match self {
            Self::Disabled => "Вход через Telegram не включён для вашей учётной записи.",
            Self::Enabled { .. } => {
                "Вход через Telegram включён. Для входа используйте страницу TOR."
            }
            Self::Unavailable => "Состояние входа через Telegram недоступно.",
        }
    }
}

#[derive(Clone, Copy)]
pub enum LoginMethod {
    Password,
    Telegram,
}

#[derive(Clone, Copy)]
pub enum Device {
    Desktop,
    Mobile,
    Unknown,
}

#[derive(Clone, Copy)]
pub enum Risk {
    RepeatedFailures,
    UnusualActivity,
}

/// F58: only TOR's committed login/security events or aggregated risk
/// evidence. No arbitrary reason, raw address, identity, or session data.
pub enum AlertKind {
    Login { method: LoginMethod, device: Device },
    Risk(Risk),
    PasswordChanged,
    LinkChanged,
    SessionsRevoked,
}

pub struct Alert {
    pub occurred_at: u64,
    pub kind: AlertKind,
}

impl Alert {
    pub fn text(&self, now: u64) -> Option<String> {
        if self.occurred_at == 0 || self.occurred_at > now {
            return None;
        }
        let date = timestamp(self.occurred_at, 0)?;
        let description = match self.kind {
            AlertKind::Login { method, device } => {
                let method = match method {
                    LoginMethod::Password => "Пароль",
                    LoginMethod::Telegram => "Telegram",
                };
                let device = match device {
                    Device::Desktop => "Компьютер",
                    Device::Mobile => "Мобильное устройство",
                    Device::Unknown => "Нет данных",
                };
                format!("Новый подтверждённый вход на TOR\nСпособ: {method}\nУстройство: {device}")
            }
            AlertKind::Risk(risk) => {
                let reason = match risk {
                    Risk::RepeatedFailures => "Повторяющиеся неудачные попытки входа",
                    Risk::UnusualActivity => "Необычная активность",
                };
                format!("Сигнал безопасности TOR\n{reason}\nЭто сигнал риска, а не подтверждение взлома.")
            }
            AlertKind::PasswordChanged => "Изменён пароль TOR".to_owned(),
            AlertKind::LinkChanged => "Изменена привязка Telegram".to_owned(),
            AlertKind::SessionsRevoked => "Отозваны сеансы TOR".to_owned(),
        };
        Some(format!(
            "{description}\nВремя (UTC): {date}\nПроверьте безопасность аккаунта на сайте TOR."
        ))
    }
}

#[cfg(test)]
mod tests;
