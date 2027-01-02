//! Local socket and real executable. No Worker or Telegram access.
#![cfg(unix)]
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::io::Result<T>;
const TARGET: &str =
    r#"{"bot_id":17,"kind":"statistics","profile":"admin","recipient":23,"stage":"test"}"#;
const METRICS: &str = r#"{"F31":{"active":17,"readers":null}}"#;

fn command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_panda-admin"));
    cmd.env_clear().arg("--digest-test-once");
    cmd
}

fn exchange(listener: &UnixListener, method: &str, response: &str) -> Result<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    };
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    assert!(line.starts_with(&format!("POST /internal/panda/v1/digest/{method} ")));
    let mut size = 0;
    let mut authorized = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        let header = line.to_ascii_lowercase();
        if let Some(value) = header.strip_prefix("content-length:") {
            size = value.trim().parse::<usize>().unwrap_or_default();
        }
        if header.trim() == format!("authorization: bearer {}", "a".repeat(43)) {
            authorized = true;
        }
    }
    assert!(authorized && (1..=65536).contains(&size));
    let mut body = vec![0; size];
    reader.read_exact(&mut body)?;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{response}",
        response.len()
    )?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn exercise(metrics: &str, target: &str, ack: Option<&str>, expected: i32) -> Result<()> {
    static RUN: AtomicU64 = AtomicU64::new(0);
    let seq = RUN.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("panda-digest-{}-{seq}", std::process::id()));
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let key = dir.join("panda-tor-key");
    fs::write(&key, "a".repeat(43))?;
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
    let socket = dir.join("tor.sock");
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let slot = format!(
        r#"{{"schedule":5,"binding":6,"policy":7,"revision":8,"cadence":"daily","start":{},"end":{},"due":{},"expires":{},"observed":{},"offset":0,"quiet":null}}"#,
        now - 86460,
        now - 60,
        now - 30,
        now + 60,
        now - 1
    );
    let reply = if metrics.is_empty() {
        format!(r#"{{"target":{target},"slot":null}}"#)
    } else {
        format!(r#"{{"target":{target},"slot":{slot},"sections":{metrics}}}"#)
    };
    let child = command()
        .env("PANDA_TEST_DIGEST_ENABLED", "1")
        .env("PANDA_TEST_BOT_ID", "17")
        .env("PANDA_TEST_CHAT_ID", "23")
        .env("PANDA_TEST_TOR_SOCKET", socket)
        .env("CREDENTIALS_DIRECTORY", &dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let fetch = exchange(&listener, "next", &reply)?;
    assert!(fetch.contains(r#""recipient":23"#));
    if let Some(status) = ack {
        let reply = format!(r#"{{"target":{target},"slot":{slot},"count":1,"status":"{status}"}}"#);
        let body = exchange(&listener, "stage", &reply)?;
        assert!(body.contains("Активные пользователи: 17"));
        assert!(body.contains("Читатели: нет данных"));
        assert!(!body.contains(&"a".repeat(43)));
    }
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(expected));
    assert!(listener.accept().is_err());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("Активные") && !stdout.contains(&"a".repeat(43)));
    fs::remove_dir_all(dir)
}

#[test]
fn explicit_opt_in_only() -> Result<()> {
    assert_eq!(command().output()?.status.code(), Some(1));
    assert_eq!(command().arg("extra").output()?.status.code(), Some(1));
    Ok(())
}

#[test]
fn staged_and_duplicate_acknowledgements() -> Result<()> {
    exercise(METRICS, TARGET, Some("staged"), 0)?;
    exercise(METRICS, TARGET, Some("already_staged"), 0)
}

#[test]
fn empty_scope_and_schema_errors_do_not_stage() -> Result<()> {
    exercise("", TARGET, None, 2)?;
    exercise(METRICS, &TARGET.replace("23", "24"), None, 1)?;
    exercise(r#"{"F31":{"active":17}}"#, TARGET, None, 1)?;
    exercise(
        r#"{"F31":{"active":1,"readers":0,"extra":3}}"#,
        TARGET,
        None,
        1,
    )
}

#[test]
fn unknown_ack_is_not_replayed() -> Result<()> {
    exercise(METRICS, TARGET, Some("uncertain"), 1)
}
