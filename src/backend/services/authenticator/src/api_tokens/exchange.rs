use std::time::Duration;

use axum::body::Body;
use axum::http::StatusCode;
use axum::http::header::CACHE_CONTROL;
use axum::response::Response;
use chrono::{DateTime, Utc};
use sea_orm::DatabaseConnection;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::api::has_admin_role;
use super::{Owner, TokenHash, TokenHolder, presented_key_id, store};
use crate::api::handlers::{X_GATEWAY_JWT, build_response, cache_control_for};
use crate::config::AuthenticatorConfig;
use crate::identity::PersonResolver;
use crate::jwt::{GatewayClaims, KeyStore};

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);
const SQL_API_ROLE: &str = "sql_api";
const SUB_TYPE: &str = "api_token";

pub(crate) struct ExchangeEnv<'a> {
    pub(crate) db: &'a DatabaseConnection,
    pub(crate) slots: &'a Semaphore,
    pub(crate) keystore: &'a KeyStore,
    pub(crate) cfg: &'a AuthenticatorConfig,
    pub(crate) resolver: &'a dyn PersonResolver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unauthenticated,
    Unavailable,
}

struct Exchanged {
    jwt: String,
    exp: u64,
}

pub(crate) async fn respond(
    env: &ExchangeEnv<'_>,
    authorization: Option<&str>,
    now: DateTime<Utc>,
) -> Response {
    match exchange(env, authorization, now).await {
        Ok(exchanged) => build_response(
            StatusCode::OK,
            vec![
                (X_GATEWAY_JWT.clone(), format!("Bearer {}", exchanged.jwt)),
                (
                    CACHE_CONTROL.clone(),
                    cache_control_for(
                        exchanged.exp,
                        seconds(now),
                        env.cfg.authz_cache_max_age_seconds,
                    ),
                ),
            ],
            Body::empty(),
        ),
        Err(Refusal::Unauthenticated) => refusal(StatusCode::UNAUTHORIZED),
        Err(Refusal::Unavailable) => refusal(StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn refusal(status: StatusCode) -> Response {
    build_response(
        status,
        vec![(CACHE_CONTROL.clone(), "no-store".to_owned())],
        Body::empty(),
    )
}

async fn exchange(
    env: &ExchangeEnv<'_>,
    authorization: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Exchanged, Refusal> {
    let holder = authenticate(env.db, env.slots, env.resolver, authorization, now).await?;

    let iat = seconds(now);
    let exp = (iat + env.cfg.jwt_ttl_seconds).min(seconds(holder.expires_at));
    let claims = GatewayClaims {
        sub: holder.person_id.to_string(),
        tenant_id: holder.tenant_id,
        roles: vec![SQL_API_ROLE.to_owned()],
        sub_type: SUB_TYPE.to_owned(),
        sid: holder.token_id.to_string(),
        iss: env.cfg.gateway_issuer.clone(),
        aud: env.cfg.jwt_audience.clone(),
        scope: None,
        iat,
        exp,
        jti: Uuid::now_v7().to_string(),
    };
    let jwt = env.keystore.sign(&claims).map_err(|error| {
        tracing::warn!(error = ?error, "API token exchange refused: JWT signing failed");
        Refusal::Unavailable
    })?;

    tracing::debug!(
        person_id = %holder.person_id,
        "personal API token exchanged"
    );
    Ok(Exchanged { jwt, exp })
}

pub(crate) async fn authenticate(
    db: &DatabaseConnection,
    slots: &Semaphore,
    resolver: &dyn PersonResolver,
    authorization: Option<&str>,
    now: DateTime<Utc>,
) -> Result<TokenHolder, Refusal> {
    let token = authorization
        .and_then(bearer_token)
        .ok_or(Refusal::Unauthenticated)?;
    let key_id = presented_key_id(token).ok_or(Refusal::Unauthenticated)?;

    let deadline = tokio::time::Instant::now() + LOOKUP_TIMEOUT;
    let Ok(Ok(_slot)) = tokio::time::timeout_at(deadline, slots.acquire()).await else {
        tracing::warn!(
            timeout_ms = LOOKUP_TIMEOUT.as_millis(),
            "API token exchange refused: no lookup slot freed in time"
        );
        return Err(Refusal::Unavailable);
    };

    let stored = match tokio::time::timeout_at(deadline, store::holder(db, key_id, now)).await {
        Ok(Ok(Some(stored))) => stored,
        Ok(Ok(None)) => return Err(Refusal::Unauthenticated),
        Ok(Err(error)) => {
            tracing::warn!(%error, "API token exchange refused: MariaDB lookup failed");
            return Err(Refusal::Unavailable);
        }
        Err(_) => {
            tracing::warn!(
                timeout_ms = LOOKUP_TIMEOUT.as_millis(),
                "API token exchange refused: MariaDB lookup passed its time bound"
            );
            return Err(Refusal::Unavailable);
        }
    };

    if !secret_matches(token, key_id, &stored.hash, deadline).await? {
        tracing::warn!(%key_id, "API token exchange refused: the secret does not match the stored hash");
        return Err(Refusal::Unauthenticated);
    }
    let holder = stored.holder;

    require_admin_owner(resolver, &holder, deadline).await?;
    Ok(holder)
}

async fn secret_matches(
    token: &str,
    key_id: Uuid,
    stored: &[u8],
    deadline: tokio::time::Instant,
) -> Result<bool, Refusal> {
    let presented = SecretString::from(token.to_owned());
    let derive =
        tokio::task::spawn_blocking(move || TokenHash::derive(key_id, presented.expose_secret()));
    match tokio::time::timeout_at(deadline, derive).await {
        Ok(Ok(hash)) => Ok(hash.matches(stored)),
        Ok(Err(error)) => {
            tracing::error!(%error, "API token exchange refused: the hash task stopped");
            Err(Refusal::Unavailable)
        }
        Err(_) => {
            tracing::warn!(
                timeout_ms = LOOKUP_TIMEOUT.as_millis(),
                "API token exchange refused: the hash passed its time bound"
            );
            Err(Refusal::Unavailable)
        }
    }
}

async fn require_admin_owner(
    resolver: &dyn PersonResolver,
    holder: &TokenHolder,
    deadline: tokio::time::Instant,
) -> Result<(), Refusal> {
    let owner = Owner {
        tenant_id: holder.tenant_id,
        person_id: holder.person_id,
    };
    let check = has_admin_role(resolver, owner);
    match tokio::time::timeout_at(deadline, check).await {
        Ok(Ok(true)) => Ok(()),
        Ok(Ok(false)) => {
            tracing::info!(
                token_id = %holder.token_id,
                person_id = %holder.person_id,
                "API token exchange refused: the owner has no admin role in the tenant"
            );
            Err(Refusal::Unauthenticated)
        }
        Ok(Err(error)) => {
            tracing::warn!(%error, "API token exchange refused: the admin role check failed");
            Err(Refusal::Unavailable)
        }
        Err(_) => {
            tracing::warn!(
                timeout_ms = LOOKUP_TIMEOUT.as_millis(),
                "API token exchange refused: the admin role check passed its time bound"
            );
            Err(Refusal::Unavailable)
        }
    }
}

fn bearer_token(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

fn seconds(at: DateTime<Utc>) -> u64 {
    u64::try_from(at.timestamp()).unwrap_or(0)
}
