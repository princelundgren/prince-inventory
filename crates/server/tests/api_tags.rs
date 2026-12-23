mod common;

use common::{problem, serve};
use prince_inventory_core::{ItemDraft, Page, Tag};
use reqwest::{Client, header};
use serde_json::json;

#[tokio::test]
async fn a_tag_is_created_renamed_and_deleted() {
    let (base, _service, _dir) = serve().await;
    let http = Client::new();
    let tags = format!("{base}/tags");

    let created = http.post(&tags).json(&json!({"name": "wood"}));
    let created = created.send().await.unwrap();

    assert_eq!(created.status(), 201);
    assert_eq!(created.headers()[header::LOCATION], "/api/v1/tags/1");
    let again = http.post(&tags).json(&json!({"name": "Wood"}));
    problem(again.send().await.unwrap(), 409, "conflict").await;
    let url = format!("{tags}/1");
    let renamed = http.patch(&url).json(&json!({"name": "oak"}));
    let renamed: Tag = renamed.send().await.unwrap().json().await.unwrap();
    assert_eq!(renamed.name, "oak");
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<Tag>().await.unwrap(), renamed);
    let page = http.get(format!("{tags}?limit=1")).send().await.unwrap();
    let page: Page<Tag> = page.json().await.unwrap();
    assert_eq!((page.total, page.items), (1, vec![renamed]));
    assert_eq!(http.delete(&url).send().await.unwrap().status(), 204);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn an_item_gains_and_loses_a_tag() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    // Gives the tag under test an ID unlike the item's, so the two cannot be swapped.
    service.create_tag("metal").await.unwrap();
    let tag = service.create_tag("wood").await.unwrap();
    let http = Client::new();
    let of_item = format!("{base}/items/{}/tags", item.id.0);
    let one = format!("{of_item}/{}", tag.id.0);

    assert_eq!(http.put(&one).send().await.unwrap().status(), 204);
    let listed = http.get(&of_item).send().await.unwrap();
    assert_eq!(listed.json::<Vec<Tag>>().await.unwrap(), [tag]);
    assert_eq!(http.delete(&one).send().await.unwrap().status(), 204);
    assert!(service.item_tags(item.id).await.unwrap().is_empty());
    let missing = http.put(format!("{of_item}/9")).send().await.unwrap();
    problem(missing, 404, "not_found").await;
}
