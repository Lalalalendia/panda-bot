//! WireMock preflight pattern adapted from the original bot's src/preflight.rs.
use super::*;
use crate::Scope;
use wiremock::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

fn scope(profile: Profile) -> Endpoint {
    Endpoint {
        bot_id: NonZeroU64::MIN,
        scope: Scope {
            profile,
            environment: Environment::Test,
        },
    }
}

async fn wire(server: &MockServer, profile: Profile, name: &str, response: Value) {
    Mock::given(method("POST"))
        .and(path(format!("/v1/test/{}/{name}", profile.name())))
        .and(header(
            "authorization",
            format!("Bearer {}", "a".repeat(32)),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "source": "telegram", "result": response
        })))
        .expect(1)
        .mount(server)
        .await;
}

async fn ready(server: &MockServer, profile: Profile, configured: bool) {
    wire(server, profile, "getMe", json!({"id": 1, "is_bot": true})).await;
    wire(
        server,
        profile,
        "getWebhookInfo",
        json!({"configured": configured}),
    )
    .await;
}

#[tokio::test]
async fn poll_through_worker_keeps_offset_and_checks_scope() -> Result<(), PollError> {
    let server = MockServer::start().await;
    ready(&server, Profile::Admin, false).await;
    Mock::given(method("POST"))
        .and(path("/v1/test/admin/getUpdates"))
        .and(body_json(json!({
            "offset": 8, "limit": 50, "timeout": 25,
            "allowed_updates": ["message", "callback_query", "my_chat_member"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "source": "telegram", "result": [{"update_id": 8}, {"update_id": 9}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let mut worker =
            WorkerPoller::build(scope(Profile::Admin), &origin, &"a".repeat(32), true)?;
        assert!(matches!(worker.updates(8, 50), Err(PollError::Conflict)));
        assert!(!worker.webhook_active()?);
        let updates = worker.updates(8, 50)?;
        assert_eq!(updates.iter().map(|u| u.id).collect::<Vec<_>>(), [8, 9]);
        assert!(matches!(worker.updates(8, 50), Err(PollError::Conflict)));
        Ok(())
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn refuses_webhook_without_removing_it() -> Result<(), PollError> {
    let server = MockServer::start().await;
    ready(&server, Profile::Admin, true).await;
    Mock::given(method("POST"))
        .and(path("/v1/test/admin/getUpdates"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let mut worker =
            WorkerPoller::build(scope(Profile::Admin), &origin, &"a".repeat(32), true)?;
        assert!(worker.webhook_active()?);
        assert!(matches!(worker.updates(0, 50), Err(PollError::Conflict)));
        Ok(())
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn retry_after_is_not_capped_or_retried() -> Result<(), PollError> {
    let server = MockServer::start().await;
    ready(&server, Profile::Admin, false).await;
    Mock::given(method("POST"))
        .and(path("/v1/test/admin/getUpdates"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false, "source": "telegram", "error_code": 429,
            "parameters": {"retry_after": 3600}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let mut worker =
            WorkerPoller::build(scope(Profile::Admin), &origin, &"a".repeat(32), true)?;
        assert!(!worker.webhook_active()?);
        let delay = NonZeroU64::new(3600).ok_or(PollError::Protocol)?;
        assert!(matches!(
            worker.updates(0, 50),
            Err(PollError::RateLimited(value)) if value == delay
        ));
        Ok(())
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn promo_preflight_reuses_group_permission_checks() -> Result<(), PollError> {
    for invite in [true, false] {
        let server = MockServer::start().await;
        ready(&server, Profile::Promo, false).await;
        wire(
            &server,
            Profile::Promo,
            "getChat",
            json!({"id": -100200, "type": "supergroup", "permissions": {"can_send_messages": true}}),
        )
        .await;
        wire(
            &server,
            Profile::Promo,
            "getChatMember",
            json!({
                "user": {"id": 1}, "status": "administrator", "can_restrict_members": true,
                "can_delete_messages": true, "can_invite_users": invite
            }),
        )
        .await;
        let origin = server.uri();
        tokio::task::spawn_blocking(move || -> Result<(), PollError> {
            let worker =
                WorkerPoller::build(scope(Profile::Promo), &origin, &"a".repeat(32), true)?;
            assert_eq!(
                worker.check_promo_test_group(-100200),
                if invite {
                    Ok(())
                } else {
                    Err(PollError::Unauthorized)
                }
            );
            Ok(())
        })
        .await
        .map_err(|_| PollError::Unavailable)??;
        server.verify().await;
    }
    Ok(())
}

#[test]
fn rejects_untrusted_origin_and_invalid_key_before_io() {
    for origin in [
        "http://example.invalid",
        "https://example.invalid/anything",
        "https://user@example.invalid",
        "https://example.invalid/?extra=1",
    ] {
        assert!(matches!(
            WorkerPoller::new(scope(Profile::Admin), origin, &"a".repeat(32)),
            Err(PollError::Protocol)
        ));
    }
    assert!(matches!(
        WorkerPoller::new(scope(Profile::Admin), "https://example.invalid", "short"),
        Err(PollError::Unauthorized)
    ));
}

#[tokio::test]
async fn promo_receives_anonymous_poll_totals_without_changing_other_profiles(
) -> Result<(), PollError> {
    let server = MockServer::start().await;
    ready(&server, Profile::Promo, false).await;
    let update = json!({
        "update_id": 8,
        "poll": {"id": "fixture-poll", "question": "Book?", "options": [
            {"text": "One", "voter_count": 2}, {"text": "Two", "voter_count": 3}
        ], "total_voter_count": 5, "is_closed": true, "is_anonymous": true,
        "type": "regular", "allows_multiple_answers": false}
    });
    Mock::given(method("POST"))
        .and(path("/v1/test/promo/getUpdates"))
        .and(body_json(json!({
            "offset": 8, "limit": 50, "timeout": 25,
            "allowed_updates": ["message", "callback_query", "my_chat_member",
                "chat_join_request", "chat_member", "poll", "poll_answer",
                "channel_post", "edited_message", "edited_channel_post"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "source": "telegram", "result": [update.clone()]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let mut worker =
            WorkerPoller::build(scope(Profile::Promo), &origin, &"a".repeat(32), true)?;
        assert!(!worker.webhook_active()?);
        let updates = worker.updates(8, 50)?;
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id, 8);
        let actual: Value =
            serde_json::from_slice(&updates[0].payload).map_err(|_| PollError::Protocol)?;
        assert_eq!(actual, update);
        Ok(())
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}
