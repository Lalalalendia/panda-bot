//! CORE-001/006/008: HTTP transport adapted from Lalalalendia/bot.
//! Source: src/telegram.rs at ff30fb6469fb77b7de947791328fae9277bf62f4.
//! Synchronous poller only; use a dedicated synchronous worker thread.
mod outbound;
mod preflight;

use crate::delivery::Endpoint;
use crate::http_client::{bearer, bounded_body, client_builder};
use crate::inbox::{PollError, Poller, Update};
use crate::{Environment, Profile};
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, AUTHORIZATION};
use reqwest::Url;
use serde_json::{json, Value};
use std::num::NonZeroU64;
use std::time::Duration;

const MAX_SAFE_ID: u64 = 9_007_199_254_740_991;
const MAX_RESPONSE: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Method {
    Me,
    Webhook,
    Updates,
    Chat,
    Member,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Me => "getMe",
            Self::Webhook => "getWebhookInfo",
            Self::Updates => "getUpdates",
            Self::Chat => "getChat",
            Self::Member => "getChatMember",
        }
    }

    fn max_bytes(self) -> usize {
        match self {
            Self::Updates => MAX_RESPONSE,
            _ => 512 * 1024,
        }
    }
}

/// One configured Worker origin and credential per bot/environment. The
/// credential is distinct from the TOR service key and the BotFather token.
pub struct WorkerPoller {
    client: Client,
    endpoint: String,
    scope: Endpoint,
    polling_ready: bool,
}

impl WorkerPoller {
    pub fn new(scope: Endpoint, origin: &str, key: &str) -> Result<Self, PollError> {
        Self::build(scope, origin, key, false)
    }

    fn build(
        scope: Endpoint,
        origin: &str,
        key: &str,
        allow_loopback: bool,
    ) -> Result<Self, PollError> {
        if scope.bot_id.get() > MAX_SAFE_ID {
            return Err(PollError::Conflict);
        }
        let base = Url::parse(origin).map_err(|_| PollError::Protocol)?;
        let local =
            allow_loopback && base.scheme() == "http" && base.host_str() == Some("127.0.0.1");
        if (base.scheme() != "https" && !local)
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.path() != "/"
        {
            return Err(PollError::Protocol);
        }
        if !(32..=128).contains(&key.len())
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(PollError::Unauthorized);
        }
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, bearer(key)?);
        // Adapted from Telegram::new in the original bot. Never follow
        // redirects or perform even library-level automatic request retries.
        let client = client_builder(Duration::from_secs(40))
            .https_only(!local)
            .default_headers(headers)
            .build()
            .map_err(|_| PollError::Unavailable)?;
        let stage = match scope.scope.environment {
            Environment::Test => "test",
            Environment::Production => "production",
        };
        let endpoint = format!("{}v1/{stage}/{}/", base, scope.scope.profile.name());
        Ok(Self {
            client,
            endpoint,
            scope,
            polling_ready: false,
        })
    }

    // Adapted from Telegram::call. Unlike the original, every failure returns
    // immediately and the caller can honor the entire confirmed retry_after.
    fn call(&self, method: Method, body: Value) -> Result<Value, PollError> {
        let response = self
            .client
            .post(format!("{}{}", self.endpoint, method.name()))
            .timeout(Duration::from_secs(match method {
                Method::Updates => 40,
                _ => 10,
            }))
            .json(&body)
            .send()
            .map_err(|_| PollError::Unavailable)?;
        let status = response.status();
        if status.is_redirection() || status.is_server_error() {
            return Err(PollError::Unavailable);
        }
        let data = bounded_body(response, method.max_bytes())?;
        let data: Value = serde_json::from_slice(&data).map_err(|_| PollError::Protocol)?;
        if data["source"] == "telegram" && data["ok"] == false {
            if data["error_code"] == 429 {
                let seconds = data["parameters"]["retry_after"]
                    .as_u64()
                    .and_then(NonZeroU64::new)
                    .ok_or(PollError::Protocol)?;
                return Err(PollError::RateLimited(seconds));
            }
            return Err(PollError::Unavailable);
        }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(PollError::Unauthorized);
        }
        if !status.is_success() || data["source"] != "telegram" || data["ok"] != true {
            return Err(PollError::Protocol);
        }
        data.get("result")
            .filter(|value| !value.is_null())
            .cloned()
            .ok_or(PollError::Protocol)
    }

    fn verify_identity(&self) -> Result<(), PollError> {
        let me = self.call(Method::Me, json!({}))?;
        if me["id"].as_u64() != Some(self.scope.bot_id.get()) || me["is_bot"] != true {
            return Err(PollError::Conflict);
        }
        Ok(())
    }

    /// Admin test runtime checks scope and expected private recipient before
    /// any request, then verifies getMe before reserving a TOR intent.
    #[cfg(unix)]
    pub(crate) fn check_admin_test_identity(
        &self,
        expected: Endpoint,
        chat: std::num::NonZeroI64,
    ) -> Result<(), crate::delivery::Failure> {
        if self.scope != expected
            || self.scope.scope.profile != Profile::Admin
            || self.scope.scope.environment != Environment::Test
            || chat.get() <= 0
            || chat.get().unsigned_abs() > MAX_SAFE_ID
        {
            return Err(crate::delivery::Failure::WrongEndpoint);
        }
        self.verify_identity()
            .map_err(|_| crate::delivery::Failure::NotAuthorized)
    }

    /// The original Shield24 preflight requires a writable supergroup and
    /// three moderation rights. Reuse it for explicit Promo test acceptance.
    /// No state changes, group enrollment or authority is granted here.
    pub fn check_promo_test_group(&self, chat_id: i64) -> Result<(), PollError> {
        if self.scope.scope.profile != Profile::Promo
            || self.scope.scope.environment != Environment::Test
            || chat_id >= 0
            || chat_id.unsigned_abs() > MAX_SAFE_ID
        {
            return Err(PollError::Conflict);
        }
        self.verify_identity()?;
        let webhook = self.call(Method::Webhook, json!({}))?;
        if webhook["configured"].as_bool() != Some(false) {
            return Err(PollError::WebhookActive);
        }
        let chat = self.call(Method::Chat, json!({"chat_id": chat_id}))?;
        if chat["id"].as_i64() != Some(chat_id) {
            return Err(PollError::Conflict);
        }
        preflight::validate_group(&chat).map_err(|_| PollError::Protocol)?;
        let member = self.call(
            Method::Member,
            json!({"chat_id": chat_id, "user_id": self.scope.bot_id.get()}),
        )?;
        if member["user"]["id"].as_u64() != Some(self.scope.bot_id.get()) {
            return Err(PollError::Conflict);
        }
        preflight::validate_administrator(&member).map_err(|_| PollError::Unauthorized)
    }
}

