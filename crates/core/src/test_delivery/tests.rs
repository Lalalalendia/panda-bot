use super::*;

fn settings(name: &str) -> Option<String> {
    Some(
        match name {
            "PANDA_TEST_DELIVERY_ENABLED" => "1",
            "PANDA_TEST_BOT_ID" => "123",
            "PANDA_TEST_CHAT_ID" => "456",
            "PANDA_TEST_TOR_SOCKET" => "/run/tor-test/panda.sock",
            "PANDA_TEST_WORKER_ORIGIN" => "https://worker.example.invalid",
            "CREDENTIALS_DIRECTORY" => "/run/credentials/test",
            _ => return None,
        }
        .to_owned(),
    )
}

fn fixture_key(path: &Path) -> Option<String> {
    match path.file_name()?.to_str()? {
        "panda-tor-key" => Some("a".repeat(43)),
        "panda-worker-key" => Some("b".repeat(43)),
        _ => None,
    }
}

#[test]
fn explicit_test_opt_in_and_fixed_scope() {
    let config = Config::load(settings, fixture_key);
    assert!(config.is_some_and(|config| {
        config.connection.endpoint.scope.profile == Profile::Admin
            && config.connection.endpoint.scope.environment == Environment::Test
            && config.connection.endpoint.bot_id.get() == 123
            && config.chat.get() == 456
    }));
    let reads = std::cell::Cell::new(0);
    let denied = Config::load(
        |name| {
            if name == "PANDA_TEST_DELIVERY_ENABLED" {
                None
            } else {
                settings(name)
            }
        },
        |_| {
            reads.set(reads.get() + 1);
            None
        },
    );
    assert!(denied.is_none());
    assert_eq!(reads.get(), 0);
}

#[test]
fn unsafe_configuration_fails_before_network() {
    for (field, invalid) in [
        ("PANDA_TEST_DELIVERY_ENABLED", "true"),
        ("PANDA_TEST_BOT_ID", "0"),
        ("PANDA_TEST_BOT_ID", "9007199254740992"),
        ("PANDA_TEST_CHAT_ID", "-1"),
        ("PANDA_TEST_CHAT_ID", "0"),
        ("PANDA_TEST_CHAT_ID", "9007199254740992"),
        ("PANDA_TEST_TOR_SOCKET", "relative.sock"),
        ("CREDENTIALS_DIRECTORY", "relative"),
        ("PANDA_TEST_WORKER_ORIGIN", ""),
    ] {
        let config = Config::load(
            |name| {
                if name == field {
                    Some(invalid.to_owned())
                } else {
                    settings(name)
                }
            },
            fixture_key,
        );
        assert!(config.is_none());
    }
    assert!(Config::load(settings, |_| Some("a".repeat(43))).is_none());
    assert!(Config::load(settings, |_| None).is_none());
    assert!(Config::load(settings, |path| {
        if path.ends_with("panda-worker-key") {
            Some("!".repeat(43))
        } else {
            fixture_key(path)
        }
    })
    .is_none());
}

#[test]
fn only_durable_sent_receipt_is_acceptance_success() {
    assert_eq!(report(Ok(Some(Receipt::Sent(NonZeroU64::MIN)))).1, 0);
    assert_eq!(report(Ok(None)).1, 2);
    for receipt in [
        Receipt::Unknown,
        Receipt::Blocked,
        Receipt::Rejected,
        Receipt::RateLimited(NonZeroU64::MIN),
        Receipt::Moved(NonZeroI64::MIN),
    ] {
        assert_eq!(report(Ok(Some(receipt))).1, 3);
    }
    for failure in [
        Failure::Unavailable,
        Failure::WrongEndpoint,
        Failure::NotAuthorized,
        Failure::InvalidPayload,
        Failure::Stale,
    ] {
        assert_eq!(report(Err(failure)).1, 1);
    }
}

#[test]
fn reads_only_bounded_private_regular_credentials() -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{symlink, OpenOptionsExt};

    let dir = env::temp_dir().join(format!("panda-test-credentials-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("key");
    let link = dir.join("alias");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    let key = "a".repeat(43);
    writeln!(file, "{key}")?;
    assert_eq!(read_key(&path), Some(key));
    symlink(&path, &link)?;
    assert!(read_key(&link).is_none());
    assert!(read_key(&dir).is_none());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    assert!(read_key(&path).is_none());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    file.write_all(&[b'a'; 259])?;
    assert!(read_key(&path).is_none());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn polling_and_delivery_require_independent_switches() {
    let reads = std::cell::Cell::new(0);
    let disabled = Connection::for_poll(settings, |_| {
        reads.set(reads.get() + 1);
        None
    });
    assert!(disabled.is_none());
    assert_eq!(reads.get(), 0);
    let intake = |name: &str| match name {
        "PANDA_TEST_INBOX_ENABLED" => Some("1".to_owned()),
        "PANDA_TEST_DELIVERY_ENABLED" | "PANDA_TEST_CHAT_ID" => None,
        _ => settings(name),
    };
    assert!(Config::load(intake, fixture_key).is_none());
    assert!(Connection::for_poll(intake, fixture_key).is_some_and(|c| {
        c.endpoint.scope.profile == Profile::Admin
            && c.endpoint.scope.environment == Environment::Test
    }));
}

#[test]
fn poll_success_requires_nonempty_commit() {
    assert_eq!(poll_report(Ok(1)).1, 0);
    assert_eq!(poll_report(Ok(0)).1, 2);
    assert_eq!(poll_report(Err(PollError::Protocol)).1, 1);
    assert_eq!(poll_report(Err(PollError::WebhookActive)).1, 1);
}
