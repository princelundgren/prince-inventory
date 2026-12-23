mod common;

use common::{problem, serve};
use prince_inventory_core::{Attachment, AttachmentTarget, ItemDraft, LocationDraft, Page};
use reqwest::Client;

#[tokio::test]
async fn attachments_are_listed_read_and_deleted() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let place = service.create_location(&LocationDraft::new("bench")).await;
    let place = place.unwrap().id;
    let attach = async |target, name| {
        let stored = service.attach(target, name, "text/plain", b"abc".to_vec());
        stored.await.unwrap()
    };
    let on_item = attach(AttachmentTarget::Item(item), "item.txt").await;
    let on_place = attach(AttachmentTarget::Location(place), "place.txt").await;
    let http = Client::new();

    for (path, expected) in [("items/1", &on_item), ("locations/1", &on_place)] {
        let page = http.get(format!("{base}/{path}/attachments")).send();
        let page: Page<Attachment> = page.await.unwrap().json().await.unwrap();
        assert_eq!((page.total, &page.items[0]), (1, expected), "{path}");
    }
    let missing = http.get(format!("{base}/items/9/attachments")).send();
    problem(missing.await.unwrap(), 404, "not_found").await;
    let url = format!("{base}/attachments/{}", on_item.id.0);
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<Attachment>().await.unwrap(), on_item);
    assert_eq!(http.delete(&url).send().await.unwrap().status(), 204);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn an_attachment_list_takes_a_page_and_nothing_else() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    for name in ["a.txt", "b.txt"] {
        let target = AttachmentTarget::Item(item);
        let stored = service.attach(target, name, "text/plain", b"abc".to_vec());
        stored.await.unwrap();
    }
    let http = Client::new();
    let get = |query: &str| {
        http.get(format!("{base}/items/{}/attachments{query}", item.0))
            .send()
    };

    let page = get("?limit=1&offset=0").await.unwrap();

    let page: Page<Attachment> = page.json().await.unwrap();
    assert_eq!((page.total, page.items.len()), (2, 1));
    problem(get("?extra=1").await.unwrap(), 400, "invalid_request").await;
    problem(get("?limit=0").await.unwrap(), 422, "validation").await;
}
