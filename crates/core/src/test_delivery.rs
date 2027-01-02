//! CORE-004/006: a deliberately bounded, opt-in Admin test acceptance runner.
//! No daemon, production activation, direct Telegram access or local queue.
use crate::{
    delivery::{Endpoint, Failure, Receipt},
    inbox::{self, PollError, Poller},
    tor_delivery::TorDelivery,
    tor_http::TorHttp,
    tor_inbox::{ServiceCredential, TorInbox},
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
    connection: Connection,
    chat: NonZeroI64,
}

struct Connection {
    endpoint: Endpoint,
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
        let chat = NonZeroI64::new(lookup("PANDA_TEST_CHAT_ID")?.parse().ok()?)?;
        if chat.get() <= 0 || chat.get().unsigned_abs() > MAX_ID {
            return None;
        }
        Some(Self {
            connection: Connection::load(lookup, read)?,
            chat,
        })
    }

    fn execute(self) -> Result<Option<Receipt>, Failure> {
        let (http, gateway) = self
            .connection
            .connect()
            .map_err(|_| Failure::Unavailable)?;
        let mut authority =
            TorDelivery::new(self.connection.endpoint, self.connection.tor_key, http)?;
        checked_cycle(&gateway, &mut authority, self.chat)
    }
}

impl Connection {
    fn for_poll(
        lookup: impl Fn(&str) -> Option<String>,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Option<Self> {
        if lookup("PANDA_TEST_INBOX_ENABLED").as_deref() != Some("1") {
            return None;
        }
        Self::load(lookup, read)
    }

    fn load(
        lookup: impl Fn(&str) -> Option<String>,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Option<Self> {
        let bot_id = NonZeroU64::new(lookup("PANDA_TEST_BOT_ID")?.parse().ok()?)?;
        if bot_id.get() > MAX_ID {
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
            socket,
            origin,
            tor_key,
            worker_key,
        })
    }

    fn connect(&self) -> Result<(TorHttp, WorkerPoller), PollError> {
        if !fs::metadata(&self.socket)
            .map(|m| m.file_type().is_socket())
            .unwrap_or(false)
        {
            return Err(PollError::Unavailable);
        }
        let http = TorHttp::unix(&self.socket)?;
        let gateway = WorkerPoller::new(self.endpoint, &self.origin, &self.worker_key)?;
        Ok((http, gateway))
    }
}

/// CORE-008. Only TOR commits the cursor. No filtering, dispatch or sending.
pub(crate) fn poll_cycle(
    gateway: &mut WorkerPoller,
    endpoint: Endpoint,
    key: ServiceCredential,
    http: TorHttp,
) -> Result<usize, PollError> {
    if endpoint.scope.profile != Profile::Admin
        || endpoint.scope.environment != Environment::Test
        || gateway.endpoint() != endpoint
    {
        return Err(PollError::Conflict);
    }
    let mut inbox = TorInbox::new(endpoint, key, http)?;
    inbox::poll(&mut inbox, gateway)
}

fn poll_report(result: Result<usize, PollError>) -> (&'static str, u8) {
    match result {
        Ok(0) => ("test inbox empty", 2),
        Ok(_) => ("test inbox batch committed by TOR", 0),
        Err(PollError::WebhookActive) => ("test webhook active; polling refused", 1),
        Err(_) => ("test poll unconfirmed; inspect TOR cursor", 1),
    }
}

pub(crate) fn run_poll() -> ExitCode {
    let Some(config) = Connection::for_poll(|name| env::var(name).ok(), read_key) else {
        eprintln!("Admin test inbox disabled or invalid configuration");
        return ExitCode::FAILURE;
    };
    let result = config.connect().and_then(|(http, mut gateway)| {
        poll_cycle(&mut gateway, config.endpoint, config.tor_key, http)
    });
    let event = match result {
        Ok(0) => crate::audit::Event::InboxEmpty,
        Ok(_) => crate::audit::Event::InboxCommitted,
        Err(PollError::WebhookActive) => crate::audit::Event::WebhookActive,
        Err(_) => crate::audit::Event::InboxUnconfirmed,
    };
    let _ = crate::audit::emit_admin_test(event);
    let (message, code) = poll_report(result);
    println!("panda-admin: {message}");
    ExitCode::from(code)
}

/// Read only small private regular files from the explicitly provisioned
/// credential directory. A trailing LF or CRLF is permitted, not arbitrary
/// whitespace. Never accept credentials on argv or print their contents.
pub(crate) fn read_key(path: &Path) -> Option<String> {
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
    let result = config.execute();
    let event = match result {
        Ok(Some(Receipt::Sent(_))) => crate::audit::Event::DeliveryConfirmed,
        Ok(None) => crate::audit::Event::DeliveryEmpty,
        Ok(Some(Receipt::RateLimited(_))) => crate::audit::Event::DeliveryDeferred,
        Ok(Some(Receipt::Unknown)) => crate::audit::Event::DeliveryUnknown,
        Ok(Some(Receipt::Blocked | Receipt::Moved(_) | Receipt::Rejected)) => {
            crate::audit::Event::DeliveryRejected
        }
        Err(_) => crate::audit::Event::DeliveryUnconfirmed,
    };
    let _ = crate::audit::emit_admin_test(event);
    let (message, code) = report(result);
    println!("panda-admin: {message}");
    ExitCode::from(code)
}

#[cfg(test)]
mod tests;
