use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use axum_extra::extract::cookie::CookieJar;
use toolkit_security::crypto::{constant_time_eq, hash::Sha256};

use crate::api::AppState;
use crate::api::error::SessionError;
use crate::cookie;
use crate::session::SessionRecord;

const EXEMPT_PATHS: &[&str] = &[
    "/auth/oidc/back-channel-logout",
    "/auth/oauth/register",
    "/auth/oauth/token",
    "/auth/oauth/revoke",
];

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Pass,
    Forbidden(&'static str),
}

fn verdict(
    header_token: Option<&str>,
    session_token: &str,
    origin: Option<&str>,
    allowlist: &[String],
) -> Verdict {
    if let Some(presented) = header_token {
        if tokens_match(presented, session_token) {
            return Verdict::Pass;
        }
        return Verdict::Forbidden("csrf_token_mismatch");
    }
    if let Some(origin) = origin
        && allowlist.iter().any(|allowed| allowed == origin)
    {
        return Verdict::Pass;
    }
    Verdict::Forbidden("csrf_token_required")
}

fn tokens_match(presented: &str, expected: &str) -> bool {
    let presented_digest = Sha256::digest(presented.as_bytes());
    let expected_digest = Sha256::digest(expected.as_bytes());
    constant_time_eq(&presented_digest, &expected_digest) && !expected.is_empty()
}

#[expect(
    clippy::result_large_err,
    reason = "the Err is the ready 503 response, not an error type to box"
)]
async fn session_to_protect(
    state: &AppState,
    jar: &CookieJar,
) -> Result<Option<SessionRecord>, Response> {
    let Some(token) = cookie::read(jar) else {
        return Ok(None);
    };
    match state.sessions.resolve_by_token(&token).await {
        Ok(resolved) => Ok(resolved.map(|(_, record)| record)),
        Err(e) => {
            tracing::warn!(error = %e, "csrf: session store unavailable");
            Err(
                toolkit_canonical_errors::CanonicalError::service_unavailable()
                    .with_detail("session store unavailable")
                    .create()
                    .into_response(),
            )
        }
    }
}

pub async fn middleware(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method();
    let path = request.uri().path();
    let state_changing = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if !state_changing || !path.starts_with("/auth/") || EXEMPT_PATHS.contains(&path) {
        return next.run(request).await;
    }

    let record = match session_to_protect(&state, &jar).await {
        Ok(Some(record)) => record,
        Ok(None) => return next.run(request).await,
        Err(unavailable) => return unavailable,
    };

    let header_token = request
        .headers()
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok());
    let origin = request
        .headers()
        .get("origin")
        .and_then(|v| v.to_str().ok());

    match verdict(
        header_token,
        &record.csrf_token,
        origin,
        &state.cfg.csrf_origins,
    ) {
        Verdict::Pass => next.run(request).await,
        Verdict::Forbidden(reason) => {
            tracing::warn!(
                target: "audit",
                event = "csrf_rejected",
                person_id = %record.person_id,
                %path,
                reason,
                "state-changing /auth/* request failed CSRF verification"
            );
            SessionError::permission_denied()
                .with_reason(reason)
                .create()
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION_TOKEN: &str = "csrf-abc-123";

    #[test]
    fn matching_header_token_passes() {
        assert_eq!(
            verdict(Some(SESSION_TOKEN), SESSION_TOKEN, None, &[]),
            Verdict::Pass
        );
    }

    #[test]
    fn mismatched_header_token_is_forbidden_even_with_allowed_origin() {
        let allow = vec!["https://app.example".to_owned()];
        assert_eq!(
            verdict(
                Some("wrong"),
                SESSION_TOKEN,
                Some("https://app.example"),
                &allow
            ),
            Verdict::Forbidden("csrf_token_mismatch")
        );
    }

    #[test]
    fn origin_allowlist_is_the_fallback() {
        let allow = vec!["https://app.example".to_owned()];
        assert_eq!(
            verdict(None, SESSION_TOKEN, Some("https://app.example"), &allow),
            Verdict::Pass
        );
        assert_eq!(
            verdict(None, SESSION_TOKEN, Some("https://evil.example"), &allow),
            Verdict::Forbidden("csrf_token_required")
        );
    }

    #[test]
    fn empty_allowlist_fails_closed() {
        assert_eq!(
            verdict(None, SESSION_TOKEN, Some("https://app.example"), &[]),
            Verdict::Forbidden("csrf_token_required")
        );
        assert_eq!(
            verdict(None, SESSION_TOKEN, None, &[]),
            Verdict::Forbidden("csrf_token_required")
        );
    }

    #[test]
    fn empty_session_token_never_matches() {
        assert_eq!(
            verdict(Some(""), "", None, &[]),
            Verdict::Forbidden("csrf_token_mismatch")
        );
    }
}
