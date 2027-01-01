//! Read-only group checks ported from Lalalalendia/bot, src/preflight.rs.
//! Source: ff30fb6469fb77b7de947791328fae9277bf62f4.
use anyhow::{Context, Result};
use serde_json::Value;

pub(super) fn validate_group(chat: &Value) -> Result<()> {
    anyhow::ensure!(
        chat["type"] == "supergroup",
        "TEST_CHAT_ID must identify a Telegram supergroup"
    );
    let permissions = chat["permissions"]
        .as_object()
        .context("getChat did not expose the group's default permissions")?;
    anyhow::ensure!(
        permissions.get("can_send_messages") == Some(&Value::Bool(true)),
        "the test supergroup must allow members to send messages by default"
    );
    // The bot restores group defaults after CAPTCHA, so absent or malformed
    // permission data cannot be treated as permissive.
    anyhow::ensure!(
        permissions.values().all(Value::is_boolean),
        "Telegram returned invalid group permission values"
    );
    Ok(())
}

pub(super) fn validate_administrator(member: &Value) -> Result<()> {
    anyhow::ensure!(
        member["status"] == "administrator",
        "bot must be a group administrator (getChatMember.status)"
    );
    for (key, purpose) in [
        (
            "can_restrict_members",
            "restricting and releasing new members",
        ),
        (
            "can_delete_messages",
            "cleaning CAPTCHA and moderated messages",
        ),
        ("can_invite_users", "approving and declining join requests"),
    ] {
        anyhow::ensure!(
            member[key] == true,
            "bot is missing {key}, required for {purpose}"
        );
    }
    Ok(())
}
