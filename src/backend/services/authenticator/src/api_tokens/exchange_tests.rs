use std::sync::LazyLock;

use axum::body::to_bytes;
use axum::http::StatusCode;
use axum::http::header::CACHE_CONTROL;
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, TimeZone as _, Utc};
use p256::elliptic_curve::Generate as _;
use p256::pkcs8::{EncodePrivateKey as _, LineEnding};
use sea_orm::{DatabaseBackend, DbErr, MockDatabase};
use secrecy::ExposeSecret as _;
use serde_json::Value;
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::entity::api_tokens;
use super::exchange::{Audience, ExchangeEnv, respond};
use super::{TokenHash, mint};
use crate::config::AuthenticatorConfig;
use crate::identity::{IdpIdentity, PersonResolution, PersonResolver};
use crate::jwt::KeyStore;

type R = Result<(), Box<dyn std::error::Error>>;

const TENANT: Uuid = Uuid::from_u128(0x018f_0000_0000_7000_8000_0000_0000_0010);
const PERSON: Uuid = Uuid::from_u128(0x018f_0000_0000_7000_8000_0000_0000_0011);
const TOKEN_ID: Uuid = Uuid::from_u128(0x018f_0000_0000_7000_8000_0000_0000_0012);
const ISSUER: &str = "https://gw.example";

static NOW: LazyLock<DateTime<Utc>> =
    LazyLock::new(|| Utc.timestamp_opt(Utc::now().timestamp(), 0).unwrap());

fn now() -> DateTime<Utc> {
    *NOW
}

fn config() -> AuthenticatorConfig {
    AuthenticatorConfig {
        gateway_issuer: ISSUER.to_owned(),
        ..AuthenticatorConfig::default()
    }
}

fn keystore() -> Result<KeyStore, Box<dyn std::error::Error>> {
    let pem = p256::SecretKey::generate().to_pkcs8_pem(LineEnding::LF)?;
    Ok(KeyStore::from_pem_for_test(&pem)?)
}

fn row(expires_at: DateTime<Utc>) -> api_tokens::Model {
    api_tokens::Model {
        id: TOKEN_ID,
        insight_tenant_id: TENANT,
        token_hash: stored_hash(),
        person_id: PERSON,
        label: "laptop".to_owned(),
        hint: "iapi_v1_0123ab******aaaa".to_owned(),
        created_by: PERSON,
        created_at: now() - Duration::days(1),
        expires_at,
    }
}

enum Roles {
    Admin,
    Member,
    Failing,
}

#[async_trait::async_trait]
impl PersonResolver for Roles {
    async fn resolve(&self, _: &IdpIdentity) -> anyhow::Result<Option<PersonResolution>> {
        Ok(None)
    }

    async fn active_roles(&self, person_id: &str, tenant_id: &str) -> anyhow::Result<Vec<String>> {
        assert_eq!(
            (person_id, tenant_id),
            (PERSON.to_string().as_str(), TENANT.to_string().as_str())
        );
        match self {
            Self::Admin => Ok(vec!["admin".to_owned()]),
            Self::Member => Ok(vec!["member".to_owned()]),
            Self::Failing => anyhow::bail!("synthetic identity outage"),
        }
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

const SECRET: &str = "syntheticSecretForExchangeTests0123456789ab";

fn minted_token() -> String {
    format!("iapi_v1_{}.{SECRET}", TOKEN_ID.simple())
}

fn stored_hash() -> Vec<u8> {
    let token = format!("iapi_v1_{}.{SECRET}", TOKEN_ID.simple());
    TokenHash::derive(TOKEN_ID, &token).as_bytes().to_vec()
}

async fn answer(
    db: &sea_orm::DatabaseConnection,
    slots: &Semaphore,
    cfg: &AuthenticatorConfig,
    keystore: &KeyStore,
    authorization: Option<&str>,
) -> Response {
    answer_as(&Roles::Admin, db, slots, cfg, keystore, authorization).await
}

async fn answer_as(
    resolver: &Roles,
    db: &sea_orm::DatabaseConnection,
    slots: &Semaphore,
    cfg: &AuthenticatorConfig,
    keystore: &KeyStore,
    authorization: Option<&str>,
) -> Response {
    answer_for(
        Audience::Gateway,
        resolver,
        db,
        slots,
        cfg,
        keystore,
        authorization,
    )
    .await
}

async fn answer_for(
    audience: Audience,
    resolver: &Roles,
    db: &sea_orm::DatabaseConnection,
    slots: &Semaphore,
    cfg: &AuthenticatorConfig,
    keystore: &KeyStore,
    authorization: Option<&str>,
) -> Response {
    respond(
        &ExchangeEnv {
            db,
            slots,
            keystore,
            cfg,
            resolver,
        },
        authorization,
        audience,
        now(),
    )
    .await
}

const MCP_ORIGIN: &str = "https://insight.example";

fn mcp_config() -> AuthenticatorConfig {
    let mut cfg = config();
    cfg.mcp_oauth.enabled = true;
    cfg.mcp_oauth.public_url = format!("{MCP_ORIGIN}/");
    cfg
}

fn one_row(expires_at: DateTime<Utc>) -> sea_orm::DatabaseConnection {
    MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(expires_at)]])
        .into_connection()
}

