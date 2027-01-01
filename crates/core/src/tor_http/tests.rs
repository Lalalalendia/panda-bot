use super::*;
use crate::inbox::Inbox;
use crate::tor_inbox::TorInbox;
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

fn response(generation: u64, offset: u64) -> Value {
    json!({
        "bot_id": 1, "profile": "admin", "stage": "test",
        "generation": generation, "offset": offset
    })
}

fn credential() -> Result<ServiceCredential, PollError> {
    ServiceCredential::new("a".repeat(32))
}

#[tokio::test]
async fn authenticated_claim_and_commit_use_only_fixed_routes() -> Result<(), PollError> {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(CLAIM))
        .and(header(
            "authorization",
            format!("Bearer {}", "a".repeat(32)),
        ))
        .and(body_json(json!({
            "bot_id": 1, "profile": "admin", "stage": "test"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(response(1, 8)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(COMMIT))
        .and(header(
            "authorization",
            format!("Bearer {}", "a".repeat(32)),
        ))
        .and(body_json(json!({
            "bot_id": 1, "profile": "admin", "stage": "test",
            "generation": 1, "offset": 8, "updates": [{"update_id": 8}]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(response(1, 9)))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let transport = TorHttp::mock(&origin)?;
        let mut inbox = TorInbox::new(ENDPOINT, credential()?, transport)?;
        let previous = inbox.cursor(ENDPOINT)?;
        assert_eq!(previous.offset, 8);
        let mismatched = Update {
            id: 8,
            payload: br#"{"update_id":9}"#.to_vec(),
        };
        assert_eq!(
            inbox.commit(previous, &[mismatched], 9),
            Err(PollError::InvalidBatch)
        );
        let entry = Update {
            id: 8,
            payload: br#"{"update_id":8}"#.to_vec(),
        };
        inbox.commit(previous, &[entry], 9)
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn uncertain_commit_is_not_retried() -> Result<(), PollError> {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(CLAIM))
        .respond_with(ResponseTemplate::new(200).set_body_json(response(1, 8)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(COMMIT))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;
    let origin = server.uri();
    tokio::task::spawn_blocking(move || -> Result<(), PollError> {
        let mut inbox = TorInbox::new(ENDPOINT, credential()?, TorHttp::mock(&origin)?)?;
        let previous = inbox.cursor(ENDPOINT)?;
        assert_eq!(inbox.commit(previous, &[], 8), Err(PollError::Unavailable));
        Ok(())
    })
    .await
    .map_err(|_| PollError::Unavailable)??;
    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn auth_conflict_and_malformed_scope_fail_closed() -> Result<(), PollError> {
    let mut foreign = response(1, 8);
    foreign["profile"] = json!("promo");
    for (status, data, expected) in [
        (403, json!({}), PollError::Unauthorized),
        (409, json!({}), PollError::Conflict),
        (200, response(0, 8), PollError::Protocol),
        (200, foreign, PollError::Protocol),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(CLAIM))
            .respond_with(ResponseTemplate::new(status).set_body_json(data))
            .expect(1)
            .mount(&server)
            .await;
        let origin = server.uri();
        tokio::task::spawn_blocking(move || -> Result<(), PollError> {
            let inbox = TorInbox::new(ENDPOINT, credential()?, TorHttp::mock(&origin)?)?;
            assert!(matches!(inbox.cursor(ENDPOINT), Err(error) if error == expected));
            Ok(())
        })
        .await
        .map_err(|_| PollError::Unavailable)??;
        server.verify().await;
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_relative_socket_path() {
    assert!(matches!(
        TorHttp::unix(std::path::Path::new("relative.sock")),
        Err(PollError::Protocol)
    ));
}
