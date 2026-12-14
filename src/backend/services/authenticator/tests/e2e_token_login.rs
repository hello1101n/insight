#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use sea_orm::{ConnectionTrait as _, Database, DbBackend, Statement};
use uuid::Uuid;

const COOKIE: &str = "__Host-sid";
const PATH: &str = "/auth/token-login";
const HOST_A: &str = "tenant-a.example";
const HOST_B: &str = "tenant-b.example";
// INVARIANT: the release binary hashes with this many rounds (api_tokens::HASH_ROUNDS).
const HASH_ROUNDS: u32 = 100_000;

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

fn tenant_a() -> Uuid {
    env("E2E_TENANT_A", "00000000-df51-5b42-9538-d2b56b7ee953")
        .parse()
        .unwrap()
}

fn tenant_b() -> Uuid {
    env("E2E_TENANT_B", "00000000-0000-4000-8000-00000000000b")
        .parse()
        .unwrap()
}

fn cookie_from(resp: &reqwest::Response) -> Option<String> {
    for hv in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        let raw = hv.to_str().ok()?;
        for part in raw.split(';') {
            if let Some(v) = part.trim().strip_prefix(&format!("{COOKIE}="))
                && !v.is_empty()
            {
                return Some(v.to_owned());
            }
        }
    }
    None
}

struct Token {
    person_id: Uuid,
    value: String,
}

async fn store_token(tenant_id: Uuid, expires_at: DateTime<Utc>) -> Token {
    let token_id = Uuid::now_v7();
    let person_id = Uuid::now_v7();
    let secret = URL_SAFE_NO_PAD.encode(Uuid::now_v7().as_bytes().repeat(2));
    let value = format!("iapi_v1_{}.{}", token_id.simple(), &secret[..43]);
    let mut hash = [0_u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(
        value.as_bytes(),
        token_id.as_bytes(),
        HASH_ROUNDS,
        &mut hash,
    );

    let db = Database::connect(env(
        "DATABASE_URL",
        "mysql://root@127.0.0.1:3399/authenticator",
    ))
    .await
    .unwrap();
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::MySql,
        "INSERT INTO api_tokens \
         (id, insight_tenant_id, token_hash, person_id, label, hint, created_by, created_at, expires_at) \
         VALUES (?, ?, ?, ?, 'e2e', 'iapi_v1_e2e', ?, ?, ?)",
        [
            token_id.as_bytes().to_vec().into(),
            tenant_id.as_bytes().to_vec().into(),
            hash.to_vec().into(),
            person_id.as_bytes().to_vec().into(),
            person_id.as_bytes().to_vec().into(),
            (Utc::now() - Duration::days(1)).into(),
            expires_at.into(),
        ],
    ))
    .await
    .unwrap();
    Token { person_id, value }
}

async fn active_token(tenant_id: Uuid) -> Token {
    store_token(tenant_id, Utc::now() + Duration::days(1)).await
}

async fn set_roles(person_id: Uuid, roles: &str) {
    let identity = env("IDENTITY_BASE", "http://localhost:8092");
    let resp = reqwest::Client::new()
        .post(format!(
            "{identity}/__test/roles?person_id={person_id}&roles={roles}"
        ))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "the identity stub sets roles");
}

async fn token_login(
    auth_base: &str,
    host: &str,
    authorization: Option<&str>,
) -> reqwest::Response {
    let mut request = common::client()
        .post(format!("{auth_base}{PATH}"))
        .header("Host", host);
    if let Some(authorization) = authorization {
        request = request.header("Authorization", authorization);
    }
    request.send().await.unwrap()
}

#[tokio::test]
#[ignore = "requires the e2e stack (run-e2e.sh)"]
async fn token_login_does_not_exist_while_the_flag_is_off() {
    let flag_off = env("AUTH_FLAT_BASE", "http://localhost:8083");
    let token = active_token(tenant_a()).await;

    let resp = token_login(&flag_off, HOST_A, Some(&format!("Bearer {}", token.value))).await;

    assert_eq!(
        resp.status(),
        404,
        "the route must not exist with the flag off"
    );
    assert!(cookie_from(&resp).is_none());
}

