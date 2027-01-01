//! CORE-002/003. The only delivery authority is TOR, not local Panda state.
//! This client cannot create intents, authorize recipients or retry sends.
use crate::delivery::{Authority, Endpoint, Failure, Lease, Permit, Receipt};
use crate::inbox::{valid_endpoint, PollError};
use crate::tor_http::{decode_endpoint, scope, TorHttp};
use crate::tor_inbox::ServiceCredential;
use serde_json::{json, Value};
use std::num::{NonZeroI64, NonZeroU64};

const CLAIM: &str = "/internal/panda/v1/delivery/claim";
const BEGIN: &str = "/internal/panda/v1/delivery/begin";
const RECORD: &str = "/internal/panda/v1/delivery/record";
const MAX_REQUEST: usize = 4096;
const MAX_RECEIPT: usize = 4096;
const MAX_PERMIT: usize = 32768;

pub struct TorDelivery {
    endpoint: Endpoint,
    credential: ServiceCredential,
    transport: TorHttp,
}

impl TorDelivery {
    pub fn new(
        endpoint: Endpoint,
        credential: ServiceCredential,
        transport: TorHttp,
    ) -> Result<Self, Failure> {
        if !valid_endpoint(endpoint) {
            return Err(Failure::WrongEndpoint);
        }
        Ok(Self {
            endpoint,
            credential,
            transport,
        })
    }

    /// Claim at most one reference. An empty result is not a cached grant.
    pub fn claim(&self) -> Result<Option<Lease>, Failure> {
        let body = self.call(CLAIM, scope(self.endpoint), MAX_RECEIPT)?;
        self.verify_endpoint(&body)?;
        match body.get("lease") {
            Some(Value::Null) => Ok(None),
            Some(value) => decode_lease(self.endpoint, value).map(Some),
            None => Err(Failure::InvalidPayload),
        }
    }

    fn call(
        &self,
        route: &'static str,
        body: Value,
        response_limit: usize,
    ) -> Result<Value, Failure> {
        self.transport
            .request(
                route,
                &self.credential,
                body,
                MAX_REQUEST,
                response_limit,
            )
            .map_err(failure)
    }

    fn verify_endpoint(&self, body: &Value) -> Result<(), Failure> {
        if decode_endpoint(body).map_err(failure)? != self.endpoint {
            return Err(Failure::WrongEndpoint);
        }
        Ok(())
    }

    fn lease_body(&self, lease: Lease) -> Result<Value, Failure> {
        if lease.endpoint != self.endpoint {
            return Err(Failure::WrongEndpoint);
        }
        for number in [lease.intent, lease.epoch, lease.binding_revision] {
            if number.get() > i64::MAX as u64 {
                return Err(Failure::InvalidPayload);
            }
        }
        let mut body = scope(self.endpoint);
        body["lease"] = json!({
            "intent": lease.intent.get(),
            "epoch": lease.epoch.get(),
            "binding_revision": lease.binding_revision.get(),
        });
        Ok(body)
    }

    fn verify_lease(&self, body: &Value, lease: Lease) -> Result<(), Failure> {
        self.verify_endpoint(body)?;
        if decode_lease(self.endpoint, &body["lease"])? != lease {
            return Err(Failure::Stale);
        }
        Ok(())
    }
}

impl Authority for TorDelivery {
    fn begin(&mut self, lease: Lease) -> Result<Permit, Failure> {
        let request = self.lease_body(lease)?;
        let body = self.call(BEGIN, request, MAX_PERMIT)?;
        self.verify_lease(&body, lease)?;
        let attempt = number(&body["attempt"])?;
        let destination = chat(&body["destination"])?;
        let text = body["text"].as_str().ok_or(Failure::InvalidPayload)?;
        if text.trim().is_empty() || text.len() > 16384 || text.encode_utf16().count() > 4096 {
            return Err(Failure::InvalidPayload);
        }
        // A malformed/uncertain grant never reaches the gateway. TOR alone
        // reconciles a committed attempt; the client never requests it again.
        Ok(Permit {
            lease,
            attempt,
            destination,
            text: text.to_owned(),
        })
    }

    fn record(
        &mut self,
        lease: Lease,
        attempt: NonZeroU64,
        outcome: Receipt,
    ) -> Result<(), Failure> {
        let mut body = self.lease_body(lease)?;
        if attempt.get() > i64::MAX as u64 {
            return Err(Failure::InvalidPayload);
        }
        body["attempt"] = json!(attempt.get());
        let evidence = encode_receipt(outcome)?;
        body["outcome"] = evidence.clone();
        let reply = self.call(RECORD, body, MAX_RECEIPT)?;
        self.verify_lease(&reply, lease)?;
        if number(&reply["attempt"])? != attempt
            || reply["outcome"] != evidence
            || reply["recorded"] != json!(true)
        {
            return Err(Failure::Stale);
        }
        Ok(())
    }
}

fn failure(error: PollError) -> Failure {
    match error {
        PollError::Unauthorized => Failure::NotAuthorized,
        PollError::Conflict => Failure::Stale,
        PollError::InvalidBatch | PollError::Protocol => Failure::InvalidPayload,
        _ => Failure::Unavailable,
    }
}

fn number(value: &Value) -> Result<NonZeroU64, Failure> {
    value
        .as_u64()
        .filter(|value| *value <= i64::MAX as u64)
        .and_then(NonZeroU64::new)
        .ok_or(Failure::InvalidPayload)
}

fn chat(value: &Value) -> Result<NonZeroI64, Failure> {
    value
        .as_i64()
        .filter(|value| value.unsigned_abs() <= 9_007_199_254_740_991)
        .and_then(NonZeroI64::new)
        .ok_or(Failure::InvalidPayload)
}

fn decode_lease(endpoint: Endpoint, body: &Value) -> Result<Lease, Failure> {
    Ok(Lease {
        endpoint,
        intent: number(&body["intent"])?,
        epoch: number(&body["epoch"])?,
        binding_revision: number(&body["binding_revision"])?,
    })
}

fn encode_receipt(outcome: Receipt) -> Result<Value, Failure> {
    Ok(match outcome {
        Receipt::Sent(id) => {
            number(&json!(id.get()))?;
            json!({"kind": "sent", "message_id": id.get()})
        }
        Receipt::RateLimited(delay) => {
            number(&json!(delay.get()))?;
            json!({"kind": "rate_limited", "retry_after_s": delay.get()})
        }
        Receipt::Moved(destination) => {
            chat(&json!(destination.get()))?;
            json!({"kind": "moved", "destination": destination.get()})
        }
        Receipt::Blocked => json!({"kind": "blocked"}),
        Receipt::Rejected => json!({"kind": "rejected"}),
        Receipt::Unknown => json!({"kind": "unknown"}),
    })
}

#[cfg(test)]
mod tests;
