use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::{OidcClient, RefreshOutcome, build_http};
use crate::config::IdpConfig;

type R = Result<(), Box<dyn Error>>;

#[derive(Clone, Default)]
struct IdpCalls {
    discovery: Arc<AtomicUsize>,
    jwks: Arc<AtomicUsize>,
    token: Arc<AtomicUsize>,
    token_calls_left_to_fail: Arc<AtomicUsize>,
}

impl IdpCalls {
    fn counts(&self) -> (usize, usize, usize) {
        (
            self.discovery.load(Ordering::SeqCst),
            self.jwks.load(Ordering::SeqCst),
            self.token.load(Ordering::SeqCst),
        )
    }
}

#[derive(Clone)]
struct MockIdp {
    issuer: String,
    calls: IdpCalls,
}

async fn discovery(State(idp): State<MockIdp>) -> Json<Value> {
    idp.calls.discovery.fetch_add(1, Ordering::SeqCst);
    let issuer = &idp.issuer;
    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/auth"),
        "token_endpoint": format!("{issuer}/token"),
        "jwks_uri": format!("{issuer}/jwks"),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
    }))
}

async fn jwks(State(idp): State<MockIdp>) -> Json<Value> {
    idp.calls.jwks.fetch_add(1, Ordering::SeqCst);
    Json(json!({ "keys": [] }))
}

async fn token(State(idp): State<MockIdp>) -> Response {
    idp.calls.token.fetch_add(1, Ordering::SeqCst);
    let fails = idp
        .calls
        .token_calls_left_to_fail
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
            left.checked_sub(1)
        })
        .is_ok();
    if fails {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Json(json!({
        "access_token": "access",
        "token_type": "Bearer",
        "expires_in": 300,
        "refresh_token": "rotated",
    }))
    .into_response()
}

async fn client_of_mock_idp(
    failing_token_calls: usize,
) -> Result<(OidcClient, IdpCalls), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}", listener.local_addr()?);
    let calls = IdpCalls::default();
    calls
        .token_calls_left_to_fail
        .store(failing_token_calls, Ordering::SeqCst);
    let router = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/token", post(token))
        .with_state(MockIdp {
            issuer: issuer.clone(),
            calls: calls.clone(),
        });
    tokio::spawn(async move { axum::serve(listener, router).await });

    let idp = IdpConfig {
        issuer_url: issuer,
        client_id: "insight".to_owned(),
        ..IdpConfig::default()
    };
    let client = OidcClient::flat(&idp, "https://portal.example/callback", build_http(&idp)?);
    Ok((client, calls))
}

async fn refresh(client: &OidcClient) -> RefreshOutcome {
    client.refresh_grant("current").await
}

#[tokio::test]
async fn a_refresh_reuses_the_provider_metadata_an_earlier_refresh_discovered() -> R {
    let (client, calls) = client_of_mock_idp(0).await?;

    for attempt in 1..=2 {
        let outcome = refresh(&client).await;
        assert!(
            matches!(outcome, RefreshOutcome::Refreshed { .. }),
            "refresh {attempt}: {outcome:?}"
        );
    }

    assert_eq!(
        calls.counts(),
        (1, 1, 2),
        "(discovery, JWKS, token) calls for two refreshes"
    );
    Ok(())
}