impl Poller for WorkerPoller {
    fn endpoint(&self) -> Endpoint {
        self.scope
    }

    fn webhook_active(&mut self) -> Result<bool, PollError> {
        self.polling_ready = false;
        self.verify_identity()?;
        let info = self.call(Method::Webhook, json!({}))?;
        let active = info["configured"].as_bool().ok_or(PollError::Protocol)?;
        self.polling_ready = !active;
        Ok(active)
    }

    fn updates(&mut self, offset: u64, limit: u8) -> Result<Vec<Update>, PollError> {
        // Require fresh preflight before each poll; failure consumes readiness.
        if !std::mem::take(&mut self.polling_ready) {
            return Err(PollError::Conflict);
        }
        if offset > MAX_SAFE_ID || !(1..=50).contains(&limit) {
            return Err(PollError::InvalidBatch);
        }
        let mut types = vec!["message", "callback_query", "my_chat_member"];
        if self.scope.scope.profile == Profile::Promo {
            types.extend([
                "chat_join_request",
                "chat_member",
                "poll",
                "poll_answer",
                "channel_post",
                "edited_message",
                "edited_channel_post",
            ]);
        }
        let response = self.call(
            Method::Updates,
            json!({"offset": offset, "limit": limit, "timeout": 25, "allowed_updates": types}),
        )?;
        let entries = response.as_array().ok_or(PollError::Protocol)?;
        if entries.len() > usize::from(limit) {
            return Err(PollError::InvalidBatch);
        }
        let mut updates = Vec::with_capacity(entries.len());
        let mut next = offset;
        let mut remaining = MAX_RESPONSE;
        for entry in entries {
            let id = entry["update_id"]
                .as_u64()
                .filter(|&id| id >= next && id < MAX_SAFE_ID)
                .ok_or(PollError::InvalidBatch)?;
            let payload = serde_json::to_vec(entry).map_err(|_| PollError::Protocol)?;
            if payload.len() > remaining {
                return Err(PollError::InvalidBatch);
            }
            remaining -= payload.len();
            updates.push(Update { id, payload });
            next = id + 1;
        }
        Ok(updates)
    }
}

#[cfg(test)]
mod tests;