#[tokio::test]
#[ignore = "requires the e2e stack (run-e2e.sh)"]
async fn a_missing_wrong_expired_or_non_admin_token_gets_401() {
    let auth_base = env("AUTH_BASE", "http://localhost:8087");
    let wrong_secret = {
        let token = active_token(tenant_a()).await;
        let (key, _) = token.value.split_once('.').unwrap();
        format!("Bearer {key}.{}", "A".repeat(43))
    };
    let expired = store_token(tenant_a(), Utc::now() - Duration::minutes(1)).await;
    let member = active_token(tenant_a()).await;
    set_roles(member.person_id, "user").await;

    let cases = [
        ("no header", None),
        ("not a bearer", Some("Basic dXNlcjpwYXNz".to_owned())),
        ("not a token", Some("Bearer not-a-token".to_owned())),
        ("wrong secret", Some(wrong_secret)),
        ("expired", Some(format!("Bearer {}", expired.value))),
        (
            "owner is no admin",
            Some(format!("Bearer {}", member.value)),
        ),
    ];
    for (case, authorization) in cases {
        let resp = token_login(&auth_base, HOST_A, authorization.as_deref()).await;
        assert_eq!(
            resp.status(),
            401,
            "case {case}: refused as unauthenticated"
        );
        assert!(
            cookie_from(&resp).is_none(),
            "case {case}: no session cookie"
        );
    }
}

#[tokio::test]
#[ignore = "requires the e2e stack (run-e2e.sh)"]
async fn a_token_of_one_tenant_gets_no_session_on_the_host_of_another() {
    let auth_base = env("AUTH_BASE", "http://localhost:8087");
    let of_a = active_token(tenant_a()).await;
    let of_b = active_token(tenant_b()).await;

    let cases = [
        ("token of A on host B", HOST_B, &of_a),
        ("token of B on host A", HOST_A, &of_b),
        ("token of A on an unknown host", "elsewhere.example", &of_a),
    ];
    for (case, host, token) in cases {
        let bearer = format!("Bearer {}", token.value);
        let resp = token_login(&auth_base, host, Some(&bearer)).await;
        assert_eq!(resp.status(), 403, "case {case}: refused");
        assert!(
            cookie_from(&resp).is_none(),
            "case {case}: no session cookie"
        );
    }
}

#[tokio::test]
#[ignore = "requires the e2e stack (run-e2e.sh)"]
async fn an_admin_token_signs_in_on_the_host_of_its_tenant() {
    let auth_base = env("AUTH_BASE", "http://localhost:8087");
    let token = active_token(tenant_b()).await;
    let http = common::client();

    let resp = token_login(&auth_base, HOST_B, Some(&format!("Bearer {}", token.value))).await;
    assert_eq!(resp.status(), 204);
    let sid = cookie_from(&resp).expect("the sign-in sets the session cookie");

    let me: serde_json::Value = http
        .get(format!("{auth_base}/auth/me"))
        .header("Host", HOST_B)
        .header("Cookie", format!("{COOKIE}={sid}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["user"], token.person_id.to_string());
    assert_eq!(me["tenant_id"], tenant_b().to_string());
    assert!(
        me["roles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|role| role == "admin"),
        "the session carries the roles from identity: {me}"
    );

    let logout: serde_json::Value = http
        .post(format!("{auth_base}/auth/logout"))
        .header("Host", HOST_B)
        .header("Cookie", format!("{COOKIE}={sid}"))
        .header("X-CSRF-Token", me["csrf_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        logout["rp_logout_url"].is_null(),
        "a session with no IdP data has no RP logout: {logout}"
    );
}
