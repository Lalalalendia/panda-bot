use serde_json::Value;

use super::types::*;
use crate::guard::{filters, MessageKind, Sender};

fn user_id(value: &Value) -> Result<u64, Problem> {
    value
        .as_u64()
        .filter(|id| (1..=MAX_ID).contains(id))
        .ok_or(Problem::Malformed)
}

fn user(value: &Value) -> Result<Sender, Problem> {
    let id = user_id(&value["id"])?;
    match value["is_bot"].as_bool() {
        Some(true) => Ok(Sender::Bot(id)),
        Some(false) => Ok(Sender::User(id)),
        None => Err(Problem::Malformed),
    }
}

fn sender(value: &Value) -> Result<Sender, Problem> {
    // Telegram may supply a fake from user on behalf of sender_chat.
    // Never use that user as an individual target.
    if let Some(chat) = value.get("sender_chat") {
        let id = chat["id"]
            .as_i64()
            .filter(|id| *id < 0 && id.unsigned_abs() <= MAX_ID)
            .ok_or(Problem::Malformed)?;
        return Ok(Sender::Chat(id));
    }
    value.get("from").map_or(Ok(Sender::Unknown), user)
}

fn time(value: &Value, now: u64) -> Result<u64, Problem> {
    value
        .as_u64()
        .filter(|at| *at > 0 && *at <= now)
        .ok_or(Problem::Malformed)
}

fn chat(value: &Value, partition: Partition) -> Result<bool, Problem> {
    let id = value["id"]
        .as_i64()
        .filter(|id| *id != 0 && id.unsigned_abs() <= MAX_ID)
        .ok_or(Problem::Malformed)?;
    match value["type"].as_str() {
        Some("private") if id > 0 => Ok(false),
        Some("channel") if id < 0 => Ok(false),
        Some("group" | "supergroup") if id == partition.chat_id => Ok(true),
        Some("group" | "supergroup") if id < 0 => Err(Problem::ForeignChat),
        _ => Err(Problem::Malformed),
    }
}

fn entity(value: &Value) -> Result<OwnedEntity, Problem> {
    let offset = value["offset"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Problem::Malformed)?;
    let length = value["length"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Problem::Malformed)?;
    if length == 0 {
        return Err(Problem::Malformed);
    }
    let kind = match value["type"].as_str().ok_or(Problem::Malformed)? {
        "url" => OwnedKind::Url,
        "text_link" => {
            let target = value["url"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 2048)
                .ok_or(Problem::Coverage)?;
            OwnedKind::TextLink(target.to_owned())
        }
        "mention"
        | "hashtag"
        | "cashtag"
        | "bot_command"
        | "email"
        | "phone_number"
        | "bold"
        | "italic"
        | "underline"
        | "strikethrough"
        | "spoiler"
        | "blockquote"
        | "expandable_blockquote"
        | "code"
        | "pre"
        | "text_mention"
        | "custom_emoji" => OwnedKind::Other,
        _ => OwnedKind::Unsupported,
    };
    Ok(OwnedEntity {
        offset,
        length,
        kind,
    })
}

fn entities(value: &Value, field: &str) -> Result<Vec<OwnedEntity>, Problem> {
    let Some(value) = value.get(field) else {
        return Ok(Vec::new());
    };
    let array = value.as_array().ok_or(Problem::Malformed)?;
    if array.len() > filters::MAX_ENTITIES {
        return Err(Problem::Size);
    }
    array.iter().map(entity).collect()
}

fn provenance(value: &Value) -> Provenance {
    if [
        "forward_origin",
        "forward_from",
        "forward_from_chat",
        "forward_sender_name",
        "forward_date",
        "is_automatic_forward",
        "quote",
        "external_reply",
    ]
    .iter()
    .any(|key| value.get(key).is_some())
    {
        Provenance::QuotedOrForwarded
    } else if value.get("via_bot").is_some() {
        Provenance::Unknown
    } else {
        Provenance::Original
    }
}

