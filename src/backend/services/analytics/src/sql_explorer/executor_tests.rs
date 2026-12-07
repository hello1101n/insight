use toolkit_security::SecurityContext;
use uuid::Uuid;

use super::executor::{QueryFailure, Read, prepare};

type R = Result<(), Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq, Eq)]
enum Path {
    Unscoped,
    Scoped,
    Refused,
}

fn path(sql: &str, scope: Option<&SecurityContext>) -> Path {
    let client = insight_clickhouse::Client::new(insight_clickhouse::Config::new(
        "http://clickhouse.invalid:8123",
        "insight",
    ));
    match prepare(&client, sql, scope) {
        Ok(Read::Unscoped(_)) => Path::Unscoped,
        Ok(Read::Scoped(_)) => Path::Scoped,
        Err(QueryFailure::InvalidSql(_)) => Path::Refused,
        Err(other) => panic!("unexpected failure for {sql}: {other}"),
    }
}

#[test]
fn a_personal_token_reads_tenant_data_only_through_the_tenant_scope() -> R {
    let personal = SecurityContext::builder()
        .subject_id(Uuid::from_u128(1))
        .subject_tenant_id(Uuid::from_u128(2))
        .subject_type("api_token")
        .build()?;
    let mixed = "SELECT x FROM gold.a WHERE x IN (SELECT name FROM system.tables)";

    for (sql, scope, expected) in [
        ("SELECT x FROM gold.a", Some(&personal), Path::Scoped),
        ("SELECT 1", Some(&personal), Path::Scoped),
        (
            "SELECT name FROM system.tables",
            Some(&personal),
            Path::Unscoped,
        ),
        (mixed, Some(&personal), Path::Refused),
        (
            "SELECT dictGet('d', 'v', 1)",
            Some(&personal),
            Path::Refused,
        ),
        ("SELECT x FROM gold.a", None, Path::Unscoped),
        (mixed, None, Path::Unscoped),
    ] {
        assert_eq!(
            path(sql, scope),
            expected,
            "case: {sql} personal={}",
            scope.is_some()
        );
    }
    Ok(())
}
