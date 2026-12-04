use std::sync::Arc;

use anyhow::Context as _;
use uuid::Uuid;

use crate::api::AppState;
use crate::audit::AuditEmitter;
use crate::config::AuthenticatorConfig;
use crate::session::{NewSession, SessionManager, SessionRecord};

pub(crate) async fn state(cfg: AuthenticatorConfig) -> anyhow::Result<Arc<AppState>> {
    let url = std::env::var("E2E_REDIS_URL").context("E2E_REDIS_URL must point at a Redis")?;
    AppState::for_test(
        &url,
        "http://127.0.0.1:9",
        cfg,
        AuditEmitter::disabled(),
        None,
    )
    .await
    .map_err(|error| anyhow::anyhow!("{error}"))
}

pub(crate) async fn seed_session(
    sessions: &SessionManager,
    tenant_id: Uuid,
    person_id: Uuid,
    issuer: &str,
    idp_sub: &str,
) -> anyhow::Result<String> {
    let now = u64::try_from(chrono::Utc::now().timestamp())?;
    let session_id = Uuid::now_v7().to_string();
    let token = Uuid::now_v7().to_string();
    sessions
        .create_session(&NewSession {
            session_id: session_id.clone(),
            token: token.clone(),
            record: SessionRecord {
                person_id: person_id.to_string(),
                email: String::new(),
                tenant_id: tenant_id.to_string(),
                roles: vec![],
                idp_iss: issuer.to_owned(),
                idp_sub: idp_sub.to_owned(),
                idp_sid: None,
                id_token: String::new(),
                idp_refresh_token: None,
                idp_access_expires_at: None,
                created_at: now,
                expires_at: now + 600,
                absolute_expires_at: now + 600,
                user_agent: String::new(),
                ip: String::new(),
                csrf_token: String::new(),
                current_token: token,
                impersonator_person_id: String::new(),
                impersonator_email: String::new(),
            },
            jwt: String::new(),
            jwt_reissue_after_seconds: 60,
            refresh_due_at: None,
        })
        .await?;
    Ok(session_id)
}
