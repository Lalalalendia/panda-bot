//! CORE-002/008. Versioned private TOR inbox transport.
//! No public listener, arbitrary URL, database access or browser session.
use crate::delivery::Endpoint;
use crate::http_client::{bearer, bounded_body, client_builder};
use crate::inbox::{checked_next_offset, valid_cursor, valid_endpoint, Cursor, PollError, Update};
use crate::tor_inbox::{ServiceCredential, TorInboxTransport};
use crate::{Environment, Profile, Scope};
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use std::num::NonZeroU64;
use std::time::Duration;

const MAX_REQUEST: usize = 8 * 1024 * 1024 + 16 * 1024;
const MAX_RESPONSE: usize = 4096;
const CLAIM: &str = "/internal/panda/v1/inbox/claim";
const COMMIT: &str = "/internal/panda/v1/inbox/commit";

pub struct TorHttp {
    client: Client,
    origin: String,
}

impl TorHttp {
    /// Connect only to an explicitly provisioned Unix socket. The HTTP host
    /// is a fixed placeholder: reqwest sends the request over that socket,
    /// without DNS or TCP fallback. The socket directory needs OS-level ACLs.
    #[cfg(unix)]
    pub fn unix(socket: &std::path::Path) -> Result<Self, PollError> {
        if !socket.is_absolute() {
            return Err(PollError::Protocol);
        }
        let client = client_builder(Duration::from_secs(5))
            .unix_socket(socket)
            .build()
            .map_err(|_| PollError::Unavailable)?;
        Ok(Self {
            client,
            origin: "http://localhost".into(),
        })
    }

    /// The TCP constructor is only compiled into test binaries.
    #[cfg(test)]
    pub(crate) fn mock(origin: &str) -> Result<Self, PollError> {
        let address = reqwest::Url::parse(origin).map_err(|_| PollError::Protocol)?;
        if address.scheme() != "http"
            || address.host_str() != Some("127.0.0.1")
            || address.path() != "/"
            || !address.username().is_empty()
            || address.password().is_some()
            || address.query().is_some()
            || address.fragment().is_some()
        {
            return Err(PollError::Protocol);
        }
        let client = client_builder(Duration::from_secs(5))
            .build()
            .map_err(|_| PollError::Unavailable)?;
        Ok(Self {
            client,
            origin: origin.trim_end_matches('/').into(),
        })
    }

    fn call(
        &self,
        route: &'static str,
        credential: &ServiceCredential,
        body: Value,
    ) -> Result<Cursor, PollError> {
        let body = self.request(route, credential, body, MAX_REQUEST, MAX_RESPONSE)?;
        decode_cursor(&body)
    }

    /// Internal transport shared by the two narrow TOR protocol clients.
    pub(crate) fn request(
        &self,
        route: &'static str,
        credential: &ServiceCredential,
        body: Value,
        max_request: usize,
        max_response: usize,
    ) -> Result<Value, PollError> {
        let body = serde_json::to_vec(&body).map_err(|_| PollError::Protocol)?;
        if body.len() > max_request {
            return Err(PollError::InvalidBatch);
        }
        let response = self
            .client
            .post(format!("{}{route}", self.origin))
            .header(AUTHORIZATION, bearer(credential.bearer_value())?)
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .map_err(|_| PollError::Unavailable)?;
        match response.status().as_u16() {
            200 => {}
            401 | 403 => return Err(PollError::Unauthorized),
            409 => return Err(PollError::Conflict),
            400 | 413 | 422 => return Err(PollError::InvalidBatch),
            _ => return Err(PollError::Unavailable),
        }
        let data = bounded_body(response, max_response).map_err(|error| {
            if error == PollError::InvalidBatch {
                PollError::Protocol
            } else {
                error
            }
        })?;
        serde_json::from_slice(&data).map_err(|_| PollError::Protocol)
    }
}

fn stage(environment: Environment) -> &'static str {
    match environment {
        Environment::Test => "test",
        Environment::Production => "production",
    }
}

pub(crate) fn scope(endpoint: Endpoint) -> Value {
    json!({
        "bot_id": endpoint.bot_id.get(),
        "profile": endpoint.scope.profile.name(),
        "stage": stage(endpoint.scope.environment),
    })
}

pub(crate) fn decode_endpoint(body: &Value) -> Result<Endpoint, PollError> {
    let profile = match body["profile"].as_str() {
        Some("admin") => Profile::Admin,
        Some("tor") => Profile::Tor,
        Some("promo") => Profile::Promo,
        _ => return Err(PollError::Protocol),
    };
    let environment = match body["stage"].as_str() {
        Some("test") => Environment::Test,
        Some("production") => Environment::Production,
        _ => return Err(PollError::Protocol),
    };
    let bot_id = body["bot_id"]
        .as_u64()
        .and_then(NonZeroU64::new)
        .ok_or(PollError::Protocol)?;
    let endpoint = Endpoint {
        scope: Scope {
            profile,
            environment,
        },
        bot_id,
    };
    if !valid_endpoint(endpoint) {
        return Err(PollError::Protocol);
    }
    Ok(endpoint)
}

fn decode_cursor(body: &Value) -> Result<Cursor, PollError> {
    let endpoint = decode_endpoint(body)?;
    let generation = body["generation"]
        .as_u64()
        .and_then(NonZeroU64::new)
        .ok_or(PollError::Protocol)?;
    let offset = body["offset"].as_u64().ok_or(PollError::Protocol)?;
    let cursor = Cursor {
        endpoint,
        generation,
        offset,
    };
    if !valid_cursor(cursor, endpoint) {
        return Err(PollError::Protocol);
    }
    Ok(cursor)
}

impl TorInboxTransport for TorHttp {
    fn claim(
        &self,
        credential: &ServiceCredential,
        endpoint: Endpoint,
    ) -> Result<Cursor, PollError> {
        if !valid_endpoint(endpoint) {
            return Err(PollError::Conflict);
        }
        self.call(CLAIM, credential, scope(endpoint))
    }

    fn commit(
        &self,
        credential: &ServiceCredential,
        previous: Cursor,
        batch: &[Update],
    ) -> Result<Cursor, PollError> {
        if !valid_cursor(previous, previous.endpoint) {
            return Err(PollError::Conflict);
        }
        checked_next_offset(previous.offset, batch)?;
        let mut entries = Vec::with_capacity(batch.len());
        for update in batch {
            let item: Value =
                serde_json::from_slice(&update.payload).map_err(|_| PollError::InvalidBatch)?;
            if item["update_id"].as_u64() != Some(update.id) {
                return Err(PollError::InvalidBatch);
            }
            entries.push(item);
        }
        let mut body = scope(previous.endpoint);
        body["generation"] = json!(previous.generation.get());
        body["offset"] = json!(previous.offset);
        // TOR must validate the events and protect payloads before persistence.
        // Never send a caller-controlled next offset or precomputed permission.
        body["updates"] = json!(entries);
        self.call(COMMIT, credential, body)
    }
}

#[cfg(test)]
mod tests;
