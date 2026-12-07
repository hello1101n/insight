use chrono::{DateTime, Duration, SubsecRound as _, Utc};
use sea_orm::{
    ColumnTrait as _, ConnectOptions, Database, DatabaseConnection, EntityTrait as _,
    QueryFilter as _,
};
use sea_orm_migration::MigratorTrait as _;
use uuid::Uuid;

use super::entity::api_tokens;
use super::store::{self, Inserted, NewToken, Page, Revoked};
use super::{Owner, TokenHash, TokenLabel, mint};
use crate::migration::Migrator;

const ENV_VAR: &str = "INTEGRATION_TESTS_MARIADB_URL";

static MIGRATED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

type R = Result<(), Box<dyn std::error::Error>>;

pub(super) async fn connect_or_skip() -> Option<DatabaseConnection> {
    let Ok(url) = std::env::var(ENV_VAR) else {
        eprintln!("skipping: {ENV_VAR} not set");
        return None;
    };
    let mut opts = ConnectOptions::new(url);
    opts.max_connections(2)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .sqlx_logging(false);
    let db = Database::connect(opts)
        .await
        .unwrap_or_else(|e| panic!("cannot connect to {ENV_VAR}: {e}"));
    MIGRATED
        .get_or_init(|| async {
            Migrator::up(&db, None)
                .await
                .unwrap_or_else(|e| panic!("cannot migrate {ENV_VAR}: {e}"));
        })
        .await;
    Some(db)
}

async fn stored(
    db: &DatabaseConnection,
    owner: Owner,
    label: &str,
    created_at: DateTime<Utc>,
    lifetime: Duration,
) -> Result<(Uuid, String), Box<dyn std::error::Error>> {
    let minted = mint()?;
    let label = TokenLabel::parse(label)?;
    let inserted = store::insert(
        db,
        NewToken {
            token_id: minted.token_id,
            owner,
            label: &label,
            hint: &minted.hint,
            hash: &minted.hash,
            created_at,
            expires_at: created_at + lifetime,
        },
    )
    .await?;
    assert_eq!(inserted, Inserted::Created);
    Ok((
        minted.token_id,
        secrecy::ExposeSecret::expose_secret(&minted.token).to_owned(),
    ))
}

fn someone() -> Owner {
    Owner {
        tenant_id: Uuid::now_v7(),
        person_id: Uuid::now_v7(),
    }
}

fn page(now: DateTime<Utc>) -> Page {
    Page {
        after: None,
        limit: store::PAGE_LIMIT_MAX,
        now,
    }
}

async fn stored_rows(
    db: &DatabaseConnection,
    owner: Owner,
) -> Result<Vec<Uuid>, Box<dyn std::error::Error>> {
    Ok(api_tokens::Entity::find()
        .filter(api_tokens::Column::InsightTenantId.eq(owner.tenant_id))
        .filter(api_tokens::Column::PersonId.eq(owner.person_id))
        .all(db)
        .await?
        .iter()
        .map(|row| row.id)
        .collect())
}

async fn ids(
    db: &DatabaseConnection,
    owner: Owner,
    page: Page,
) -> Result<Vec<Uuid>, Box<dyn std::error::Error>> {
    Ok(store::list(db, owner, page)
        .await?
        .0
        .iter()
        .map(|row| row.id)
        .collect())
}

#[tokio::test]
#[ignore = "requires live MariaDB 11+; set INTEGRATION_TESTS_MARIADB_URL to enable"]
async fn an_owner_lists_and_deletes_only_own_tokens_newest_first() -> R {
    let Some(db) = connect_or_skip().await else {
        return Ok(());
    };
    let owner = someone();
    let colleague = Owner {
        person_id: Uuid::now_v7(),
        ..owner
    };
    let other_tenant = Owner {
        tenant_id: Uuid::now_v7(),
        ..owner
    };
    let now = Utc::now().trunc_subsecs(0);
    let day = Duration::days(1);

    let older = stored(&db, owner, "ci", now - Duration::minutes(2), day)
        .await?
        .0;
    let newer = stored(&db, owner, "laptop", now - Duration::minutes(1), day)
        .await?
        .0;
    let colleagues = stored(&db, colleague, "ci", now, day).await?.0;
    let elsewhere = stored(&db, other_tenant, "ci", now, day).await?.0;

    assert_eq!(ids(&db, owner, page(now)).await?, vec![newer, older]);
    for (stranger, token_id) in [
        (colleague, older),
        (other_tenant, older),
        (owner, colleagues),
        (owner, elsewhere),
    ] {
        let revoked = store::revoke(&db, stranger, token_id, now).await?;
        assert_eq!(
            revoked,
            Revoked::NotFound,
            "{stranger:?} revoked {token_id}"
        );
        assert!(store::get(&db, stranger, token_id, now).await?.is_none());
    }

    assert_eq!(
        store::revoke(&db, owner, older, now).await?,
        Revoked::Deleted
    );
    assert_eq!(
        store::revoke(&db, owner, older, now).await?,
        Revoked::NotFound,
        "a second revoke finds nothing"
    );
    assert_eq!(ids(&db, owner, page(now)).await?, vec![newer]);
    assert_eq!(stored_rows(&db, owner).await?, vec![newer]);
    Ok(())
}

