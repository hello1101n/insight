use sea_orm::{ConnectionTrait, DbBackend, Statement};

use super::StoreError;
use super::changes::{CatalogChanges, RowChanges, RuleChange};
use super::maria::failed;
use crate::domain::scoring::roles::{MainRoleRule, PersonRole, RoleKind, RoleSource};
use crate::store::scoring_catalog::RoleRecord;

const ASSIGNMENTS_PER_INSERT: usize = 500;

pub(super) async fn write_changes(
    conn: &impl ConnectionTrait,
    changes: &CatalogChanges<'_>,
) -> Result<(), StoreError> {
    write_roles(conn, &changes.roles).await?;
    write_assignments(conn, &changes.assignments).await?;
    if let Some(rule) = &changes.rule {
        write_rule(conn, rule).await?;
    }
    Ok(())
}

async fn execute(
    conn: &impl ConnectionTrait,
    sql: &str,
    values: impl IntoIterator<Item = sea_orm::Value>,
) -> Result<(), StoreError> {
    conn.execute_raw(Statement::from_sql_and_values(
        DbBackend::MySql,
        sql,
        values,
    ))
    .await
    .map_err(failed)?;
    Ok(())
}

async fn write_roles(
    conn: &impl ConnectionTrait,
    roles: &RowChanges<'_, RoleRecord>,
) -> Result<(), StoreError> {
    for id in &roles.removed {
        execute(
            conn,
            "DELETE FROM scoring_role WHERE id = ?",
            [id.to_string().into()],
        )
        .await?;
    }
    for role in &roles.changed {
        execute(
            conn,
            "UPDATE scoring_role SET name = ?, formula_id = ? WHERE id = ?",
            [
                role.name.clone().into(),
                role.formula_id.map(|id| id.to_string()).into(),
                role.id.to_string().into(),
            ],
        )
        .await?;
    }
    for role in &roles.added {
        execute(
            conn,
            "INSERT INTO scoring_role (id, name, formula_id) VALUES (?, ?, ?)",
            [
                role.id.to_string().into(),
                role.name.clone().into(),
                role.formula_id.map(|id| id.to_string()).into(),
            ],
        )
        .await?;
    }
    Ok(())
}

async fn write_assignments(
    conn: &impl ConnectionTrait,
    rows: &RowChanges<'_, PersonRole>,
) -> Result<(), StoreError> {
    for id in &rows.removed {
        execute(
            conn,
            "DELETE FROM scoring_person_role WHERE id = ?",
            [id.to_string().into()],
        )
        .await?;
    }
    for row in &rows.changed {
        let mut values = assignment_values(row);
        values.rotate_left(1);
        execute(
            conn,
            "UPDATE scoring_person_role
             SET person_id = ?, role_id = ?, kind = ?, source = ?, valid_from = ?, valid_to = ?
             WHERE id = ?",
            values,
        )
        .await?;
    }
    for batch in rows.added.chunks(ASSIGNMENTS_PER_INSERT) {
        let placeholders = vec!["(?, ?, ?, ?, ?, ?, ?)"; batch.len()].join(", ");
        execute(
            conn,
            &format!(
                "INSERT INTO scoring_person_role
                    (id, person_id, role_id, kind, source, valid_from, valid_to)
                 VALUES {placeholders}"
            ),
            batch.iter().flat_map(|row| assignment_values(row)),
        )
        .await?;
    }
    Ok(())
}

fn assignment_values(row: &PersonRole) -> [sea_orm::Value; 7] {
    [
        row.id.to_string().into(),
        row.person_id.clone().into(),
        row.role_id.map(|id| id.to_string()).into(),
        kind_name(row.kind).into(),
        source_name(row.source).into(),
        row.valid_from.map(|date| date.to_string()).into(),
        row.valid_to.map(|date| date.to_string()).into(),
    ]
}

async fn write_rule(
    conn: &impl ConnectionTrait,
    change: &RuleChange<'_>,
) -> Result<(), StoreError> {
    let rule = change.rule;
    let cases = serde_json::to_string(&case_json(rule)).map_err(|error| {
        tracing::error!(%error, "the main role rule could not be encoded");
        StoreError::Failed
    })?;

    execute(
        conn,
        "UPDATE scoring_main_role_rule
         SET id = ?, source = ?, field_name = ?, cases = ?, default_role_id = ?
         WHERE id = ?",
        [
            rule.id.to_string().into(),
            rule.source.clone().into(),
            rule.field.clone().into(),
            cases.into(),
            rule.default_role_id.map(|id| id.to_string()).into(),
            change.stored_id.to_string().into(),
        ],
    )
    .await
}

fn case_json(rule: &MainRoleRule) -> Vec<serde_json::Value> {
    rule.cases
        .iter()
        .map(|case| {
            serde_json::json!({
                "regex": case.regex,
                "role_id": case.role_id.to_string(),
            })
        })
        .collect()
}

fn kind_name(kind: RoleKind) -> &'static str {
    match kind {
        RoleKind::Main => "main",
        RoleKind::Additional => "additional",
    }
}

fn source_name(source: RoleSource) -> &'static str {
    match source {
        RoleSource::Admin => "admin",
        RoleSource::Rule => "rule",
        RoleSource::Default => "default",
    }
}
