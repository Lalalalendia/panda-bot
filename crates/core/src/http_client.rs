//! Shared bounded HTTP primitives extracted from the Shield24 Worker port.
use crate::inbox::PollError;
use reqwest::blocking::{Client, ClientBuilder, Response};
use reqwest::header::HeaderValue;
use std::io::Read;
use std::time::Duration;

pub(crate) fn client_builder(timeout: Duration) -> ClientBuilder {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(5))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
}

pub(crate) fn bearer(key: &str) -> Result<HeaderValue, PollError> {
    let mut value =
        HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| PollError::Unauthorized)?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn bounded_body(response: Response, max: usize) -> Result<Vec<u8>, PollError> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(PollError::InvalidBatch);
    }
    let mut reader = response;
    let mut data = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        let count = reader
            .read(&mut chunk)
            .map_err(|_| PollError::Unavailable)?;
        if count == 0 {
            break;
        }
        if count > max - data.len() {
            return Err(PollError::InvalidBatch);
        }
        data.extend_from_slice(&chunk[..count]);
    }
    Ok(data)
}
