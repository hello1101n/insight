use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use chrono::{DateTime, SecondsFormat, SubsecRound as _, Utc};
use sea_orm::{DatabaseConnection, DbErr};
use secrecy::ExposeSecret as _;
use serde::{Deserialize, Serialize};
use toolkit_canonical_errors::{CanonicalError, Http};
use toolkit_security::SecurityContext;
use toolkit_security::crypto::CryptoError;
use uuid::Uuid;

use super::entity::api_tokens;
use super::store::{self, Inserted, NewToken, PAGE_LIMIT_MAX, Page, Revoked};
use super::{Owner, PageCursor, RevokeReason, TokenLabel, TokenLifetime, TokenStatus, mint};
use crate::api::AppState;
use crate::api::error::ApiTokenError;
use crate::api::handlers::correlation_id;
use crate::audit::{AuditAction, AuditEvent, AuditOutcome};

const ADMIN_ROLE: &str = "admin";

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ApiTokenRequest {
    pub label: String,
    #[schema(minimum = 1, maximum = 365)]
    pub lifetime_days: i64,
}
impl toolkit::api::api_dto::RequestApiDto for ApiTokenRequest {}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeApiTokenRequest {
    pub reason: RevokeReason,
}
impl toolkit::api::api_dto::RequestApiDto for RevokeApiTokenRequest {}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    include_inactive: Option<bool>,
    cursor: Option<String>,
    limit: Option<u64>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct CreatedApiToken {
    pub token_id: String,
    /// Shown in this response only; the service keeps its hash.
    pub token: String,
    pub label: String,
    pub hint: String,
    pub created_at: String,
    pub expires_at: String,
}
impl toolkit::api::api_dto::ResponseApiDto for CreatedApiToken {}

impl std::fmt::Debug for CreatedApiToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CreatedApiToken")
            .field("token_id", &self.token_id)
            .field("label", &self.label)
            .field("hint", &self.hint)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ApiTokenEntry {
    pub token_id: String,
    pub label: String,
    pub hint: String,
    pub status: TokenStatus,
    pub created_at: String,
    pub expires_at: String,
    pub revoked_at: Option<String>,
    pub revoke_reason: Option<RevokeReason>,
}
impl toolkit::api::api_dto::ResponseApiDto for ApiTokenEntry {}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ApiTokenListResponse {
    pub items: Vec<ApiTokenEntry>,
    pub next_cursor: Option<String>,
}
impl toolkit::api::api_dto::ResponseApiDto for ApiTokenListResponse {}

pub async fn list_api_tokens(
    Extension(state): Extension<Arc<AppState>>,
    Extension(ctx): Extension<SecurityContext>,
    Query(query): Query<ListQuery>,
) -> Result<impl IntoResponse, CanonicalError> {
    let db = authorize(&state, &ctx).await?;
    let now = Utc::now();
    let page = page_of(&query, now)?;

    let (rows, next) = store::list(db, owner(&ctx), page)
        .await
        .map_err(|error| store_failed("list", &error))?;

    Ok(Json(ApiTokenListResponse {
        items: rows.into_iter().map(|row| entry(row, now)).collect(),
        next_cursor: next.map(PageCursor::encode),
    }))
}

pub async fn get_api_token(
    Extension(state): Extension<Arc<AppState>>,
    Extension(ctx): Extension<SecurityContext>,
    Path(token_id): Path<Uuid>,
) -> Result<impl IntoResponse, CanonicalError> {
    let db = authorize(&state, &ctx).await?;

    let row = store::get(db, owner(&ctx), token_id)
        .await
        .map_err(|error| store_failed("get", &error))?
        .ok_or_else(|| not_found(token_id))?;

    Ok(Json(entry(row, Utc::now())))
}

