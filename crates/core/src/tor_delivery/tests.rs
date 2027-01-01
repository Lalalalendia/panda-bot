use super::*;
use crate::{Environment, Profile, Scope};
use wiremock::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const ENDPOINT: Endpoint = Endpoint {
    scope: Scope {
        profile: Profile::Admin,
        environment: Environment::Test,
    },
    bot_id: NonZeroU64::MIN,
};

fn reference() -> Value {
    json!({"intent": 11, "epoch": 7, "binding_revision": 5})
}

fn response() -> Value {
    let mut value = scope(ENDPOINT);
    value["lease"] = reference();
    value
}

fn permit() -> Value {
    let mut value = response();
    value["attempt"] = json!(13);
    value["destination"] = json!(-42);
    value["text"] = json!("fixture");
    value
}

fn client(origin: &str) -> Result<TorDelivery, Failure> {
    let credential = ServiceCredential::new("a".repeat(32)).map_err(failure)?;
    TorDelivery::new(
        ENDPOINT,
        credential,
        TorHttp::mock(origin).map_err(failure)?,
    )
}

#[tokio::test]
async fn claim_begin_and_record_are_fixed_scoped_requests() -> Result<(), Failure> {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(CLAIM))
        .and(header(
            "authorization",
            format!("Bearer {}", "a".repeat(32)),
        ))
        .and(body_json(scope(ENDPOINT)))
        .respond_with(ResponseTemplate::new(200).set_body_json(response()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(BEGIN))
        .and(body_json(response()))
        .respond_with(ResponseTemplate::new(200).set_body_json(permit()))
        .expect(1)
        .mount(&server)
        .await;
    let mut evidence = response();
    evidence["attempt"] = json!(13);
    evidence["outcome"] = json!({"kind": "rate_limited", "retry_after_s": 3600});
    let mut ack = evidence.clone();
    ack["recorded"] = json!(true);
    Mock::given(method("POST"))
        .and(path(RECORD))
        .and(body_json(evidence))
        .respond_with(ResponseTemplate::new(200).set_body_json(ack))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), Failure> {
        let mut authority = client(&origin)?;
        let lease = authority.claim()?.ok_or(Failure::Stale)?;
        let permit = authority.begin(lease)?;
        assert_eq!(permit.destination.get(), -42);
        assert_eq!(permit.text, "fixture");
        assert_eq!(permit.attempt.get(), 13);
        let delay = NonZeroU64::new(3600).ok_or(Failure::InvalidPayload)?;
        authority.record(lease, permit.attempt, Receipt::RateLimited(delay))
    })
    .await
    .map_err(|_| Failure::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn foreign_or_stale_grants_are_never_permits() -> Result<(), Failure> {
    let mut foreign = permit();
    foreign["profile"] = json!("promo");
    let mut stale = permit();
    stale["lease"]["epoch"] = json!(8);
    let mut malformed = permit();
    malformed["destination"] = json!(0);
    for (body, expected) in [
        (foreign, Failure::WrongEndpoint),
        (stale, Failure::Stale),
        (malformed, Failure::InvalidPayload),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(BEGIN))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .expect(1)
            .mount(&server)
            .await;
        let origin = server.uri();
        tokio::task::spawn_blocking(move || -> Result<(), Failure> {
            let lease = decode_lease(ENDPOINT, &reference())?;
            assert!(matches!(client(&origin)?.begin(lease), Err(e) if e == expected));
            Ok(())
        })
        .await
        .map_err(|_| Failure::Unavailable)??;
        server.verify().await;
    }
    Ok(())
}

#[tokio::test]
async fn uncertain_handoff_and_receipt_do_not_retry() -> Result<(), Failure> {
    let server = MockServer::start().await;
    for route in [BEGIN, RECORD] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
    }
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), Failure> {
        let lease = decode_lease(ENDPOINT, &reference())?;
        let mut authority = client(&origin)?;
        assert!(matches!(authority.begin(lease), Err(Failure::Unavailable)));
        assert_eq!(
            authority.record(lease, NonZeroU64::MIN, Receipt::Unknown),
            Err(Failure::Unavailable)
        );
        Ok(())
    })
    .await
    .map_err(|_| Failure::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn receipt_ack_must_match_and_empty_claim_is_explicit() -> Result<(), Failure> {
    let server = MockServer::start().await;
    let mut empty = scope(ENDPOINT);
    empty["lease"] = Value::Null;
    Mock::given(method("POST"))
        .and(path(CLAIM))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty))
        .expect(1)
        .mount(&server)
        .await;
    let mut wrong = response();
    wrong["attempt"] = json!(1);
    wrong["outcome"] = json!({"kind": "rejected"});
    wrong["recorded"] = json!(true);
    Mock::given(method("POST"))
        .and(path(RECORD))
        .respond_with(ResponseTemplate::new(200).set_body_json(wrong))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), Failure> {
        let mut authority = client(&origin)?;
        assert!(authority.claim()?.is_none());
        let lease = decode_lease(ENDPOINT, &reference())?;
        assert_eq!(
            authority.record(lease, NonZeroU64::MIN, Receipt::Unknown),
            Err(Failure::Stale)
        );
        Ok(())
    })
    .await
    .map_err(|_| Failure::Unavailable)??;
    server.verify().await;
    Ok(())
}
