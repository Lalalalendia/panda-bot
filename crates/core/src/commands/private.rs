//! Accept only original, private human messages from an authenticated inbox.
//! Parsing an update does not establish a binding or grant access.
use super::CommandError;
use crate::inbox::Update;
use serde_json::Value;

const MAX_ID: u64 = 9_007_199_254_740_991;

pub struct PrivateMessage {
    pub actor: u64,
    pub date: u64,
    pub text: String,
}

fn original(update: &Update) -> Result<(Value, u64, u64), CommandError> {
    let bad = CommandError::Invalid;
    if update.id >= MAX_ID || update.payload.len() > 64 * 1024 {
        return Err(bad);
    }
    let event: Value = serde_json::from_slice(&update.payload).map_err(|_| bad)?;
    if event["update_id"].as_u64() != Some(update.id)
        || event.as_object().is_none_or(|fields| fields.len() != 2)
    {
        return Err(bad);
    }
    let message = &event["message"];
    let actor = message["from"]["id"].as_u64().ok_or(bad)?;
    let date = message["date"].as_u64().ok_or(bad)?;
    if !(1..=MAX_ID).contains(&actor)
        || date == 0
        || message["chat"]["id"].as_u64() != Some(actor)
        || message["chat"]["type"].as_str() != Some("private")
        || message["from"]["is_bot"].as_bool() != Some(false)
        || !message["message_id"].as_u64().is_some_and(|id| id > 0)
        || [
            "sender_chat",
            "forward_origin",
            "forward_from",
            "forward_from_chat",
            "forward_date",
            "is_automatic_forward",
            "via_bot",
            "sender_business_bot",
            "business_connection_id",
            "edit_date",
        ]
        .iter()
        .any(|field| message.get(field).is_some())
    {
        return Err(CommandError::Denied);
    }
    Ok((event, actor, date))
}

pub fn private_message(update: &Update) -> Result<PrivateMessage, CommandError> {
    let (event, actor, date) = original(update)?;
    let message = &event["message"];
    if message.get("document").is_some() {
        return Err(CommandError::Invalid);
    }
    let text = message["text"]
        .as_str()
        .ok_or(CommandError::Invalid)?
        .to_owned();
    Ok(PrivateMessage { actor, date, text })
}

/// Metadata of an original private document. The file identifier and body
/// remain in the authenticated inbox; never turn a Telegram value into a URL.
pub struct PrivateDocument {
    pub actor: u64,
    pub date: u64,
    pub filename: String,
    pub mime: Option<String>,
    pub declared_bytes: u64,
}

pub fn private_document(update: &Update) -> Result<PrivateDocument, CommandError> {
    let (event, actor, date) = original(update)?;
    let bad = CommandError::Invalid;
    let message = &event["message"];
    if message.get("text").is_some()
        || message
            .get("caption")
            .is_some_and(|value| value.as_str() != Some(""))
        || message.get("media_group_id").is_some()
    {
        return Err(bad);
    }
    let document = &message["document"];
    let file_id = document["file_id"].as_str().ok_or(bad)?;
    if !(1..=512).contains(&file_id.len())
        || !file_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(bad);
    }
    let filename = document["file_name"].as_str().ok_or(bad)?;
    let declared_bytes = document["file_size"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or(bad)?;
    let mime = match document.get("mime_type") {
        None => None,
        Some(value) => Some(value.as_str().ok_or(bad)?.to_owned()),
    };
    Ok(PrivateDocument {
        actor,
        date,
        filename: filename.to_owned(),
        mime,
        declared_bytes,
    })
}
