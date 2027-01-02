use super::*;
use crate::tor_http::TorHttp;
use crate::tor_inbox::ServiceCredential;
use crate::{Environment, Profile, Scope};
use std::num::NonZeroU64;
use wiremock::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const ADMIN: Endpoint = Endpoint {
    scope: Scope {
        profile: Profile::Admin,
        environment: Environment::Test,
    },
    bot_id: NonZeroU64::MIN,
};

fn telegram(result: Value) -> Value {
    json!({"source": "telegram", "ok": true, "result": result})
}

#[test]
fn ambiguous_evidence_and_foreign_destinations_cannot_confirm() {
    for data in [
        telegram(json!({"chat":{"id":-3},"message_id":7})),
        telegram(json!({"chat":{"id":-2},"message_id":0})),
        telegram(json!({"message_id":7})),
        json!({"source":"gateway","ok":true,"result":{"chat":{"id":-2},"message_id":7}}),
    ] {
        assert_eq!(decode(200, &data, -2), Receipt::Unknown);
    }
    for params in [
        json!({}),
        json!({"retry_after":0}),
        json!({"retry_after":"10"}),
        json!({"retry_after":10,"migrate_to_chat_id":-3}),
    ] {
        let data = json!({"source":"telegram","ok":false,"error_code":429,"parameters":params});
        assert_eq!(decode(429, &data, -2), Receipt::Unknown);
    }
}

#[test]
fn migration_and_denial_are_not_permission_to_redirect_or_ban() {
    let mut body = json!({
        "source":"telegram","ok":false,"error_code":400,
        "parameters":{"migrate_to_chat_id":-3}
    });
    assert!(matches!(decode(400, &body, -2), Receipt::Moved(id) if id.get() == -3));
    assert_eq!(decode(400, &body, -3), Receipt::Unknown);
    assert_eq!(decode(403, &body, -2), Receipt::Unknown);
    body["error_code"] = json!(403);
    body["parameters"] = json!({});
    assert_eq!(decode(403, &body, -2), Receipt::Rejected);
}

async fn tor_route(server: &MockServer, name: &str, body: Value, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(format!("/internal/panda/v1/delivery/{name}")))
        .and(header(
            "authorization",
            format!("Bearer {}", "a".repeat(32)),
        ))
        .and(body_json(body))
        .respond_with(response)
        .expect(1)
        .mount(server)
        .await;
}

fn clients(origins: (String, String)) -> Result<(TorDelivery, WorkerPoller), Failure> {
    let auth = ServiceCredential::new("a".repeat(32)).map_err(|_| Failure::InvalidPayload)?;
    let http = TorHttp::mock(&origins.0).map_err(|_| Failure::Unavailable)?;
    let authority = TorDelivery::new(ADMIN, auth, http)?;
    let gateway = WorkerPoller::build(ADMIN, &origins.1, &"b".repeat(32), true)
        .map_err(|_| Failure::Unavailable)?;
    Ok((authority, gateway))
}

async fn cycle(
    worker_response: ResponseTemplate,
    evidence: Value,
    lose_ack: bool,
) -> Result<Option<Receipt>, Failure> {
    let tor = MockServer::start().await;
    let worker = MockServer::start().await;
    let scope = json!({"bot_id":1,"stage":"test","profile":"admin"});
    let mut lease = scope.clone();
    lease["lease"] = json!({"intent":11,"epoch":2,"binding_revision":3});
    let mut permit = lease.clone();
    permit["attempt"] = json!(4);
    permit["destination"] = json!(-2);
    permit["text"] = json!("fixture");
    let mut record = lease.clone();
    record["attempt"] = json!(4);
    record["outcome"] = evidence;
    let mut ack = record.clone();
    ack["recorded"] = json!(true);
    tor_route(
        &tor,
        "claim",
        scope,
        ResponseTemplate::new(200).set_body_json(&lease),
    )
    .await;
    tor_route(
        &tor,
        "begin",
        lease,
        ResponseTemplate::new(200).set_body_json(permit),
    )
    .await;
    let acknowledgement = if lose_ack {
        ResponseTemplate::new(503)
    } else {
        ResponseTemplate::new(200).set_body_json(ack)
    };
    tor_route(&tor, "record", record, acknowledgement).await;
    Mock::given(method("POST"))
        .and(path("/v1/test/admin/sendMessage"))
        .and(header("x-panda-bot", "1"))
        .and(header(
            "authorization",
            format!("Bearer {}", "b".repeat(32)),
        ))
        .and(body_json(json!({"chat_id":-2,"text":"fixture"})))
        .respond_with(worker_response)
        .expect(1)
        .mount(&worker)
        .await;
    let origins = (tor.uri(), worker.uri());
    let result = tokio::task::spawn_blocking(move || {
        let (mut authority, gateway) = clients(origins)?;
        gateway.deliver_one(&mut authority, NonZeroI64::new(-2))
    })
    .await
    .map_err(|_| Failure::Unavailable)?;
    tor.verify().await;
    worker.verify().await;
    assert_eq!(worker.received_requests().await.map(|r| r.len()), Some(1));
    assert_eq!(tor.received_requests().await.map(|r| r.len()), Some(3));
    result
}