#[test]
fn only_the_v3_mcp_resource_takes_a_personal_token() {
    let cases = [
        (None, Some(Audience::Gateway)),
        (Some("/mcp/v3"), Some(Audience::McpV3)),
        (Some("/mcp"), None),
        (Some("/mcp/v3/"), None),
        (Some("/api/v3"), None),
        (Some(""), None),
    ];
    for (resource, expected) in cases {
        assert_eq!(
            Audience::parse(resource),
            expected,
            "resource: {resource:?}"
        );
    }
}

#[tokio::test]
async fn a_token_exchanged_for_the_v3_mcp_resource_carries_that_resource_s_audience_and_scope() -> R
{
    let db = one_row(now() + Duration::days(30));
    let slots = Semaphore::new(8);
    let keystore = keystore()?;
    let cfg = mcp_config();

    let response = answer_for(
        Audience::McpV3,
        &Roles::Admin,
        &db,
        &slots,
        &cfg,
        &keystore,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let jwt = jwt_of(&response)?;
    keystore.verify(&jwt, &format!("{MCP_ORIGIN}/mcp/v3"))?;
    let claims = payload(&jwt)?;
    let iat = u64::try_from(now().timestamp())?;
    assert_eq!(claims["sub"], PERSON.to_string());
    assert_eq!(claims["sub_type"], "api_token");
    assert_eq!(claims["sid"], TOKEN_ID.to_string());
    assert_eq!(claims["roles"], "admin");
    assert_eq!(claims["scope"], "mcp:author");
    assert_eq!(claims["iss"], MCP_ORIGIN);
    assert_eq!(claims["aud"], format!("{MCP_ORIGIN}/mcp/v3"));
    assert_eq!(claims["exp"], iat + cfg.mcp_oauth.access_token_ttl_seconds);
    Ok(())
}

#[tokio::test]
async fn a_v3_mcp_token_lives_no_longer_than_the_personal_token() -> R {
    let expires_at = now() + Duration::seconds(30);
    let db = one_row(expires_at);
    let slots = Semaphore::new(8);
    let keystore = keystore()?;
    let cfg = mcp_config();

    let response = answer_for(
        Audience::McpV3,
        &Roles::Admin,
        &db,
        &slots,
        &cfg,
        &keystore,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let claims = payload(&jwt_of(&response)?)?;
    assert_eq!(claims["exp"], expires_at.timestamp());
    Ok(())
}

#[tokio::test]
async fn the_v3_mcp_resource_is_unavailable_while_mcp_is_off() -> R {
    let db = one_row(now() + Duration::days(30));
    let slots = Semaphore::new(8);
    let keystore = keystore()?;

    let response = answer_for(
        Audience::McpV3,
        &Roles::Admin,
        &db,
        &slots,
        &config(),
        &keystore,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(response.headers().get("x-gateway-jwt").is_none());
    Ok(())
}

#[tokio::test]
async fn a_member_gets_no_v3_mcp_token() -> R {
    let db = one_row(now() + Duration::days(30));
    let slots = Semaphore::new(8);
    let keystore = keystore()?;

    let response = answer_for(
        Audience::McpV3,
        &Roles::Member,
        &db,
        &slots,
        &mcp_config(),
        &keystore,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

fn cache_control(response: &Response) -> &str {
    response
        .headers()
        .get(CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn jwt_of(response: &Response) -> Result<String, Box<dyn std::error::Error>> {
    let header = response
        .headers()
        .get("x-gateway-jwt")
        .ok_or("no X-Gateway-Jwt header")?
        .to_str()?;
    Ok(header
        .strip_prefix("Bearer ")
        .ok_or("X-Gateway-Jwt is not a Bearer value")?
        .to_owned())
}

fn payload(jwt: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let segment = jwt.split('.').nth(1).ok_or("not a JWT")?;
    Ok(serde_json::from_slice(&URL_SAFE_NO_PAD.decode(segment)?)?)
}

#[tokio::test]
async fn a_known_token_is_exchanged_for_a_gateway_jwt_with_the_decided_claims() -> R {
    let db = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(now() + Duration::days(30))]])
        .into_connection();
    let slots = Semaphore::new(8);
    let keystore = keystore()?;
    let cfg = AuthenticatorConfig {
        jwt_audience: "custom-audience".to_owned(),
        ..config()
    };
    let token = minted_token();

    let response = answer(&db, &slots, &cfg, &keystore, Some(&bearer(&token))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let jwt = jwt_of(&response)?;
    keystore.verify(&jwt, "custom-audience")?;
    let claims = payload(&jwt)?;
    let iat = u64::try_from(now().timestamp())?;
    assert_eq!(claims["sub"], PERSON.to_string());
    assert_eq!(claims["tenant_id"], TENANT.to_string());
    assert_eq!(claims["roles"], "sql_api");
    assert_eq!(claims["sub_type"], "api_token");
    assert_eq!(claims["sid"], TOKEN_ID.to_string());
    assert!(
        claims.get("token_label").is_none(),
        "the label left the authenticator"
    );
    assert_eq!(claims["iss"], ISSUER);
    assert_eq!(claims["aud"], "custom-audience");
    assert_eq!(claims["iat"], iat);
    assert_eq!(claims["exp"], iat + cfg.jwt_ttl_seconds);
    assert!(Uuid::parse_str(claims["jti"].as_str().unwrap_or_default()).is_ok());
    assert!(!jwt.contains(&token));
    let body = to_bytes(response.into_body(), 1024).await?;
    assert!(body.is_empty());
    Ok(())
}

#[tokio::test]
async fn the_jwt_and_its_cache_never_outlive_the_token() -> R {
    let keystore = keystore()?;
    let cfg = config();
    let ttl = Duration::seconds(i64::try_from(cfg.jwt_ttl_seconds)?);

    for (expires_in, expected, lifetime) in [
        (Duration::days(30), "max-age=30", ttl),
        (Duration::seconds(59), "no-store", Duration::seconds(59)),
        (Duration::seconds(60), "no-store", Duration::seconds(60)),
        (Duration::seconds(75), "max-age=15", Duration::seconds(75)),
    ] {
        let db = MockDatabase::new(DatabaseBackend::MySql)
            .append_query_results([[row(now() + expires_in)]])
            .into_connection();

        let response = answer(
            &db,
            &Semaphore::new(8),
            &cfg,
            &keystore,
            Some(&bearer(&minted_token())),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK, "expires in {expires_in}");
        assert_eq!(
            cache_control(&response),
            expected,
            "expires in {expires_in}"
        );
        assert_eq!(
            payload(&jwt_of(&response)?)?["exp"],
            (now() + lifetime).timestamp(),
            "expires in {expires_in}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_missing_malformed_unknown_or_expired_token_is_a_401_with_no_store() -> R {
    let keystore = keystore()?;
    let cfg = config();
    let slots = Semaphore::new(8);
    let unknown = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([Vec::<api_tokens::Model>::new()])
        .into_connection();
    let expired = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(now())]])
        .into_connection();
    let other_key = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(now() + Duration::days(1))]])
        .into_connection();
    let another_key_id = mint()?.token.expose_secret().to_owned();
    let untouched = MockDatabase::new(DatabaseBackend::MySql).into_connection();
    let minted = minted_token();
    let session_cookie_like = bearer("0123456789abcdef");
    let wrong_scheme = format!("Basic {minted}");
    let bare = minted.clone();
    let truncated = bearer(&minted[..minted.len() - 1]);

    let cases: Vec<(&str, Option<String>, &sea_orm::DatabaseConnection)> = vec![
        ("missing header", None, &untouched),
        ("not a bearer", Some(wrong_scheme), &untouched),
        ("no scheme", Some(bare), &untouched),
        ("wrong prefix", Some(session_cookie_like), &untouched),
        ("truncated", Some(truncated), &untouched),
        ("empty", Some("Bearer ".to_owned()), &untouched),
        ("unknown", Some(bearer(&minted)), &unknown),
        ("expired", Some(bearer(&minted)), &expired),
        (
            "key id of another token",
            Some(bearer(&another_key_id)),
            &other_key,
        ),
        (
            "earlier unversioned format",
            Some(bearer(&format!("iapi_{}", "a".repeat(43)))),
            &untouched,
        ),
    ];

    for (name, authorization, db) in cases {
        let response = answer(db, &slots, &cfg, &keystore, authorization.as_deref()).await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{name}");
        assert_eq!(cache_control(&response), "no-store", "{name}");
        assert!(response.headers().get("x-gateway-jwt").is_none(), "{name}");
    }
    assert!(untouched.into_transaction_log().is_empty());
    Ok(())
}

#[tokio::test]
async fn the_plain_token_never_reaches_the_query() -> R {
    let db = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(now() + Duration::days(1))]])
        .into_connection();
    let token = minted_token();

    answer(
        &db,
        &Semaphore::new(8),
        &config(),
        &keystore()?,
        Some(&bearer(&token)),
    )
    .await;

    let log = format!("{:?}", db.into_transaction_log());
    assert!(!log.contains(&token), "the plain token reached the query");
    Ok(())
}

