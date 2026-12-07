use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Condition, Expr};
use sea_orm::{
    ActiveValue::Set, ColumnTrait as _, ConnectionTrait, DbErr, EntityTrait as _, Order,
    QueryFilter as _, QueryOrder as _, QuerySelect as _, Statement,
};
use uuid::Uuid;

use super::entity::api_tokens;
use super::{Owner, PageCursor, RevokeReason, TokenHash, TokenHolder, TokenLabel};

pub(crate) const PAGE_LIMIT_MAX: u64 = 100;
pub(crate) const PURGE_BATCH_ROWS: u64 = 1000;

#[derive(Debug)]
pub(crate) struct NewToken<'a> {
    pub(crate) token_id: Uuid,
    pub(crate) owner: Owner,
    pub(crate) label: &'a TokenLabel,
    pub(crate) hint: &'a str,
    pub(crate) hash: &'a TokenHash,
    pub(crate) created_at: DateTime<Utc>,
    pub(crate) expires_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Inserted {
    Created,
    LabelInUse,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Page {
    pub(crate) include_inactive: bool,
    pub(crate) after: Option<PageCursor>,
    pub(crate) limit: u64,
    pub(crate) now: DateTime<Utc>,
}

#[derive(Debug)]
pub(crate) enum Revoked {
    Done(Box<api_tokens::Model>),
    NotFound,
    NotActive,
}

fn owned_by(owner: Owner) -> Condition {
    Condition::all()
        .add(api_tokens::Column::InsightTenantId.eq(owner.tenant_id))
        .add(api_tokens::Column::PersonId.eq(owner.person_id))
}

fn active_at(now: DateTime<Utc>) -> Condition {
    Condition::all()
        .add(api_tokens::Column::RevokedAt.is_null())
        .add(api_tokens::Column::ExpiresAt.gt(now))
}

pub(crate) async fn insert(
    db: &impl ConnectionTrait,
    token: NewToken<'_>,
) -> Result<Inserted, DbErr> {
    let clash = api_tokens::Entity::find()
        .filter(owned_by(token.owner))
        .filter(active_at(token.created_at))
        .filter(api_tokens::Column::Label.eq(token.label.as_str()))
        .one(db)
        .await?;
    if clash.is_some() {
        return Ok(Inserted::LabelInUse);
    }

    api_tokens::Entity::insert(api_tokens::ActiveModel {
        id: Set(token.token_id),
        insight_tenant_id: Set(token.owner.tenant_id),
        token_hash: Set(token.hash.as_bytes().to_vec()),
        person_id: Set(token.owner.person_id),
        label: Set(token.label.as_str().to_owned()),
        hint: Set(token.hint.to_owned()),
        created_by: Set(token.owner.person_id),
        created_at: Set(token.created_at),
        expires_at: Set(token.expires_at),
        revoked_at: Set(None),
        revoked_by: Set(None),
        revoke_reason: Set(None),
    })
    .exec(db)
    .await?;

    Ok(Inserted::Created)
}

pub(crate) async fn list(
    db: &impl ConnectionTrait,
    owner: Owner,
    page: Page,
) -> Result<(Vec<api_tokens::Model>, Option<PageCursor>), DbErr> {
    let limit = page.limit.clamp(1, PAGE_LIMIT_MAX);

    let mut query = api_tokens::Entity::find().filter(owned_by(owner));
    if !page.include_inactive {
        query = query.filter(active_at(page.now));
    }
    if let Some(after) = page.after {
        query = query.filter(
            Condition::any()
                .add(api_tokens::Column::CreatedAt.lt(after.created_at))
                .add(
                    Condition::all()
                        .add(api_tokens::Column::CreatedAt.eq(after.created_at))
                        .add(api_tokens::Column::Id.lt(after.id)),
                ),
        );
    }

    let mut rows = query
        .order_by(api_tokens::Column::CreatedAt, Order::Desc)
        .order_by(api_tokens::Column::Id, Order::Desc)
        .limit(limit + 1)
        .all(db)
        .await?;

    let has_more = u64::try_from(rows.len()).unwrap_or(u64::MAX) > limit;
    rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next = has_more
        .then(|| rows.last())
        .flatten()
        .map(|row| PageCursor {
            created_at: row.created_at,
            id: row.id,
        });
    Ok((rows, next))
}

pub(crate) async fn get(
    db: &impl ConnectionTrait,
    owner: Owner,
    token_id: Uuid,
) -> Result<Option<api_tokens::Model>, DbErr> {
    api_tokens::Entity::find()
        .filter(owned_by(owner))
        .filter(api_tokens::Column::Id.eq(token_id))
        .one(db)
        .await
}

pub(crate) async fn revoke(
    db: &impl ConnectionTrait,
    owner: Owner,
    token_id: Uuid,
    reason: RevokeReason,
    now: DateTime<Utc>,
) -> Result<Revoked, DbErr> {
    let updated = api_tokens::Entity::update_many()
        .col_expr(api_tokens::Column::RevokedAt, Expr::value(now))
        .col_expr(api_tokens::Column::RevokedBy, Expr::value(owner.person_id))
        .col_expr(
            api_tokens::Column::RevokeReason,
            Expr::value(reason.as_str()),
        )
        .filter(owned_by(owner))
        .filter(api_tokens::Column::Id.eq(token_id))
        .filter(active_at(now))
        .exec(db)
        .await?;

    let row = get(db, owner, token_id).await?;
    Ok(match (row, updated.rows_affected) {
        (None, _) => Revoked::NotFound,
        (Some(_), 0) => Revoked::NotActive,
        (Some(row), _) => Revoked::Done(Box::new(row)),
    })
}

pub(crate) async fn holder(
    db: &impl ConnectionTrait,
    hash: &TokenHash,
    at: DateTime<Utc>,
) -> Result<Option<TokenHolder>, DbErr> {
    let row = api_tokens::Entity::find()
        .filter(api_tokens::Column::TokenHash.eq(hash.as_bytes().to_vec()))
        .filter(active_at(at))
        .one(db)
        .await?;

    Ok(row
        .filter(|row| row.revoked_at.is_none() && row.expires_at > at)
        .map(|row| TokenHolder {
            token_id: row.id,
            tenant_id: row.insight_tenant_id,
            person_id: row.person_id,
            label: TokenLabel(row.label),
            expires_at: row.expires_at,
        }))
}

pub(crate) async fn purge_retired(
    db: &impl ConnectionTrait,
    cutoff: DateTime<Utc>,
) -> Result<u64, DbErr> {
    let backend = db.get_database_backend();
    let statement = Statement::from_sql_and_values(
        backend,
        "DELETE FROM api_tokens WHERE expires_at < ? OR revoked_at < ? LIMIT ?",
        [cutoff.into(), cutoff.into(), PURGE_BATCH_ROWS.into()],
    );
    Ok(db.execute_raw(statement).await?.rows_affected())
}
