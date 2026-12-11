use axum::http::HeaderValue;

use super::*;

fn headers(authorization: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let Ok(value) = HeaderValue::from_str(authorization) else {
        panic!("the synthetic header is valid: {authorization}");
    };
    headers.insert(AUTHORIZATION, value);
    headers
}

#[test]
fn only_a_personal_token_without_the_scope_is_withheld_data_writes() {
    let cases = [
        (synthetic_bearer("user", None), DataWrite::Granted),
        (synthetic_bearer("service", None), DataWrite::Granted),
        (
            synthetic_bearer("api_token", Some("v3:api v3:data-write")),
            DataWrite::Granted,
        ),
        (
            synthetic_bearer("api_token", Some("v3:data-write")),
            DataWrite::Granted,
        ),
        (
            synthetic_bearer("api_token", Some("v3:api v3:mcp")),
            DataWrite::Withheld,
        ),
        (
            synthetic_bearer("api_token", Some("v3:data-writer")),
            DataWrite::Withheld,
        ),
        (synthetic_bearer("api_token", None), DataWrite::Withheld),
    ];

    for (bearer, expected) in cases {
        assert_eq!(data_write(&headers(&bearer)), expected, "{bearer}");
    }
}

#[test]
fn a_bearer_whose_claims_cannot_be_read_is_withheld_data_writes() {
    for bearer in [
        "Bearer synthetic-token",
        "Bearer a.!!.c",
        "Bearer a.e30.c",
        "Bearer a.b.c.d",
        "Basic e30",
    ] {
        assert_eq!(
            data_write(&headers(bearer)),
            DataWrite::Withheld,
            "should withhold: {bearer}"
        );
    }
    assert_eq!(data_write(&HeaderMap::new()), DataWrite::Withheld);
}
