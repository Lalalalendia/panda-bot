//! CORE-007. Minimal operational logs; canonical audit remains in TOR.
pub mod retention;

#[cfg(unix)]
use crate::Profile;
use crate::{Environment, Scope};
use std::io::{self, Write};
#[cfg(unix)]
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub enum Event {
    InboxCommitted,
    InboxEmpty,
    InboxUnconfirmed,
    WebhookActive,
    DeliveryConfirmed,
    DeliveryEmpty,
    DeliveryDeferred,
    DeliveryRejected,
    DeliveryUnknown,
    DeliveryUnconfirmed,
}

impl Event {
    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::InboxCommitted => ("inbox_committed", "technical"),
            Self::InboxEmpty => ("inbox_empty", "technical"),
            Self::InboxUnconfirmed => ("inbox_unconfirmed", "error"),
            Self::WebhookActive => ("webhook_active", "error"),
            Self::DeliveryConfirmed => ("delivery_confirmed", "success"),
            Self::DeliveryEmpty => ("delivery_empty", "technical"),
            Self::DeliveryDeferred => ("delivery_deferred", "error"),
            Self::DeliveryRejected => ("delivery_rejected", "error"),
            Self::DeliveryUnknown => ("delivery_unknown", "error"),
            Self::DeliveryUnconfirmed => ("delivery_unconfirmed", "error"),
        }
    }
}

/// No arbitrary fields: never accepts text, IDs, destination, credentials,
/// request data, error strings or paths. The caller cannot inject log lines.
/// This operational record is not a business audit or delivery receipt.
pub fn write_local(writer: &mut impl Write, scope: Scope, at: u64, event: Event) -> io::Result<()> {
    if at == 0 || at > 253_402_300_799 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let stage = match scope.environment {
        Environment::Test => "test",
        Environment::Production => "production",
    };
    let (name, class) = event.fields();
    let line = format!(
        "{{\"v\":1,\"at\":{at},\"profile\":\"{}\",\"stage\":\"{stage}\",\"event\":\"{name}\",\"retention\":\"{class}\"}}\n",
        scope.profile.name()
    );
    writer.write_all(line.as_bytes())
}

/// Emit to the isolated service's stderr; an uncertain log write must never
/// cause the caller to repeat a Telegram handoff or change its exit status.
#[cfg(unix)]
pub(crate) fn emit_admin_test(event: Event) -> io::Result<()> {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?
        .as_secs();
    write_local(
        &mut io::stderr().lock(),
        Scope {
            profile: Profile::Admin,
            environment: Environment::Test,
        },
        at,
        event,
    )
}

#[cfg(test)]
mod tests;
