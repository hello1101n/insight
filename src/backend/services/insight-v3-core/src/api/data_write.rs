use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use toolkit_canonical_errors::CanonicalError;

const PERSONAL_TOKEN_SUBJECT: &str = "api_token";
const DATA_WRITE_SCOPE: &str = "v3:data-write";

#[derive(Debug, Deserialize)]
struct BearerClaims {
    sub_type: String,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DataWrite {
    Granted,
    Withheld,
}

// SAFETY: reads the bearer's claims without its signature. Call it only after identity
// accepted this same bearer, so the claims are the ones the gateway signed.
pub(crate) fn data_write(headers: &HeaderMap) -> DataWrite {
    let Some(claims) = bearer_claims(headers) else {
        return DataWrite::Withheld;
    };
    if claims.sub_type != PERSONAL_TOKEN_SUBJECT {
        return DataWrite::Granted;
    }

    let held = claims
        .scope
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .any(|scope| scope == DATA_WRITE_SCOPE);
    if held {
        DataWrite::Granted
    } else {
        DataWrite::Withheld
    }
}

pub(crate) fn require_data_write(
    headers: &HeaderMap,
    denied: fn() -> CanonicalError,
) -> Result<(), CanonicalError> {
    match data_write(headers) {
        DataWrite::Granted => Ok(()),

        DataWrite::Withheld => {
            tracing::warn!(
                "Data write refused: the personal API token does not hold the v3:data-write scope"
            );
            Err(denied())
        }
    }
}

pub(crate) const DATA_WRITE_REQUIRED: &str = "a personal API token needs the v3:data-write scope";

fn bearer_claims(headers: &HeaderMap) -> Option<BearerClaims> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?;
    let mut parts = token.split('.');
    let (Some(_), Some(payload), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;

    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
pub(crate) fn synthetic_bearer(sub_type: &str, scope: Option<&str>) -> String {
    let claims = serde_json::json!({ "sub_type": sub_type, "scope": scope });
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());

    format!("Bearer e30.{payload}.c2lnbmF0dXJl")
}

#[cfg(test)]
mod tests;
