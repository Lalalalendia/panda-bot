//! F25–F46: fixed numeric projections. No user text, logs, URLs or identifiers.
use super::Error;

macro_rules! reports {
    ($($kind:ident $code:literal { $($field:ident: $label:literal),+ }),+ $(,)?) => {
        pub enum Report {
            $($kind { $($field: Option<u64>),+ }),+
        }

        impl Report {
            pub const FEATURES: &'static [&'static str] = &[$($code),+];

            #[cfg(unix)]
            pub fn from_metrics(
                code: &str,
                mut fields: panda_core::tor_digest::Metrics,
            ) -> Result<Self, Error> {
                let report = match code {
                    $($code => Self::$kind {
                        $($field: fields.remove(stringify!($field)).ok_or(Error::Mismatch)?),+
                    }),+,
                    _ => return Err(Error::Mismatch),
                };
                if !fields.is_empty() {
                    return Err(Error::Mismatch);
                }
                report.validate()?;
                Ok(report)
            }

            pub fn feature(&self) -> &'static str {
                match self {
                    $(Self::$kind { .. } => $code),+
                }
            }

            pub(crate) fn label(&self, field: &str) -> Result<&'static str, Error> {
                match self {
                    $(Self::$kind { .. } => match field {
                        $(stringify!($field) => Ok($label),)+
                        _ => Err(Error::Mismatch),
                    }),+
                }
            }

            fn metrics(&self) -> Vec<(&'static str, Option<u64>)> {
                match self {
                    $(Self::$kind { $($field),+ } => vec![$(($label, *$field)),+]),+
                }
            }

            #[cfg(test)]
            pub(crate) fn samples() -> Vec<Self> {
                vec![$(Self::$kind { $($field: Some(5)),+ }),+]
            }
        }
    };
}

reports! {
    Moderation "F25" {
        new_books: "Новые заявки",
        waiting: "Ожидают проверки"
    },
    Reports "F26" {
        new_reports: "Новые жалобы",
        open: "Открытые жалобы"
    },
    Support "F27" {
        new_tickets: "Новые обращения",
        waiting: "Без ответа"
    },
    Turnover "F28" {
        turnover_pc: "Оборот, PC",
        fees_pc: "Комиссии, PC"
    },
    Payouts "F29" {
        new_requests: "Новые заявки",
        pending: "Ожидают выплаты"
    },
    Registrations "F30" {
        created: "Новые аккаунты",
        confirmed: "Подтвердили почту"
    },
    Activity "F31" {
        active: "Активные пользователи",
        readers: "Читатели"
    },
    Overdue "F32" {
        books: "Модерация",
        reports: "Жалобы",
        tickets: "Поддержка"
    },
    Anomalies "F33" {
        signups: "Подозрительные регистрации",
        activity: "Аномалии активности"
    },
    Security "F34" {
        automated: "Автоматические запросы",
        blocked: "Отклонено запросов"
    },
    Bans "F35" {
        active: "Активные баны",
        added: "Новые баны",
        repeat: "Повторные нарушения"
    },
    Vps "F36" {
        cpu: "CPU, %",
        ram: "RAM, %",
        swap: "Swap, %",
        disk: "Диск, %"
    },
    Github "F37" {
        opened: "Открыто PR",
        merged: "Слито PR",
        issues: "Новые задачи"
    },
    Ci "F38" {
        passed: "Успешные проверки",
        failed: "Ошибки",
        running: "Выполняются"
    },
    Deployments "F39" {
        released: "Успешные выкладки",
        failed: "Ошибки",
        rolled_back: "Откаты"
    },
    Backups "F40" {
        age_hours: "Часов с успешной копии",
        failed: "Ошибки",
        size_bytes: "Размер последней копии, байт",
        verified: "Проверено копий",
        invalid: "Ошибки проверки копий"
    },
    Errors "F41" {
        missing: "HTTP 404",
        internal: "HTTP 500",
        gateway: "HTTP 502"
    },
    Latency "F42" {
        p95_ms: "P95, мс",
        p99_ms: "P99, мс",
        slow: "Медленные запросы"
    },
    Seo "F43" {
        pages: "Новые страницы",
        indexed: "Проиндексировано страниц",
        submitted: "Передано IndexNow",
        errors: "Ошибки"
    },
    Queues "F44" {
        pending: "В очереди",
        oldest_minutes: "Ожидание старейшей задачи, мин.",
        stalled: "Зависшие задачи",
        running: "В работе",
        failed: "Ошибки"
    },
    Dependencies "F45" {
        audit_failures: "Ошибки cargo audit",
        deny_failures: "Ошибки cargo deny",
        vulnerable: "Уязвимые зависимости",
        critical: "Критические уязвимости"
    },
    Certificates "F46" {
        renewed: "Обновлены",
        expired: "Истекли",
        days_left: "Дней до ближайшего истечения"
    },
}

impl Report {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if matches!(self, Self::Vps { .. }) && self.metrics().iter().any(|(_, v)| *v > Some(100)) {
            return Err(Error::Mismatch);
        }
        if let Self::Latency {
            p95_ms: Some(low),
            p99_ms: Some(high),
            ..
        } = self
        {
            if low > high {
                return Err(Error::Mismatch);
            }
        }
        Ok(())
    }

    pub(crate) fn lines(&self) -> Result<String, Error> {
        self.validate()?;
        Ok(self
            .metrics()
            .into_iter()
            .map(|(label, number)| match number {
                Some(n) => format!("{label}: {n}"),
                None => format!("{label}: нет данных"),
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
