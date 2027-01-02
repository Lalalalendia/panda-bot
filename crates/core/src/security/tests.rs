use super::*;

#[test]
fn minimal_security_alerts_do_not_claim_a_breach() {
    let login = Alert {
        occurred_at: 951_782_400,
        kind: AlertKind::Login {
            method: LoginMethod::Telegram,
            device: Device::Unknown,
        },
    };
    let output = login.text(951_782_401);
    assert!(output.as_deref().is_some_and(
        |text| text.contains("2000-02-29 00:00:00") && text.contains("Способ: Telegram")
    ));
    let risk = Alert {
        occurred_at: 10,
        kind: AlertKind::Risk(Risk::RepeatedFailures),
    };
    assert!(risk
        .text(20)
        .as_deref()
        .is_some_and(|text| text.contains("не подтверждение взлома")));
    assert!(risk.text(9).is_none());
    let absent = Alert {
        occurred_at: 0,
        kind: AlertKind::PasswordChanged,
    };
    assert!(absent.text(20).is_none());
}
