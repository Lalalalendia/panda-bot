//! F60: isolated Admin/test statistics. No Telegram client or target override.
use crate::{
    delivery::Endpoint, inbox::PollError, test_delivery::read_key, tor_http::TorHttp,
    tor_inbox::ServiceCredential, Environment, Profile, Scope,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::num::NonZeroU64;
use std::os::unix::fs::FileTypeExt;
use std::path::PathBuf;

const NEXT: &str = "/internal/panda/v1/digest/next";
const STAGE: &str = "/internal/panda/v1/digest/stage";
const BAD: PollError = PollError::Protocol;

pub type Metrics = BTreeMap<String, Option<u64>>;

pub struct Slot {
    pub endpoint: Endpoint,
    pub recipient: NonZeroU64,
    pub schedule: NonZeroU64,
    pub binding: NonZeroU64,
    pub policy: NonZeroU64,
    pub revision: NonZeroU64,
    pub cadence: String,
    pub start: u64,
    pub end: u64,
    pub due: u64,
    pub expires: u64,
    pub observed: u64,
    pub offset: i16,
    pub quiet: Option<(u16, u16)>,
    pub sections: BTreeMap<String, Metrics>,
}

pub struct Client {
    http: TorHttp,
    credential: ServiceCredential,
    endpoint: Endpoint,
    recipient: NonZeroU64,
    target: Value,
    slot: Option<Value>,
}

fn number(value: &Value) -> Result<u64, PollError> {
    value.as_u64().ok_or(BAD)
}

fn id(value: &Value) -> Result<NonZeroU64, PollError> {
    NonZeroU64::new(number(value)?)
        .filter(|n| n.get() <= i64::MAX as u64)
        .ok_or(BAD)
}

fn configured_id(name: &str) -> Result<NonZeroU64, PollError> {
    env::var(name)
        .ok()
        .and_then(|s| s.parse::<NonZeroU64>().ok())
        .filter(|n| n.get() <= 9_007_199_254_740_991)
        .ok_or(BAD)
}

fn quiet(value: &Value) -> Result<Option<(u16, u16)>, PollError> {
    if value.is_null() {
        return Ok(None);
    }
    let [start, end] = value.as_array().ok_or(BAD)?.as_slice() else {
        return Err(BAD);
    };
    let start = u16::try_from(number(start)?).map_err(|_| BAD)?;
    let end = u16::try_from(number(end)?).map_err(|_| BAD)?;
    if start >= 1440 || end >= 1440 || start == end {
        return Err(BAD);
    }
    Ok(Some((start, end)))
}

impl Client {
    pub fn from_env() -> Result<Self, PollError> {
        if env::var("PANDA_TEST_DIGEST_ENABLED").as_deref() != Ok("1") {
            return Err(PollError::Unauthorized);
        }
        let bot_id = configured_id("PANDA_TEST_BOT_ID")?;
        let recipient = configured_id("PANDA_TEST_CHAT_ID")?;
        let socket = PathBuf::from(env::var_os("PANDA_TEST_TOR_SOCKET").ok_or(BAD)?);
        let dir = PathBuf::from(env::var_os("CREDENTIALS_DIRECTORY").ok_or(BAD)?);
        if !dir.is_absolute()
            || !socket.is_absolute()
            || !socket
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_socket())
        {
            return Err(BAD);
        }
        let key = read_key(&dir.join("panda-tor-key")).ok_or(PollError::Unauthorized)?;
        let endpoint = Endpoint {
            bot_id,
            scope: Scope {
                profile: Profile::Admin,
                environment: Environment::Test,
            },
        };
        let target = json!({
            "profile": "admin", "stage": "test", "bot_id": bot_id.get(),
            "recipient": recipient.get(), "kind": "statistics"
        });
        Ok(Self {
            http: TorHttp::unix(&socket)?,
            credential: ServiceCredential::new(key)?,
            endpoint,
            recipient,
            target,
            slot: None,
        })
    }

    pub fn fetch(&mut self) -> Result<Option<Slot>, PollError> {
        self.slot = None;
        let reply =
            self.http
                .request(NEXT, &self.credential, self.target.clone(), 1024, 64 * 1024)?;
        if reply["target"] != self.target {
            return Err(BAD);
        }
        let slot = reply.get("slot").ok_or(BAD)?;
        let size = reply.as_object().ok_or(BAD)?.len();
        if slot.is_null() && size == 2 {
            return Ok(None);
        }
        if size != 3 || slot.as_object().ok_or(BAD)?.len() != 12 {
            return Err(BAD);
        }
        let sections: BTreeMap<String, Metrics> =
            serde_json::from_value(reply["sections"].clone()).map_err(|_| BAD)?;
        if sections.is_empty() || sections.len() > 22 || sections.values().any(Metrics::is_empty) {
            return Err(BAD);
        }
        let data = Slot {
            endpoint: self.endpoint,
            recipient: self.recipient,
            schedule: id(&slot["schedule"])?,
            binding: id(&slot["binding"])?,
            policy: id(&slot["policy"])?,
            revision: id(&slot["revision"])?,
            cadence: slot["cadence"].as_str().ok_or(BAD)?.to_owned(),
            start: number(&slot["start"])?,
            end: number(&slot["end"])?,
            due: number(&slot["due"])?,
            expires: number(&slot["expires"])?,
            observed: number(&slot["observed"])?,
            offset: i16::try_from(slot["offset"].as_i64().ok_or(BAD)?).map_err(|_| BAD)?,
            quiet: quiet(slot.get("quiet").ok_or(BAD)?)?,
            sections,
        };
        self.slot = Some(slot.clone());
        Ok(Some(data))
    }

    /// The socket service must validate the exact rendered content and grant.
    /// Consume local readiness even when the response is lost.
    pub fn stage(&mut self, parts: &[String]) -> Result<bool, PollError> {
        let slot = self.slot.take().ok_or(BAD)?;
        if parts.is_empty()
            || parts.len() > 22
            || parts
                .iter()
                .any(|p| crate::commands::validate_text(p).is_err())
        {
            return Err(BAD);
        }
        let body = json!({"target": self.target, "slot": slot, "parts": parts});
        let reply = self
            .http
            .request(STAGE, &self.credential, body, 65536, 4096)?;
        if reply.as_object().ok_or(BAD)?.len() != 4
            || reply["target"] != self.target
            || reply["slot"] != slot
            || reply["count"].as_u64() != Some(parts.len() as u64)
        {
            return Err(BAD);
        }
        match reply["status"].as_str() {
            Some("staged") => Ok(true),
            Some("already_staged") => Ok(false),
            _ => Err(BAD),
        }
    }
}