#[tokio::test]
#[ignore = "requires live MariaDB 11+; set INTEGRATION_TESTS_MARIADB_URL to enable"]
async fn a_label_is_unique_only_among_the_active_tokens_of_one_owner() -> R {
    let Some(db) = connect_or_skip().await else {
        return Ok(());
    };
    let owner = someone();
    let now = Utc::now().trunc_subsecs(0);
    let first = stored(&db, owner, "ci", now, Duration::days(1)).await?.0;
    stored(
        &db,
        Owner {
            person_id: Uuid::now_v7(),
            ..owner
        },
        "ci",
        now,
        Duration::days(1),
    )
    .await?;

    let minted = mint()?;
    let label = TokenLabel::parse("ci")?;
    let clash = store::insert(
        &db,
        NewToken {
            token_id: minted.token_id,
            owner,
            label: &label,
            hint: &minted.hint,
            hash: &minted.hash,
            created_at: now,
            expires_at: now + Duration::days(1),
        },
    )
    .await?;
    assert_eq!(clash, Inserted::LabelInUse);

    store::revoke(&db, owner, first, now).await?;
    stored(&db, owner, "ci", now, Duration::days(1)).await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires live MariaDB 11+; set INTEGRATION_TESTS_MARIADB_URL to enable"]
async fn a_cursor_walks_every_token_once_across_pages() -> R {
    let Some(db) = connect_or_skip().await else {
        return Ok(());
    };
    let owner = someone();
    let now = Utc::now().trunc_subsecs(0);
    let mut expected = Vec::new();
    for index in 0..5 {
        let created_at = now - Duration::minutes(index / 2);
        expected.push((
            created_at,
            stored(
                &db,
                owner,
                &format!("t{index}"),
                created_at,
                Duration::days(1),
            )
            .await?
            .0,
        ));
    }
    expected.sort_by(|a, b| b.cmp(a));

    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let (rows, next) = store::list(
            &db,
            owner,
            Page {
                limit: 2,
                after,
                ..page(now)
            },
        )
        .await?;
        assert!(rows.len() <= 2);
        seen.extend(rows.iter().map(|row| row.id));
        let Some(next) = next else {
            break;
        };
        after = Some(next);
    }

    assert_eq!(
        seen,
        expected.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires live MariaDB 11+; set INTEGRATION_TESTS_MARIADB_URL to enable"]
async fn an_expired_token_is_hidden_at_once_and_the_purge_deletes_its_row() -> R {
    let Some(db) = connect_or_skip().await else {
        return Ok(());
    };
    let owner = someone();
    let now = Utc::now().trunc_subsecs(0);

    let (active, active_token) = stored(&db, owner, "active", now, Duration::days(1)).await?;
    let (expired, expired_token) = stored(
        &db,
        owner,
        "expired",
        now - Duration::days(2),
        Duration::days(1),
    )
    .await?;

    let holder = store::holder(&db, &TokenHash::of(&active_token), now).await?;
    assert_eq!(holder.map(|holder| holder.token_id), Some(active));
    assert!(
        store::holder(&db, &TokenHash::of(&expired_token), now)
            .await?
            .is_none()
    );
    assert_eq!(ids(&db, owner, page(now)).await?, vec![active]);
    assert!(store::get(&db, owner, expired, now).await?.is_none());

    while store::purge_expired(&db, now).await? > 0 {}

    assert_eq!(stored_rows(&db, owner).await?, vec![active]);
    Ok(())
}