fn message(value: &Value, edit: bool, binding: Binding) -> Result<Event, Problem> {
    if !chat(&value["chat"], binding.partition)? {
        return Ok(Event::Routed(Route::OtherProfileFeature));
    }
    let id = value["message_id"]
        .as_i64()
        .filter(|id| *id > 0 && *id as u64 <= MAX_ID)
        .ok_or(Problem::Malformed)?;
    let sender = sender(value)?;
    let published_at = time(&value["date"], binding.now)?;
    let revision_at = if edit {
        let at = time(&value["edit_date"], binding.now)?;
        if at < published_at {
            return Err(Problem::Malformed);
        }
        at
    } else {
        if value.get("edit_date").is_some() {
            return Err(Problem::Malformed);
        }
        published_at
    };
    let origin = provenance(value);
    let text = value.get("text");
    let caption = value.get("caption");
    if text.is_some() && caption.is_some() {
        return Err(Problem::Malformed);
    }
    let (body, entity_field, content_kind) = match (text, caption, edit) {
        (Some(t), None, false) => (
            t.as_str().ok_or(Problem::Malformed)?,
            "entities",
            MessageKind::Text,
        ),
        (Some(t), None, true) => (
            t.as_str().ok_or(Problem::Malformed)?,
            "entities",
            MessageKind::EditedText,
        ),
        (None, Some(t), false) => (
            t.as_str().ok_or(Problem::Malformed)?,
            "caption_entities",
            MessageKind::Caption,
        ),
        (None, Some(t), true) => (
            t.as_str().ok_or(Problem::Malformed)?,
            "caption_entities",
            MessageKind::EditedCaption,
        ),
        _ => ("", "", MessageKind::Unsupported),
    };
    if body.len() > filters::MAX_TEXT_BYTES {
        return Err(Problem::Size);
    }
    let service = [
        "new_chat_members",
        "left_chat_member",
        "pinned_message",
        "migrate_to_chat_id",
        "migrate_from_chat_id",
        "group_chat_created",
        "supergroup_chat_created",
        "new_chat_title",
        "new_chat_photo",
        "delete_chat_photo",
    ]
    .iter()
    .any(|key| value.get(key).is_some());
    let kind = if service {
        if text.is_some() || caption.is_some() {
            return Err(Problem::Malformed);
        }
        MessageKind::Service
    } else if value.get("media_group_id").is_some() {
        MessageKind::Album
    } else if origin == Provenance::QuotedOrForwarded {
        MessageKind::Forwarded
    } else {
        content_kind
    };
    let wrong_entities = if text.is_some() {
        value.get("caption_entities").is_some()
    } else if caption.is_some() {
        value.get("entities").is_some()
    } else {
        value.get("entities").is_some() || value.get("caption_entities").is_some()
    };
    if wrong_entities {
        return Err(Problem::Malformed);
    }
    let parsed = if entity_field.is_empty() {
        Vec::new()
    } else {
        entities(value, entity_field)?
    };
    let is_command = !edit
        && content_kind == MessageKind::Text
        && value["entities"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|e| e["type"] == "bot_command" && e["offset"].as_u64() == Some(0))
        });
    let mut result = Message {
        id,
        sender,
        kind,
        provenance: origin,
        published_at,
        revision_at,
        is_edit: edit,
        is_command,
        complete: (service || content_kind != MessageKind::Unsupported)
            && !matches!(kind, MessageKind::Album | MessageKind::Unsupported)
            && origin != Provenance::Unknown
            && sender != Sender::Unknown,
        text: body.to_owned(),
        entities: parsed,
    };
    // Reuse the exact UTF-16/overlap validator from filters, including non-link entities.
    if filters::link_spans(&result.text, &result.entities()).is_err() {
        result.complete = false;
    }
    Ok(Event::Message(result))
}

fn membership(value: &Value) -> Result<Membership, Problem> {
    match value["status"].as_str() {
        Some("creator" | "administrator") => Ok(Membership::Administrator),
        Some("member") => Ok(Membership::Member),
        Some("restricted") => match value["is_member"].as_bool() {
            Some(true) => Ok(Membership::RestrictedMember),
            Some(false) => Ok(Membership::RestrictedNonMember),
            None => Err(Problem::Malformed),
        },
        Some("left") => Ok(Membership::Left),
        Some("kicked") => Ok(Membership::Banned),
        _ => Err(Problem::Coverage),
    }
}

fn member_change(value: &Value, own_bot: bool, binding: Binding) -> Result<Event, Problem> {
    if !chat(&value["chat"], binding.partition)? {
        return Ok(Event::Routed(Route::OtherProfileFeature));
    }
    let old = &value["old_chat_member"];
    let new = &value["new_chat_member"];
    let subject = user(&new["user"])?;
    if user(&old["user"])? != subject
        || (own_bot && subject != Sender::Bot(binding.partition.endpoint.bot_id.get()))
        || (!own_bot && subject == Sender::Bot(binding.partition.endpoint.bot_id.get()))
    {
        return Err(Problem::Malformed);
    }
    Ok(Event::Membership(MembershipChange {
        actor: user(&value["from"])?,
        subject,
        at: time(&value["date"], binding.now)?,
        before: membership(old)?,
        after: membership(new)?,
        bot_membership: own_bot,
    }))
}

fn join(value: &Value, binding: Binding) -> Result<Event, Problem> {
    if !chat(&value["chat"], binding.partition)? {
        return Ok(Event::Routed(Route::OtherProfileFeature));
    }
    let Sender::User(user) = user(&value["from"])? else {
        return Err(Problem::Malformed);
    };
    Ok(Event::JoinRequest(JoinRequest {
        user,
        at: time(&value["date"], binding.now)?,
        user_chat_id: user_id(&value["user_chat_id"])?,
    }))
}

/// Decode the already committed/re-serialized Core update. The original
/// poller normalizes JSON; raw untrusted JSON is not an ingestion API here.
pub fn decode(row: Committed<'_>, binding: Binding) -> Result<Decoded, Problem> {
    row.check(binding)?;
    let value: Value =
        serde_json::from_slice(&row.update.payload).map_err(|_| Problem::Malformed)?;
    let object = value.as_object().ok_or(Problem::Malformed)?;
    if object.len() != 2 || value["update_id"].as_u64() != Some(row.key.update_id) {
        return Err(Problem::Malformed);
    }
    let (kind, body) = object
        .iter()
        .find(|(key, _)| key.as_str() != "update_id")
        .ok_or(Problem::Malformed)?;
    if !body.is_object() {
        return Err(Problem::Malformed);
    }
    let event = match kind.as_str() {
        "message" => message(body, false, binding)?,
        "edited_message" => message(body, true, binding)?,
        "chat_join_request" => join(body, binding)?,
        "chat_member" => member_change(body, false, binding)?,
        "my_chat_member" => member_change(body, true, binding)?,
        // A callback must first be resolved via TOR's stored challenge/contact;
        // never infer its community or authority from callback_data or message.chat.
        "callback_query" => Event::Routed(Route::CallbackResolver),
        "channel_post" | "edited_channel_post" | "poll" | "poll_answer" => {
            Event::Routed(Route::OtherProfileFeature)
        }
        _ => Event::Routed(Route::Unsupported),
    };
    Ok(Decoded {
        key: row.key,
        event,
        valid_until: row.lease_valid_until.min(binding.valid_until),
    })
}