#[tokio::test]
async fn a_known_key_id_with_a_wrong_secret_is_401() -> R {
    let db = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[row(now() + Duration::days(1))]])
        .into_connection();
    let forged = format!("iapi_v1_{}.{}", TOKEN_ID.simple(), "x".repeat(43));

    let response = answer(
        &db,
        &Semaphore::new(8),
        &config(),
        &keystore()?,
        Some(&bearer(&forged)),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_failing_database_answers_503_not_401() -> R {
    let failing = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_errors([DbErr::Custom("boom".to_owned())])
        .into_connection();

    let response = answer(
        &failing,
        &Semaphore::new(8),
        &config(),
        &keystore()?,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(response.headers().get("x-gateway-jwt").is_none());
    Ok(())
}

#[tokio::test]
async fn an_owner_without_the_admin_role_gets_401_and_a_failed_role_check_gets_503() -> R {
    let keystore = keystore()?;
    let cfg = config();

    for (roles, expected) in [
        (Roles::Member, StatusCode::UNAUTHORIZED),
        (Roles::Failing, StatusCode::SERVICE_UNAVAILABLE),
    ] {
        let db = MockDatabase::new(DatabaseBackend::MySql)
            .append_query_results([[row(now() + Duration::days(1))]])
            .into_connection();

        let response = answer_as(
            &roles,
            &db,
            &Semaphore::new(8),
            &cfg,
            &keystore,
            Some(&bearer(&minted_token())),
        )
        .await;

        assert_eq!(response.status(), expected);
        assert_eq!(cache_control(&response), "no-store");
        assert!(response.headers().get("x-gateway-jwt").is_none());
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn no_free_lookup_slot_within_two_seconds_answers_503() -> R {
    let db = MockDatabase::new(DatabaseBackend::MySql).into_connection();
    let slots = Semaphore::new(0);
    let started = tokio::time::Instant::now();

    let response = answer(
        &db,
        &slots,
        &config(),
        &keystore()?,
        Some(&bearer(&minted_token())),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(started.elapsed(), std::time::Duration::from_secs(2));
    assert!(db.into_transaction_log().is_empty());
    Ok(())
}

pub(crate) const SEEDED_LABEL: &str = "seeded-label-3192";

pub(crate) async fn exchange_outcomes() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let keystore = keystore()?;
    let cfg = config();
    let slots = Semaphore::new(8);
    let mut tokens = Vec::new();

    let mut labelled = row(now() + Duration::days(1));
    labelled.label = SEEDED_LABEL.to_owned();
    let succeeding = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([[labelled]])
        .into_connection();
    let unknown = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_results([Vec::<api_tokens::Model>::new()])
        .into_connection();
    let failing = MockDatabase::new(DatabaseBackend::MySql)
        .append_query_errors([DbErr::Custom("connection reset".to_owned())])
        .into_connection();

    for db in [&succeeding, &unknown, &failing] {
        let token = minted_token();
        answer(db, &slots, &cfg, &keystore, Some(&bearer(&token))).await;
        tokens.push(token);
    }
    Ok(tokens)
}