pub async fn create_api_token(
    Extension(state): Extension<Arc<AppState>>,
    Extension(ctx): Extension<SecurityContext>,
    headers: HeaderMap,
    Json(req): Json<ApiTokenRequest>,
) -> Result<impl IntoResponse, CanonicalError> {
    let db = authorize(&state, &ctx).await?;
    let label = TokenLabel::parse(&req.label)
        .map_err(|rejected| violation("label", &rejected.to_string()))?;
    let lifetime = TokenLifetime::parse(req.lifetime_days)
        .map_err(|rejected| violation("lifetime_days", &rejected.to_string()))?;

    let minted = mint().map_err(mint_failed)?;
    let created_at = Utc::now().trunc_subsecs(0);
    let expires_at = lifetime.expiry_from(created_at);
    let new = NewToken {
        token_id: minted.token_id,
        owner: owner(&ctx),
        label: &label,
        hint: &minted.hint,
        hash: &minted.hash,
        created_at,
        expires_at,
    };

    match store::insert(db, new)
        .await
        .map_err(|error| store_failed("create", &error))?
    {
        Inserted::Created => {}
        Inserted::LabelInUse => return Err(label_in_use()),
    }
    record(
        &state,
        &ctx,
        &headers,
        AuditAction::ApiTokenCreated,
        minted.token_id,
        serde_json::json!({}),
    );

    Ok((
        StatusCode::CREATED,
        Json(CreatedApiToken {
            token_id: minted.token_id.to_string(),
            token: minted.token.expose_secret().to_owned(),
            label: label.as_str().to_owned(),
            hint: minted.hint,
            created_at: timestamp(created_at),
            expires_at: timestamp(expires_at),
        }),
    ))
}

pub async fn revoke_api_token(
    Extension(state): Extension<Arc<AppState>>,
    Extension(ctx): Extension<SecurityContext>,
    headers: HeaderMap,
    Path(token_id): Path<Uuid>,
    Json(req): Json<RevokeApiTokenRequest>,
) -> Result<impl IntoResponse, CanonicalError> {
    let db = authorize(&state, &ctx).await?;
    let now = Utc::now().trunc_subsecs(0);

    let revoked = store::revoke(db, owner(&ctx), token_id, req.reason, now)
        .await
        .map_err(|error| store_failed("revoke", &error))?;
    let row = match revoked {
        Revoked::Done(row) => *row,
        Revoked::NotFound => return Err(not_found(token_id)),
        Revoked::NotActive => return Err(not_active(token_id)),
    };
    let details = serde_json::json!({ "reason": req.reason.as_str() });
    record(
        &state,
        &ctx,
        &headers,
        AuditAction::ApiTokenRevoked,
        token_id,
        details,
    );

    Ok(Json(entry(row, now)))
}

fn owner(ctx: &SecurityContext) -> Owner {
    Owner {
        tenant_id: ctx.subject_tenant_id(),
        person_id: ctx.subject_id(),
    }
}

fn page_of(query: &ListQuery, now: DateTime<Utc>) -> Result<Page, CanonicalError> {
    let limit = query.limit.unwrap_or(PAGE_LIMIT_MAX);
    if !(1..=PAGE_LIMIT_MAX).contains(&limit) {
        return Err(violation(
            "limit",
            &format!("limit must be from 1 to {PAGE_LIMIT_MAX}"),
        ));
    }
    let after = match query.cursor.as_deref() {
        None => None,
        Some(raw) => Some(
            PageCursor::decode(raw).ok_or_else(|| violation("cursor", "cursor is not valid"))?,
        ),
    };
    Ok(Page {
        include_inactive: query.include_inactive.unwrap_or(false),
        after,
        limit,
        now,
    })
}

fn record(
    state: &AppState,
    ctx: &SecurityContext,
    headers: &HeaderMap,
    action: AuditAction,
    token_id: Uuid,
    details: serde_json::Value,
) {
    tracing::info!(
        target: "audit",
        event = action.as_str(),
        %token_id,
        person_id = %ctx.subject_id(),
        "personal API token changed"
    );
    state
        .audit
        .emit(token_audit(action, ctx, token_id, details, headers));
}

fn token_audit(
    action: AuditAction,
    ctx: &SecurityContext,
    token_id: Uuid,
    details: serde_json::Value,
    headers: &HeaderMap,
) -> AuditEvent {
    AuditEvent {
        action,
        outcome: AuditOutcome::Success,
        tenant_id: ctx.subject_tenant_id().to_string(),
        actor_person_id: ctx.subject_id().to_string(),
        actor_ip: String::new(),
        actor_user_agent: String::new(),
        correlation_id: correlation_id(headers),
        resource_type: "api_token",
        resource_id: token_id.to_string(),
        details,
    }
}

async fn authorize<'a>(
    state: &'a AppState,
    ctx: &SecurityContext,
) -> Result<&'a DatabaseConnection, CanonicalError> {
    if !is_admin(state, ctx.subject_id(), ctx.subject_tenant_id()).await {
        return Err(ApiTokenError::permission_denied()
            .with_reason("admin_role_required")
            .create());
    }

    state.api_tokens_db.as_ref().ok_or_else(|| {
        CanonicalError::service_unavailable()
            .with_detail("personal API tokens are not configured")
            .create()
    })
}

