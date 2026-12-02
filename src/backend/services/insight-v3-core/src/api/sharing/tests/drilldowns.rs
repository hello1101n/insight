use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::json;

use super::{Harness, MEMBER, OWNER, drawn_board};
use crate::domain::definition::{DefinitionId, DefinitionKind};

type R = Result<(), Box<dyn std::error::Error>>;

#[derive(Debug, Clone, Copy)]
enum Sight {
    Grant,
    Everyone,
    Folder,
}

async fn warehouse() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| panic!("the warehouse must bind: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("the warehouse must have an address: {error}"));
    let router = Router::new().route(
        "/",
        post(|| async { Json(json!({ "meta": [], "data": [{ "total": "3" }] })) }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    format!("http://{address}")
}

async fn show_to_the_member(harness: &Harness, board: &str, sight: Sight) {
    match sight {
        Sight::Grant => {
            harness.share(OWNER, board, MEMBER).await;
        }
        Sight::Everyone => {
            harness.share(OWNER, board, "everyone").await;
        }
        Sight::Folder => {
            let folder = harness.folder_of(OWNER, "Shared").await;
            harness.add(OWNER, &folder, board).await;
            harness
                .grant(OWNER, "folders", &folder, MEMBER, "viewer")
                .await;
        }
    }

    let read = harness.read(MEMBER, board).await;
    assert_eq!(read.status, StatusCode::OK, "{sight:?}: {}", read.body);
}

fn drilldown(board: &str, widget: &str) -> String {
    format!("/v1/dashboards/{board}/widgets/{widget}/drilldown")
}

#[tokio::test]
async fn a_member_who_sees_the_dashboard_reads_the_rows_behind_its_widget() {
    for sight in [Sight::Grant, Sight::Everyone, Sight::Folder] {
        let harness = Harness::reading_from(&warehouse().await);
        let (board, widget) = drawn_board(&harness, OWNER).await;
        show_to_the_member(&harness, &board, sight).await;

        let page = harness
            .send(MEMBER, "POST", &drilldown(&board, &widget), None)
            .await;

        assert_eq!(page.status, StatusCode::OK, "{sight:?}: {}", page.body);
        assert_eq!(
            page.body["rows"],
            json!([{ "values": { "total": 3 } }]),
            "{sight:?}"
        );
    }
}

#[tokio::test]
async fn an_administrator_who_sees_the_dashboard_still_reads_the_rows_behind_its_widget() {
    let harness = Harness::reading_from(&warehouse().await);
    let (board, widget) = drawn_board(&harness, OWNER).await;

    let page = harness
        .send(OWNER, "POST", &drilldown(&board, &widget), None)
        .await;

    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["rows"], json!([{ "values": { "total": 3 } }]));
}

#[tokio::test]
async fn a_member_who_cannot_see_the_dashboard_is_refused_its_drilldown_as_a_missing_dashboard() {
    let harness = Harness::new();
    let (board, widget) = drawn_board(&harness, OWNER).await;
    let missing = "0192a1b2-0000-7000-8000-0000000000ff";

    let unseen = harness
        .send(MEMBER, "POST", &drilldown(&board, &widget), None)
        .await;
    let gone = harness
        .send(MEMBER, "POST", &drilldown(missing, &widget), None)
        .await;

    assert_eq!(unseen.status, StatusCode::NOT_FOUND, "{}", unseen.body);
    assert_eq!(
        unseen.body.to_string().replace(&board, missing),
        gone.body.to_string()
    );
}

#[tokio::test]
async fn a_widget_the_dashboard_does_not_draw_is_not_drilled_through_it() {
    let harness = Harness::new();
    let (board, _) = drawn_board(&harness, OWNER).await;
    let (_, elsewhere) = drawn_board(&harness, OWNER).await;
    harness.share(OWNER, &board, MEMBER).await;
    let path = drilldown(&board, &elsewhere);

    let by_member = harness.send(MEMBER, "POST", &path, None).await;
    let by_administrator = harness.send(OWNER, "POST", &path, None).await;

    for refused in [&by_member, &by_administrator] {
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
    }
    assert!(
        !by_member.body.to_string().contains(elsewhere.as_str()),
        "{}",
        by_member.body
    );
}

#[tokio::test]
async fn a_drilldown_that_fails_reaches_a_member_without_naming_its_metric() -> R {
    let harness = Harness::new();
    let widget = "orphaned_widget";
    harness
        .definitions
        .seed(
            DefinitionKind::Widget,
            &DefinitionId::parse(widget)?,
            &json!({ "type": "table", "metric": "gone_metric", "columns": ["total"] }),
        )
        .await?;
    let board = harness
        .made(
            OWNER,
            "dashboards",
            "Board",
            json!({ "title": "Board", "items": [{ "widget": widget }] }),
        )
        .await;
    harness.share(OWNER, &board, MEMBER).await;
    let path = drilldown(&board, widget);

    let by_member = harness.send(MEMBER, "POST", &path, None).await;
    let by_administrator = harness.send(OWNER, "POST", &path, None).await;

    assert_eq!(
        by_member.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        by_member.body
    );
    let said = by_member.body.to_string();
    for named in ["gone_metric", widget] {
        assert!(!said.contains(named), "{named} reached the member: {said}");
    }
    assert_eq!(
        by_administrator.status,
        StatusCode::NOT_FOUND,
        "{}",
        by_administrator.body
    );
    assert!(
        by_administrator.body.to_string().contains("gone_metric"),
        "{}",
        by_administrator.body
    );
    Ok(())
}
