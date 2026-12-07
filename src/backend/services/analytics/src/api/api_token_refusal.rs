use axum::extract::Request;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use toolkit_canonical_errors::resource_error;
use toolkit_security::SecurityContext;

const API_TOKEN_SUBJECT_TYPE: &str = "api_token";

#[resource_error("gts.cf.insight.analytics_api.rest.v1~")]
struct RestAccessError;

// SAFETY: the authn plugin of this process also accepts the `sql-api`
// audience, so a personal API token JWT reaches these routes unless refused.
pub(super) async fn refuse_api_tokens(request: Request, next: Next) -> Response {
    let from_api_token = request
        .extensions()
        .get::<SecurityContext>()
        .is_some_and(|ctx| ctx.subject_type() == Some(API_TOKEN_SUBJECT_TYPE));
    if from_api_token {
        tracing::warn!(
            "Analytics REST refused a personal API token. The token opens only the SQL API."
        );
        return RestAccessError::permission_denied()
            .with_reason("API_TOKEN_NOT_ACCEPTED")
            .create()
            .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::middleware::from_fn;
    use axum::routing::get;
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use super::*;

    type R = Result<(), Box<dyn std::error::Error>>;

    fn app(subject_type: &'static str) -> Router {
        Router::new()
            .route("/v1/anything", get(|| async { "ok" }))
            .layer(from_fn(refuse_api_tokens))
            .layer(from_fn(
                move |mut request: Request<Body>, next: Next| async move {
                    if let Ok(ctx) = SecurityContext::builder()
                        .subject_id(Uuid::from_u128(1))
                        .subject_tenant_id(Uuid::from_u128(2))
                        .subject_type(subject_type)
                        .build()
                    {
                        request.extensions_mut().insert(ctx);
                    }
                    next.run(request).await
                },
            ))
    }

    #[tokio::test]
    async fn only_a_personal_api_token_is_refused_on_the_rest_routes() -> R {
        for (subject_type, expected) in [
            ("api_token", StatusCode::FORBIDDEN),
            ("user", StatusCode::OK),
            ("service", StatusCode::OK),
        ] {
            let request = Request::get("/v1/anything").body(Body::empty())?;

            let response = app(subject_type).oneshot(request).await?;

            assert_eq!(response.status(), expected, "subject type: {subject_type}");
        }
        Ok(())
    }
}
