//! One text handoff. No public raw send API, cached permit or retry loop.
use super::{WorkerPoller, MAX_SAFE_ID};
use crate::delivery::{Endpoint, Failure, Gateway, Permit, Receipt, Sender};
use crate::http_client::bounded_body;
use crate::tor_delivery::TorDelivery;
use serde_json::{json, Value};
use std::num::{NonZeroI64, NonZeroU64};
use std::time::Duration;

struct TextGateway<'a>(&'a WorkerPoller);

impl WorkerPoller {
    /// Run on a blocking worker thread. Only TOR can issue a permit.
    /// After an unavailable acknowledgement, never replay the send.
    pub fn deliver_one(
        &self,
        authority: &mut TorDelivery,
        only_chat: Option<NonZeroI64>,
    ) -> Result<Option<Receipt>, Failure> {
        if authority.endpoint() != self.scope
            || only_chat.is_some_and(|id| id.get().unsigned_abs() > MAX_SAFE_ID)
        {
            return Err(Failure::WrongEndpoint);
        }
        let sender = Sender::new(self.scope, only_chat)?;
        let Some(lease) = authority.claim()? else {
            return Ok(None);
        };
        sender
            .deliver(lease, authority, &mut TextGateway(self))
            .map(Some)
    }
}

impl Gateway for TextGateway<'_> {
    fn endpoint(&self) -> Endpoint {
        self.0.scope
    }

    fn submit_telegram(&mut self, permit: Permit) -> Receipt {
        let worker = self.0;
        let chat = permit.destination.get();
        let response = worker
            .client
            .post(format!("{}sendMessage", worker.endpoint))
            .header("x-panda-bot", worker.scope.bot_id.get().to_string())
            .timeout(Duration::from_secs(35))
            .json(&json!({"chat_id": chat, "text": permit.text}))
            .send();
        let Ok(response) = response else {
            return Receipt::Unknown;
        };
        let status = response.status().as_u16();
        let Ok(bytes) = bounded_body(response, 512 * 1024) else {
            return Receipt::Unknown;
        };
        let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
            return Receipt::Unknown;
        };
        decode(status, &body, chat)
    }
}

fn decode(status: u16, body: &Value, chat: i64) -> Receipt {
    if body["source"] != "telegram" {
        return Receipt::Unknown;
    }
    if status == 200 && body["ok"] == true && body.get("error_code").is_none() {
        let result = &body["result"];
        if result["chat"]["id"].as_i64() != Some(chat) {
            return Receipt::Unknown;
        }
        return result["message_id"]
            .as_u64()
            .filter(|&id| id <= MAX_SAFE_ID)
            .and_then(NonZeroU64::new)
            .map_or(Receipt::Unknown, Receipt::Sent);
    }
    if body["ok"] != false
        || body["error_code"].as_u64() != Some(u64::from(status))
        || body.get("result").is_some()
    {
        return Receipt::Unknown;
    }
    let params = &body["parameters"];
    let Some(fields) = params.as_object() else {
        return Receipt::Unknown;
    };
    match status {
        429 if fields.len() == 1 => params["retry_after"]
            .as_u64()
            .filter(|&delay| delay <= MAX_SAFE_ID)
            .and_then(NonZeroU64::new)
            .map_or(Receipt::Unknown, Receipt::RateLimited),
        400 if fields.len() == 1 => params["migrate_to_chat_id"]
            .as_i64()
            .filter(|&id| id != chat && id.unsigned_abs() <= MAX_SAFE_ID)
            .and_then(NonZeroI64::new)
            .map_or(Receipt::Unknown, Receipt::Moved),
        // A 403 cannot distinguish a block from other permission failures.
        400 | 403 if fields.is_empty() => Receipt::Rejected,
        _ => Receipt::Unknown,
    }
}

#[cfg(test)]
mod tests;
