use super::*;
use panda_core::security::{Alert, AlertKind, Device, LoginMethod, Risk};

#[test]
fn security_alert_uses_the_existing_intent_and_consent_fence() -> Result<(), Error> {
    let mut tor = Tor::new(Notice::Security(Alert {
        occurred_at: 100,
        kind: AlertKind::Login {
            method: LoginMethod::Telegram,
            device: Device::Unknown,
        },
    }));
    tor.run()?;
    let (text, feature) = tor.staged.ok_or(Error::Unavailable)?;
    assert_eq!(feature, "F58");
    assert!(text.contains("Новый подтверждённый вход"));
    assert!(text.ends_with("https://tor.example/me/security/sessions"));
    let mut tor = Tor::new(Notice::Security(Alert {
        occurred_at: 100,
        kind: AlertKind::Risk(Risk::UnusualActivity),
    }));
    tor.grant.as_mut().ok_or(Error::Unavailable)?.immediate = false;
    assert_eq!(tor.run(), Err(Error::Denied));
    assert!(tor.staged.is_none());
    let mut tor = Tor::new(Notice::Security(Alert {
        occurred_at: 111,
        kind: AlertKind::SessionsRevoked,
    }));
    assert_eq!(tor.run(), Err(Error::Stale));
    assert!(tor.staged.is_none());
    Ok(())
}
