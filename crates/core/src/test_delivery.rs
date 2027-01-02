//! CORE-004/006: a deliberately bounded, opt-in Admin test acceptance runner.
//! No daemon, production activation, direct Telegram access or local queue.
use crate::{
    delivery::{Endpoint, Failure, Receipt},
    tor_delivery::TorDelivery,
    tor_http::TorHttp,
    tor_inbox::ServiceCredential,
    worker_gateway::WorkerPoller,
    Environment, Profile, Scope,
};
use std::{
    env, fs,
    io::Read,
    num::{NonZeroI64, NonZeroU64},
    os::unix::fs::{FileTypeExt, PermissionsExt},
    path::{Path, PathBuf},
    process::ExitCode,
};

const MAX_ID: u64 = 9_007_199_254_740_991;

struct Config {
    endpoint: Endpoint,
    chat: NonZeroI64,
    socket: PathBuf,
    origin: String,
    tor_key: ServiceCredential,
    worker_key: String,
}

impl Config {
    fn load(
        lookup: impl Fn(&str) -> Option<String>,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Option<Self> {
        if lookup("PANDA_TEST_DELIVERY_ENABLED").as_deref() != Some("1") {
            return None;
        }
        let bot_id = NonZeroU64::new(lookup("PANDA_TEST_BOT_ID")?.parse().ok()?)?;
        let chat = NonZeroI64::new(lookup("PANDA_TEST_CHAT_ID")?.parse().ok()?)?;
        if bot_id.get() > MAX_ID || chat.get() <= 0 || chat.get().unsigned_abs() > MAX_ID {
            return None;
        }
        let socket = PathBuf::from(lookup("PANDA_TEST_TOR_SOCKET")?);
        let credentials = PathBuf::from(lookup("CREDENTIALS_DIRECTORY")?);
        let origin = lookup("PANDA_TEST_WORKER_ORIGIN")?;
        if !socket.is_absolute() || !credentials.is_absolute() || origin.is_empty() {
            return None;
        }
        let tor_key = read(&credentials.join("panda-tor-key"))?;
        let worker_key = read(&credentials.join("panda-worker-key"))?;
        if tor_key == worker_key || !(32..=128).contains(&worker_key.len()) {
            return None;
        }
        let tor_key = ServiceCredential::new(tor_key).ok()?;
        if !worker_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        Some(Self {
            endpoint: Endpoint {
                bot_id,
                scope: Scope {
                    profile: Profile::Admin,
                    environment: Environment::Test,
                },
            },
            chat,
            socket,
            origin,
            tor_key,
            worker_key,
        })
    }

    fn execute(self) -> Result<Option<Receipt>, Failure> {
        if !fs::metadata(&self.socket)
            .map(|m| m.file_type().is_socket())
            .unwrap_or(false)
        {
            return Err(Failure::Unavailable);
        }
        let http = TorHttp::unix(&self.socket).map_err(|_| Failure::Unavailable)?;
        let mut authority = TorDelivery::new(self.endpoint, self.tor_key, http)?;
        let gateway = WorkerPoller::new(self.endpoint, &self.origin, &self.worker_key)
            .map_err(|_| Failure::InvalidPayload)?;
        checked_cycle(&gateway, &mut authority, self.chat)
    }
}

/// Read only small private regular files from the explicitly provisioned
/// credential directory. A trailing LF or CRLF is permitted, not arbitrary
/// whitespace. Never accept credentials on argv or print their contents.
fn read_key(path: &Path) -> Option<String> {
    let before = fs::symlink_metadata(path).ok()?;
    if !before.is_file() || before.permissions().mode() & 0o077 != 0 {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file()
        || metadata.permissions().mode() & 0o077 != 0
        || !(32..=258).contains(&metadata.len())
    {
        return None;
    }
    let mut bytes = vec![0; usize::try_from(metadata.len()).ok()?];
    file.read_exact(&mut bytes).ok()?;
    let mut extra = [0];
    if file.read(&mut extra).ok()? != 0 {
        return None;
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    String::from_utf8(bytes).ok()
}

/// Verify bot identity before reserving any TOR work. The existing sender
/// then checks the exact lease and test recipient before a single send.
pub(crate) fn checked_cycle(
    gateway: &WorkerPoller,
    authority: &mut TorDelivery,
    chat: NonZeroI64,
) -> Result<Option<Receipt>, Failure> {
    gateway.check_admin_test_identity(authority.endpoint(), chat)?;
    gateway.deliver_one(authority, Some(chat))
}

fn report(result: Result<Option<Receipt>, Failure>) -> (&'static str, u8) {
    match result {
        Ok(Some(Receipt::Sent(_))) => ("test delivery confirmed by TOR", 0),
        Ok(None) => ("test queue empty", 2),
        Ok(Some(Receipt::Unknown)) => ("test delivery uncertain; no automatic retry", 3),
        Ok(Some(Receipt::RateLimited(_))) => ("test delivery deferred by Telegram", 3),
        Ok(Some(Receipt::Blocked | Receipt::Moved(_) | Receipt::Rejected)) => {
            ("test delivery not sent", 3)
        }
        Err(_) => ("test cycle not confirmed; inspect TOR ledger", 1),
    }
}

pub(crate) fn run() -> ExitCode {
    let Some(config) = Config::load(|name| env::var(name).ok(), read_key) else {
        eprintln!("Admin test delivery disabled or invalid configuration");
        return ExitCode::FAILURE;
    };
    let (message, code) = report(config.execute());
    println!("panda-admin: {message}");
    ExitCode::from(code)
}

#[cfg(test)]
mod tests;
