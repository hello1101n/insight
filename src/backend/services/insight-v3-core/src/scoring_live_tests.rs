use serde_json::json;
use uuid::Uuid;

use crate::live_mariadb::{database_or_skip, unique};
use crate::store::scoring::{MariaScoring, ScoringStore as _};

async fn stored(store: &MariaScoring, kind: &str, from: &str, to: &str, compat: &str) -> String {
    let id = Uuid::now_v7().to_string();
    let document = json!({
        "run_id": id,
        "kind": kind,
        "from": from,
        "to": to,
        "scoring_compat_id": compat,
    });

    store
        .insert_run(&id, &document, "system")
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    id
}

async fn baseline(store: &MariaScoring, from: &str, to: &str, compat: &str) -> Option<String> {
    store
        .baseline_run(from, to, compat)
        .await
        .unwrap_or_else(|error| panic!("{error}"))
        .map(|run| run.id)
}

#[tokio::test]
async fn the_baseline_is_the_exact_window_and_else_the_latest_snapshot() {
    let Some(db) = database_or_skip().await else {
        return;
    };
    let store = MariaScoring::new(db);
    let compat = unique("compat");
    let other = unique("compat");

    let snapshot = stored(&store, "snapshot", "2026-03-01", "2026-06-01", &compat).await;
    let exact = stored(&store, "published", "2026-03-02", "2026-06-02", &compat).await;
    let foreign = stored(&store, "snapshot", "2026-03-01", "2026-06-01", &other).await;

    assert_eq!(
        baseline(&store, "2026-03-02", "2026-06-02", &compat).await,
        Some(exact)
    );
    assert_eq!(
        baseline(&store, "2026-03-03", "2026-06-03", &compat).await,
        Some(snapshot)
    );
    assert_eq!(
        baseline(&store, "2026-03-03", "2026-06-03", &other).await,
        Some(foreign)
    );
    assert_eq!(
        baseline(&store, "2026-03-03", "2026-06-03", &unique("compat")).await,
        None
    );
}

#[tokio::test]
async fn a_snapshot_after_the_compared_window_is_no_baseline() {
    let Some(db) = database_or_skip().await else {
        return;
    };
    let store = MariaScoring::new(db);
    let compat = unique("compat");

    let snapshot = stored(&store, "snapshot", "2026-03-01", "2026-06-01", &compat).await;

    assert_eq!(
        baseline(&store, "2026-02-01", "2026-05-01", &compat).await,
        None
    );
    assert_eq!(
        baseline(&store, "2026-03-03", "2026-06-03", &compat).await,
        Some(snapshot)
    );
}
