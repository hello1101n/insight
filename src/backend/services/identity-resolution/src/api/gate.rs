use std::sync::Arc;

use axum::extract::{Extension, Request};
use axum::middleware::Next;
use axum::response::Response;
use sea_orm::DatabaseConnection;
use toolkit_canonical_errors::CanonicalError;
use toolkit_security::SecurityContext;
use uuid::Uuid;

use super::AppState;
use crate::api::error::AccessError;
use crate::infra::db::roles_repo;

pub(crate) fn require_caller(ctx: &SecurityContext) -> Result<Uuid, CanonicalError> {
    let caller = ctx.subject_id();
    if caller.is_nil() {
        return Err(CanonicalError::unauthenticated()
            .with_reason("caller not identified: the gateway JWT carries no person subject")
            .create());
    }
    if ctx.subject_tenant_id().is_nil() {
        return Err(AccessError::failed_precondition()
            .with_precondition_violation(
                "tenant",
                "tenant not resolved from the gateway JWT",
                "tenant_unresolved",
            )
            .create());
    }
    Ok(caller)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Operator(Uuid);

impl Operator {
    pub(crate) fn person_id(self) -> Uuid {
        self.0
    }
}

pub(crate) async fn require_admin(
    Extension(state): Extension<Arc<AppState>>,
    Extension(ctx): Extension<SecurityContext>,
    mut request: Request,
    next: Next,
) -> Result<Response, CanonicalError> {
    let caller = require_caller(&ctx)?;
    if !holds_admin(&state.db, &ctx, caller).await? {
        tracing::warn!(
            caller = %caller,
            tenant = %ctx.subject_tenant_id(),
            "admin gate denied: caller has no active admin role"
        );
        return Err(AccessError::permission_denied()
            .with_reason("admin role required for this operation")
            .create());
    }

    request.extensions_mut().insert(Operator(caller));
    Ok(next.run(request).await)
}

pub(crate) fn require_service(ctx: &SecurityContext) -> Result<(), CanonicalError> {
    if ctx.subject_type() != Some("service") {
        return Err(AccessError::permission_denied()
            .with_reason("this endpoint is restricted to service principals (sub_type=service)")
            .create());
    }
    Ok(())
}

pub(crate) fn require_tenant_service(ctx: &SecurityContext) -> Result<(), CanonicalError> {
    require_service(ctx)?;
    if ctx.subject_tenant_id().is_nil() {
        return Err(AccessError::failed_precondition()
            .with_precondition_violation(
                "tenant_id",
                "this lookup needs the tenant of the caller's token",
                "tenant_unresolved",
            )
            .create());
    }
    Ok(())
}

pub(crate) fn sees_job_title_claims(ctx: &SecurityContext, services: &[String]) -> bool {
    ctx.subject_type() == Some("service")
        && services
            .iter()
            .any(|name| service_subject(name) == ctx.subject_id())
}

fn service_subject(name: &str) -> Uuid {
    // INVARIANT: the authenticator sets a service token subject to the UUID v5
    // of `service:{name}`.
    Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("service:{name}").as_bytes())
}

pub(crate) async fn holds_admin(
    db: &DatabaseConnection,
    ctx: &SecurityContext,
    caller: Uuid,
) -> Result<bool, CanonicalError> {
    roles_repo::has_active_role(db, ctx, caller, roles_repo::ADMIN_ROLE_ID)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "admin role check failed");
            CanonicalError::internal("failed to verify caller permissions").create()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(subject_type: &str) -> anyhow::Result<SecurityContext> {
        ctx_in(subject_type, Uuid::from_u128(2))
    }

    fn ctx_in(subject_type: &str, tenant: Uuid) -> anyhow::Result<SecurityContext> {
        SecurityContext::builder()
            .subject_id(Uuid::from_u128(1))
            .subject_type(subject_type)
            .subject_tenant_id(tenant)
            .build()
            .map_err(|e| anyhow::anyhow!("build security context: {e:?}"))
    }

    #[test]
    fn a_caller_without_a_tenant_is_refused_as_unresolved() -> anyhow::Result<()> {
        assert!(
            require_caller(&ctx_in("user", Uuid::from_u128(2))?).is_ok(),
            "a caller under a named tenant must be admitted"
        );

        let Err(refusal) = require_caller(&ctx_in("user", Uuid::nil())?) else {
            anyhow::bail!("a caller without a tenant was admitted");
        };
        let problem =
            serde_json::to_string(&toolkit_canonical_errors::problem::Problem::from(refusal))?;
        assert!(problem.contains("tenant_unresolved"), "{problem}");
        Ok(())
    }

    #[test]
    fn require_service_allows_only_service_principals() -> anyhow::Result<()> {
        assert!(require_service(&ctx("service")?).is_ok(), "service allowed");
        assert!(require_service(&ctx("user")?).is_err(), "user rejected");
        Ok(())
    }

    #[test]
    fn only_a_configured_service_receives_job_title_claims() -> anyhow::Result<()> {
        let services = vec!["insight-v3".to_owned()];
        let scoring = service_ctx(Uuid::parse_str("6d488bc7-e03b-599f-83c4-9ff8ede0a3da")?)?;
        let other = service_ctx(Uuid::from_u128(9))?;
        let user = ctx("user")?;

        assert!(sees_job_title_claims(&scoring, &services));
        assert!(!sees_job_title_claims(&other, &services));
        assert!(!sees_job_title_claims(&user, &services));
        Ok(())
    }

    #[test]
    fn a_renamed_service_receives_job_title_claims_from_config() -> anyhow::Result<()> {
        let renamed = vec!["insight-scoring".to_owned()];
        let old = service_ctx(Uuid::parse_str("6d488bc7-e03b-599f-83c4-9ff8ede0a3da")?)?;
        let new = service_ctx(Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            b"service:insight-scoring",
        ))?;

        assert!(!sees_job_title_claims(&old, &renamed));
        assert!(sees_job_title_claims(&new, &renamed));
        Ok(())
    }

    fn service_ctx(subject: Uuid) -> anyhow::Result<SecurityContext> {
        SecurityContext::builder()
            .subject_id(subject)
            .subject_type("service")
            .subject_tenant_id(Uuid::from_u128(2))
            .build()
            .map_err(|error| anyhow::anyhow!("build security context: {error:?}"))
    }

    #[test]
    fn a_service_lookup_needs_a_service_token_with_a_tenant() -> anyhow::Result<()> {
        let tenant = Uuid::from_u128(9);

        assert!(require_tenant_service(&ctx_in("service", tenant)?).is_ok());
        assert!(
            require_tenant_service(&ctx_in("service", Uuid::nil())?).is_err(),
            "a service token without a tenant must not reach a lookup"
        );
        assert!(
            require_tenant_service(&ctx_in("user", tenant)?).is_err(),
            "a user token must not reach a service lookup"
        );
        Ok(())
    }
}
