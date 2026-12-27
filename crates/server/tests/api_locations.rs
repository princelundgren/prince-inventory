mod common;

use common::{problem, serve};
use prince_inventory_core::{
    ItemDraft, Location, LocationDraft, LocationId, LocationNode, MAX_LOCATION_DEPTH, Page,
};
use prince_inventory_server::service::Service;
use reqwest::header;
use serde_json::json;

async fn add(service: &Service, name: &str, parent: Option<LocationId>) -> LocationId {
    let mut draft = LocationDraft::new(name);
    draft.parent_id = parent;
    service.create_location(&draft).await.unwrap().id
}

#[tokio::test]
async fn a_location_is_created_read_patched_and_deleted() {
    let (base, service, _dir) = serve().await;
    let house = add(&service, "house", None).await;
    let http = common::http();
    let locations = format!("{base}/locations");

    let created = http
        .post(&locations)
        .json(&json!({"name": "shed", "parent_id": house.0}));
    let created = created.send().await.unwrap();

    assert_eq!(created.status(), 201);
    assert_eq!(created.headers()[header::LOCATION], "/api/v1/locations/2");
    let url = format!("{locations}/2");
    let patched = http.patch(&url).json(&json!({"parent_id": null}));
    let patched: Location = patched.send().await.unwrap().json().await.unwrap();
    assert_eq!((patched.name.as_str(), patched.parent_id), ("shed", None));
    let into_itself = http.patch(&url).json(&json!({"parent_id": 2}));
    problem(into_itself.send().await.unwrap(), 409, "cycle").await;
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<Location>().await.unwrap(), patched);
    let page = http.get(format!("{locations}?offset=1")).send();
    let page: Page<Location> = page.await.unwrap().json().await.unwrap();
    assert_eq!((page.total, page.items), (2, vec![patched]));
    assert_eq!(http.delete(&url).send().await.unwrap().status(), 204);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn deleting_follows_the_mode() {
    let (base, service, _dir) = serve().await;
    let full = add(&service, "full", None).await;
    let other = add(&service, "other", None).await;
    let mut draft = ItemDraft::new("saw");
    draft.location_id = Some(full);
    let item = service.create_item(&draft).await.unwrap();
    let http = common::http();
    let url = format!("{base}/locations/{}", full.0);
    let delete = async |query: String| {
        let request = http.delete(format!("{url}{query}"));
        request.send().await.unwrap()
    };

    problem(delete(String::new()).await, 409, "not_empty").await;
    for query in [
        "?mode=reassign_to".to_owned(),
        format!("?mode=unlink&target={}", other.0),
        format!("?target={}", other.0),
        "?mode=burn".to_owned(),
        "?force=true".to_owned(),
    ] {
        problem(delete(query).await, 400, "invalid_request").await;
    }
    let moved = delete(format!("?mode=reassign_to&target={}", other.0)).await;
    assert_eq!(moved.status(), 204);
    let item = service.get_item(item.id).await.unwrap();
    assert_eq!(item.location_id, Some(other));
    let other_url = format!("{base}/locations/{}?mode=unlink", other.0);
    assert_eq!(http.delete(other_url).send().await.unwrap().status(), 204);
    assert_eq!(service.get_item(item.id).await.unwrap().location_id, None);
}

#[tokio::test]
async fn the_tree_nests_locations_by_parent_and_name() {
    let (base, service, _dir) = serve().await;
    let house = add(&service, "house", None).await;
    let attic = add(&service, "attic", Some(house)).await;
    add(&service, "Basement", Some(house)).await;
    add(&service, "barn", None).await;
    add(&service, "Örtagård", None).await;
    add(&service, "ö", None).await;
    add(&service, "box", Some(attic)).await;

    let tree = common::http().get(format!("{base}/locations/tree")).send();
    let tree: Vec<LocationNode> = tree.await.unwrap().json().await.unwrap();

    let outline: Vec<String> = tree.iter().map(outline).collect();
    assert_eq!(
        outline,
        [
            "barn()",
            "house(attic(box()) Basement())",
            "ö()",
            "Örtagård()"
        ]
    );
}

#[tokio::test]
async fn the_deepest_tree_the_api_allows_is_served_and_read_back() {
    let (base, service, _dir) = serve().await;
    let mut parent = None;
    for _ in 0..MAX_LOCATION_DEPTH {
        parent = Some(add(&service, "level", parent).await);
    }

    let tree = common::http().get(format!("{base}/locations/tree")).send();
    let tree: Vec<LocationNode> = tree.await.unwrap().json().await.unwrap();

    let mut depth = 0;
    let mut level = &tree;
    while let [node] = level.as_slice() {
        depth += 1;
        level = &node.children;
    }
    assert_eq!(depth, MAX_LOCATION_DEPTH);
}

fn outline(node: &LocationNode) -> String {
    let children: Vec<String> = node.children.iter().map(outline).collect();
    format!("{}({})", node.name, children.join(" "))
}