async fn is_admin(state: &AppState, person_id: Uuid, tenant_id: Uuid) -> bool {
    match has_admin_role(state.resolver.as_ref(), person_id, tenant_id).await {
        Ok(admin) => admin,
        Err(error) => {
            tracing::warn!(error = %error, "admin role check for an API token request failed. The request is refused.");
            false
        }
    }
}

pub(crate) async fn has_admin_role(
    resolver: &dyn crate::identity::PersonResolver,
    person_id: Uuid,
    tenant_id: Uuid,
) -> anyhow::Result<bool> {
    let roles = resolver
        .active_roles(&person_id.to_string(), &tenant_id.to_string())
        .await?;
    Ok(roles.iter().any(|role| role == ADMIN_ROLE))
}

fn entry(row: api_tokens::Model, now: DateTime<Utc>) -> ApiTokenEntry {
    ApiTokenEntry {
        token_id: row.id.to_string(),
        status: TokenStatus::of(row.revoked_at, row.expires_at, now),
        label: row.label,
        hint: row.hint,
        created_at: timestamp(row.created_at),
        expires_at: timestamp(row.expires_at),
        revoked_at: row.revoked_at.map(timestamp),
        revoke_reason: row.revoke_reason.as_deref().and_then(RevokeReason::parse),
    }
}

fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn violation(field: &str, description: &str) -> CanonicalError {
    ApiTokenError::invalid_argument()
        .with_field_violation(field, description, "INVALID")
        .create()
}

fn not_found(token_id: Uuid) -> CanonicalError {
    ApiTokenError::not_found("token not found")
        .with_resource(token_id.to_string())
        .create()
}

fn label_in_use() -> CanonicalError {
    ApiTokenError::already_exists("an active token with this label exists")
        .with_resource("label".to_owned())
        .create()
}

fn not_active(token_id: Uuid) -> CanonicalError {
    ApiTokenError::failed_precondition()
        .with_precondition_violation(
            "token",
            format!("token {token_id} is not active"),
            "TOKEN_NOT_ACTIVE",
        )
        .with_override(Http::status_code(409))
        .create()
}

fn mint_failed(error: CryptoError) -> CanonicalError {
    tracing::error!(
        error = %error,
        "API token mint read from the crypto RNG failed. The request returns 500."
    );
    CanonicalError::internal("failed to create the token").create()
}

fn store_failed(operation: &str, error: &DbErr) -> CanonicalError {
    tracing::error!(
        error = %error,
        operation,
        "personal API token query in MariaDB failed. The request returns 500."
    );
    CanonicalError::internal("personal API token store failed").create()
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue};
    use serde_json::json;
    use toolkit_security::SecurityContext;
    use uuid::Uuid;

    use super::{AuditAction, AuditOutcome, CreatedApiToken, token_audit};

    #[test]
    fn a_token_audit_event_names_the_token_the_owner_and_the_tenant()
    -> Result<(), Box<dyn std::error::Error>> {
        let (tenant, admin, token_id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let ctx = SecurityContext::builder()
            .subject_id(admin)
            .subject_type("user")
            .subject_tenant_id(tenant)
            .build()?;
        let mut headers = HeaderMap::new();
        headers.insert("x-correlation-id", HeaderValue::from_static("corr-7"));

        let details = json!({ "reason": "superseded" });
        let event = token_audit(
            AuditAction::ApiTokenRevoked,
            &ctx,
            token_id,
            details.clone(),
            &headers,
        );

        assert_eq!(event.action, AuditAction::ApiTokenRevoked);
        assert_eq!(event.outcome, AuditOutcome::Success);
        assert_eq!(event.tenant_id, tenant.to_string());
        assert_eq!(event.actor_person_id, admin.to_string());
        assert_eq!(event.correlation_id, "corr-7");
        assert_eq!(event.resource_type, "api_token");
        assert_eq!(event.resource_id, token_id.to_string());
        assert_eq!(event.details, details);
        Ok(())
    }

    #[test]
    fn a_created_token_never_prints_its_secret() {
        let created = CreatedApiToken {
            token_id: "t-1".to_owned(),
            token: "iapi_synthetic-token-never-printed".to_owned(),
            label: "laptop".to_owned(),
            hint: "iapi_v1_...nted".to_owned(),
            created_at: "2026-11-12T10:00:00Z".to_owned(),
            expires_at: "2027-11-12T10:00:00Z".to_owned(),
        };

        let printed = format!("{created:?}");

        assert!(!printed.contains("never-printed"), "leaked: {printed}");
        assert!(printed.contains("laptop"), "lost the label: {printed}");
    }
}
