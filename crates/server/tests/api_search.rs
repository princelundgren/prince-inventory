mod common;

use common::{problem, serve};
use prince_inventory_core::{Item, ItemDraft, MAX_SEARCH_QUERY_LEN, Page};
use reqwest::Client;

#[tokio::test]
async fn search_pages_the_matches_and_refuses_a_bad_query() {
    let (base, service, _dir) = serve().await;
    let mut saws = Vec::new();
    for name in ["bow saw", "fret saw", "hammer"] {
        let item = service.create_item(&ItemDraft::new(name)).await.unwrap();
        if name.ends_with("saw") {
            saws.push(item);
        }
    }
    let http = Client::new();
    let get = async |query: &str| {
        let request = http.get(format!("{base}/search{query}"));
        request.send().await.unwrap()
    };

    let page: Page<Item> = get("?q=saw&limit=1").await.json().await.unwrap();

    assert_eq!((page.total, page.items.len()), (2, 1));
    assert!(saws.contains(&page.items[0]));
    let archived: Page<Item> = get("?q=saw&archived=only").await.json().await.unwrap();
    assert_eq!(archived.total, 0);
    for query in ["", "?q=saw&sort=name", "?q=saw&archived=maybe"] {
        problem(get(query).await, 400, "invalid_request").await;
    }
    let long = format!("?q={}", "a".repeat(MAX_SEARCH_QUERY_LEN + 1));
    problem(get(&long).await, 422, "validation").await;
}