#[tokio::test]
async fn one_send_even_if_tor_loses_the_acknowledgement() {
    for lost in [false, true] {
        let result = cycle(
            ResponseTemplate::new(200)
                .set_body_json(telegram(json!({"chat":{"id":-2},"message_id":7}))),
            json!({"kind":"sent","message_id":7}),
            lost,
        )
        .await;
        if lost {
            assert_eq!(result, Err(Failure::Unavailable));
        } else {
            assert!(matches!(result, Ok(Some(Receipt::Sent(id))) if id.get() == 7));
        }
    }
}

#[tokio::test]
async fn ambiguous_handoff_is_recorded_once() {
    let result = cycle(
        ResponseTemplate::new(502).set_body_string("unavailable"),
        json!({"kind":"unknown"}),
        false,
    )
    .await;
    assert_eq!(result, Ok(Some(Receipt::Unknown)));
}

#[tokio::test]
async fn full_delay_is_recorded_without_local_retry() {
    let result = cycle(
        ResponseTemplate::new(429).set_body_json(json!({
            "source":"telegram","ok":false,"error_code":429,"parameters":{"retry_after":86401}
        })),
        json!({"kind":"rate_limited","retry_after_s":86401}),
        false,
    )
    .await;
    assert!(matches!(result, Ok(Some(Receipt::RateLimited(delay))) if delay.get() == 86401));
}

#[tokio::test]
async fn wrong_scope_or_missing_test_recipient_never_claims() -> Result<(), Failure> {
    let tor = MockServer::start().await;
    let worker = MockServer::start().await;
    let origins = (tor.uri(), worker.uri());
    tokio::task::spawn_blocking(move || -> Result<(), Failure> {
        let auth = ServiceCredential::new("a".repeat(32)).map_err(|_| Failure::InvalidPayload)?;
        let http = TorHttp::mock(&origins.0).map_err(|_| Failure::Unavailable)?;
        let mut authority = TorDelivery::new(ADMIN, auth, http)?;
        let mut foreign = ADMIN;
        foreign.scope.profile = Profile::Promo;
        for (endpoint, chat) in [(foreign, NonZeroI64::new(-2)), (ADMIN, None)] {
            let gateway = WorkerPoller::build(endpoint, &origins.1, &"b".repeat(32), true)
                .map_err(|_| Failure::Unavailable)?;
            assert_eq!(
                gateway.deliver_one(&mut authority, chat),
                Err(Failure::WrongEndpoint)
            );
        }
        Ok(())
    })
    .await
    .map_err(|_| Failure::Unavailable)??;
    assert_eq!(tor.received_requests().await.map(|r| r.len()), Some(0));
    assert_eq!(worker.received_requests().await.map(|r| r.len()), Some(0));
    Ok(())
}

#[tokio::test]
async fn empty_queue_and_denied_handoff_never_send() -> Result<(), Failure> {
    for empty in [true, false] {
        let tor = MockServer::start().await;
        let worker = MockServer::start().await;
        let scope = json!({"bot_id":1,"stage":"test","profile":"admin"});
        let mut claim = scope.clone();
        claim["lease"] = Value::Null;
        if !empty {
            claim["lease"] = json!({"intent":11,"epoch":2,"binding_revision":3});
            tor_route(&tor, "begin", claim.clone(), ResponseTemplate::new(403)).await;
        }
        tor_route(
            &tor,
            "claim",
            scope,
            ResponseTemplate::new(200).set_body_json(claim),
        )
        .await;
        let origins = (tor.uri(), worker.uri());
        let result = tokio::task::spawn_blocking(move || {
            let (mut authority, gateway) = clients(origins)?;
            gateway.deliver_one(&mut authority, NonZeroI64::new(-2))
        })
        .await
        .map_err(|_| Failure::Unavailable)?;
        if empty {
            assert_eq!(result, Ok(None));
        } else {
            assert_eq!(result, Err(Failure::NotAuthorized));
        }
        tor.verify().await;
        assert_eq!(worker.received_requests().await.map(|r| r.len()), Some(0));
    }
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn admin_test_runner_verifies_bot_before_claiming() -> Result<(), Failure> {
    for bot_id in [1, 2] {
        let tor = MockServer::start().await;
        let worker = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/test/admin/getMe"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(telegram(json!({"id": bot_id, "is_bot": true}))),
            )
            .expect(1)
            .mount(&worker)
            .await;
        let scope = json!({"bot_id":1,"stage":"test","profile":"admin"});
        if bot_id == 1 {
            let mut empty = scope.clone();
            empty["lease"] = Value::Null;
            tor_route(
                &tor,
                "claim",
                scope,
                ResponseTemplate::new(200).set_body_json(empty),
            )
            .await;
        }
        let origins = (tor.uri(), worker.uri());
        let result = tokio::task::spawn_blocking(move || {
            let (mut authority, gateway) = clients(origins)?;
            crate::test_delivery::checked_cycle(
                &gateway,
                &mut authority,
                NonZeroI64::new(2).ok_or(Failure::InvalidPayload)?,
            )
        })
        .await
        .map_err(|_| Failure::Unavailable)?;
        if bot_id == 1 {
            assert_eq!(result, Ok(None));
        } else {
            assert_eq!(result, Err(Failure::NotAuthorized));
        }
        tor.verify().await;
        worker.verify().await;
        assert_eq!(
            tor.received_requests().await.map(|requests| requests.len()),
            Some(usize::from(bot_id == 1))
        );
        assert_eq!(worker.received_requests().await.map(|r| r.len()), Some(1));
    }
    Ok(())
}
