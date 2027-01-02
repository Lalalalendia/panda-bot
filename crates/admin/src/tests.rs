use super::*;
use panda_core::{Environment, Scope};
use std::cell::Cell;

fn endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Admin,
            environment: Environment::Test,
        },
        bot_id: NonZeroU64::MIN,
    }
}

fn update(text: &str) -> Update {
    let payload = r#"{"update_id":7,"message":{"date":100,"message_id":1,"chat":{"type":"private","id":9},"from":{"id":9,"is_bot":false},"text":"TEXT"}}"#;
    Update {
        id: 7,
        payload: payload.replace("TEXT", text).into_bytes(),
    }
}

struct Tor {
    context: Context,
    allowed: Vec<&'static str>,
    report: Option<Report>,
    wrong_snapshot: bool,
    revoked: bool,
    grants: usize,
    staged: Option<String>,
}

impl Tor {
    fn new(report: Report) -> Self {
        Self {
            context: Context {
                request: Request {
                    endpoint: endpoint(),
                    actor: 9,
                    update: 7,
                },
                binding_revision: NonZeroU64::MIN,
                policy_revision: NonZeroU64::MIN,
            },
            allowed: vec![report.feature()],
            report: Some(report),
            wrong_snapshot: false,
            revoked: false,
            grants: 0,
            staged: None,
        }
    }

    fn run(&mut self, text: &str) -> Result<(), Error> {
        handle(endpoint(), "TestAdminBot", &update(text), self, || 110)
    }
}

impl Authority for Tor {
    fn grant(&mut self, _: Request) -> Result<Grant, Error> {
        self.grants += 1;
        Ok(Grant {
            context: self.context,
            expires_at: 170,
            features: self.allowed.clone(),
        })
    }

    fn read(&mut self, mut context: Context, _: &str) -> Result<Snapshot, Error> {
        if self.wrong_snapshot {
            context.request.update += 1;
        }
        Ok(Snapshot {
            context,
            observed_at: 105,
            expires_at: 150,
            window_minutes: 1440,
            report: self.report.take().ok_or(Error::Unavailable)?,
        })
    }

    fn stage(
        &mut self,
        context: Context,
        features: &[&str],
        expires_at: u64,
        text: &str,
    ) -> Result<(), Error> {
        if self.revoked || self.context != context || features != self.allowed {
            return Err(Error::Denied);
        }
        assert_eq!(expires_at, if self.report.is_some() { 170 } else { 150 });
        self.staged = Some(text.to_owned());
        Ok(())
    }
}

#[test]
fn all_admin_reports_work_and_match_the_registry() -> Result<(), Error> {
    assert!(registry_valid());
    assert_eq!(Report::FEATURES.len(), 22);
    for report in Report::samples() {
        let command = COMMANDS
            .iter()
            .find(|c| c.feature == report.feature())
            .ok_or(Error::Mismatch)?;
        let mut tor = Tor::new(report);
        tor.run(&format!("/{}@testadminbot", command.name))?;
        let text = tor.staged.ok_or(Error::Unavailable)?;
        assert!(text.starts_with(command.title));
        assert!(text.contains("24 часа"));
        assert!(text.contains(": 5"));
        assert!(!text.contains("TestAdminBot"));
    }
    Ok(())
}

#[test]
fn help_and_direct_commands_follow_current_feature_permissions() -> Result<(), Error> {
    let mut tor = Tor::new(Report::Moderation {
        new_books: Some(0),
        waiting: None,
    });
    tor.run("/help")?;
    assert_eq!(tor.staged.as_deref(), Some("/moderation — Модерация"));
    tor.staged = None;
    for text in ["/turnover", "/moderation extra", "/moderation@OtherBot"] {
        assert_eq!(tor.run(text), Err(Error::Denied));
    }
    tor.allowed.clear();
    assert_eq!(tor.run("/moderation"), Err(Error::Denied));
    assert_eq!(tor.run("/help"), Err(Error::Denied));
    assert!(tor.staged.is_none());
    tor.allowed.push("F25");
    tor.run("/moderation")?;
    let text = tor.staged.ok_or(Error::Unavailable)?;
    assert!(text.contains("Новые заявки: 0"));
    assert!(text.contains("Ожидают проверки: нет данных"));
    Ok(())
}

fn errors() -> Tor {
    Tor::new(Report::Errors {
        missing: Some(3),
        internal: None,
        gateway: Some(0),
    })
}

#[test]
fn rejects_untrusted_context_before_access() {
    let mut tor = errors();
    for change in [
        ("private", "group"),
        ("false", "true"),
        ("\"id\":9", "\"id\":0"),
        ("\"date\":100", "\"forward_origin\":{},\"date\":100"),
        ("\"date\":100", "\"via_bot\":{},\"date\":100"),
        ("update_id\":7", "update_id\":8"),
        ("message_id", "not_message_id"),
        ("date\":100", "date\":111"),
    ] {
        let mut event = update("/errors");
        event.payload = String::from_utf8_lossy(&event.payload)
            .replace(change.0, change.1)
            .into_bytes();
        assert!(handle(endpoint(), "TestAdminBot", &event, &mut tor, || 110).is_err());
    }
    let mut other = endpoint();
    other.scope.profile = Profile::Tor;
    assert!(handle(other, "TestAdminBot", &update("/errors"), &mut tor, || 110).is_err());
    assert_eq!(tor.grants, 0);
}

#[test]
fn no_cross_scope_or_cross_report_staging() {
    let mut tor = errors();
    tor.context.request.endpoint.scope.environment = Environment::Production;
    assert_eq!(tor.run("/errors"), Err(Error::Mismatch));
    tor.context.request.endpoint = endpoint();
    tor.wrong_snapshot = true;
    assert_eq!(tor.run("/errors"), Err(Error::Mismatch));
    assert!(tor.staged.is_none());
    let mut tor = errors();
    tor.allowed = vec!["F28"];
    assert_eq!(tor.run("/turnover"), Err(Error::Mismatch));
    assert!(tor.staged.is_none());
}

#[test]
fn expiry_during_read_and_revocation_before_stage() {
    let mut tor = errors();
    let clock = Cell::new(100);
    let result = handle(
        endpoint(),
        "TestAdminBot",
        &update("/errors"),
        &mut tor,
        || clock.replace(clock.get() + 20),
    );
    assert_eq!(result, Err(Error::Stale));
    assert!(tor.staged.is_none());
    let mut tor = errors();
    tor.revoked = true;
    assert_eq!(tor.run("/errors"), Err(Error::Denied));
    assert!(tor.staged.is_none());
}

#[test]
fn impossible_metrics_do_not_reach_staging() {
    let mut tor = Tor::new(Report::Vps {
        cpu: Some(101),
        ram: None,
        swap: None,
        disk: None,
    });
    assert_eq!(tor.run("/vps"), Err(Error::Mismatch));
    let mut tor = Tor::new(Report::Latency {
        p95_ms: Some(300),
        p99_ms: Some(100),
        slow: None,
    });
    assert_eq!(tor.run("/latency"), Err(Error::Mismatch));
}
