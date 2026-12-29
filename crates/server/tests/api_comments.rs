mod common;

use common::{http, problem, serve};
use prince_inventory_core::{Comment, ItemDraft, LocationDraft, Page};
use serde_json::json;

#[tokio::test]
async fn creates_lists_reads_edits_and_deletes_item_and_location_comments() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Bench"))
        .await
        .unwrap();
    let http = http();

    let created = http
        .post(format!("{base}/items/{}/comments", item.id.0))
        .json(&json!({"body": "Replaced chuck"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let comment: Comment = created.json().await.unwrap();
    assert_eq!(comment.body, "Replaced chuck");

    let created_loc = http
        .post(format!("{base}/locations/{}/comments", location.id.0))
        .json(&json!({"body": "Upper shelf"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created_loc.status(), 201);
    let location_header = created_loc.headers()["location"]
        .to_str()
        .unwrap()
        .to_owned();
    let loc_comment: Comment = created_loc.json().await.unwrap();
    assert_eq!(
        location_header,
        format!("/api/v1/comments/{}", loc_comment.id.0)
    );

    let fetched: Comment = http
        .get(format!("{base}/comments/{}", comment.id.0))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched, comment);

    let item_list: Page<Comment> = http
        .get(format!(
            "{base}/items/{}/comments?limit=10&offset=0",
            item.id.0
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(item_list.total, 1);
    assert_eq!(item_list.items, std::slice::from_ref(&comment));

    let loc_list: Page<Comment> = http
        .get(format!("{base}/locations/{}/comments", location.id.0))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(loc_list.total, 1);
    assert_eq!(loc_list.items, std::slice::from_ref(&loc_comment));

    let edited = http
        .patch(format!("{base}/comments/{}", comment.id.0))
        .json(&json!({"body": "Replaced chuck and brushes"}))
        .send()
        .await
        .unwrap();
    assert_eq!(edited.status(), 200);
    let edited: Comment = edited.json().await.unwrap();
    assert_eq!(edited.body, "Replaced chuck and brushes");

    let deleted = http
        .delete(format!("{base}/comments/{}", comment.id.0))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), 204);

    let missing = http
        .get(format!("{base}/comments/{}", comment.id.0))
        .send()
        .await
        .unwrap();
    problem(missing, 404, "not_found").await;
}

#[tokio::test]
async fn refuses_invalid_bodies_unknown_query_params_and_missing_targets() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("Saw")).await.unwrap();
    let http = http();

    let blank = http
        .post(format!("{base}/items/{}/comments", item.id.0))
        .json(&json!({"body": "   "}))
        .send()
        .await
        .unwrap();
    problem(blank, 422, "validation").await;

    let unknown_field = http
        .post(format!("{base}/items/{}/comments", item.id.0))
        .json(&json!({"body": "ok", "author": "nobody"}))
        .send()
        .await
        .unwrap();
    problem(unknown_field, 422, "validation").await;

    let unknown_query = http
        .get(format!("{base}/items/{}/comments?sort=asc", item.id.0))
        .send()
        .await
        .unwrap();
    problem(unknown_query, 400, "invalid_request").await;

    let missing_item = http
        .post(format!("{base}/items/999/comments"))
        .json(&json!({"body": "orphan"}))
        .send()
        .await
        .unwrap();
    problem(missing_item, 404, "not_found").await;

    let missing_location = http
        .get(format!("{base}/locations/999/comments"))
        .send()
        .await
        .unwrap();
    problem(missing_location, 404, "not_found").await;

    let missing_edit = http
        .patch(format!("{base}/comments/999"))
        .json(&json!({"body": "missing"}))
        .send()
        .await
        .unwrap();
    problem(missing_edit, 404, "not_found").await;

    let missing_delete = http
        .delete(format!("{base}/comments/999"))
        .send()
        .await
        .unwrap();
    problem(missing_delete, 404, "not_found").await;
}
