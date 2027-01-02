mod common;

use common::{problem, serve};
use prince_inventory_core::{AttachmentTarget, Item, LocationDraft, Page, Tag};
use prince_inventory_server::{ServerOptions, build_router, db, service::Service};
use reqwest::header;
use serde_json::{Value, json};
use tokio::net::TcpListener;

async fn create(base: &str, draft: Value) -> Item {
    let response = common::http()
        .post(format!("{base}/items"))
        .json(&draft)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    response.json().await.unwrap()
}

#[tokio::test]
async fn an_item_is_created_read_adjusted_and_deleted() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();

    let created = http
        .post(format!("{base}/items"))
        .json(&json!({"name": "saw"}))
        .send()
        .await
        .unwrap();

    assert_eq!(created.status(), 201);
    let location = created.headers()[header::LOCATION].to_str().unwrap();
    assert_eq!(location, "/api/v1/items/1");
    let url = format!("{base}/items/1");
    let item: Item = created.json().await.unwrap();
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<Item>().await.unwrap(), item);
    let adjusted = http
        .post(format!("{url}/adjust"))
        .json(&json!({"delta": 2}))
        .send()
        .await
        .unwrap();
    assert_eq!(adjusted.json::<Item>().await.unwrap().quantity.get(), 3);
    assert_eq!(http.delete(&url).send().await.unwrap().status(), 204);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn a_patch_tells_null_from_left_out() {
    let (base, service, _dir) = serve().await;
    let shelf = LocationDraft::new("shelf");
    let shelf = service.create_location(&shelf).await.unwrap().id;
    let item = create(&base, json!({"name": "saw", "parent_id": shelf.0})).await;
    let url = format!("{base}/items/{}", item.id.0);
    let patch = |body: Value| common::http().patch(&url).json(&body).send();

    let kept = patch(json!({"name": "awl"})).await.unwrap();
    assert_eq!(kept.status(), 200);
    assert_eq!(kept.json::<Item>().await.unwrap().parent_id, Some(shelf));

    let cleared = patch(json!({"parent_id": null})).await.unwrap();
    assert_eq!(cleared.json::<Item>().await.unwrap().parent_id, None);

    for refused in [
        json!({"name": null}),
        json!({"tag_ids": null}),
        json!({"quantiy": 2}),
    ] {
        let response = patch(refused).await.unwrap();
        problem(response, 422, "validation").await;
    }
    assert_eq!(service.get_item(item.id).await.unwrap().name, "awl");
}

#[tokio::test]
async fn a_picture_is_set_cleared_and_held_to_the_form_of_an_id() {
    let (base, _service, _dir) = serve().await;
    let item = create(&base, json!({"name": "saw", "picture": "saw"})).await;
    let url = format!("{base}/items/{}", item.id.0);
    let patch = |body: Value| common::http().patch(&url).json(&body).send();
    let picture = |item: Item| item.picture.map(String::from);
    assert_eq!(picture(item).as_deref(), Some("saw"));

    // One this server's library does not have, as from a newer version.
    let changed = patch(json!({"picture": "not-drawn-yet"})).await.unwrap();
    let changed = picture(changed.json().await.unwrap());
    assert_eq!(changed.as_deref(), Some("not-drawn-yet"));
    let kept = patch(json!({"name": "bow saw"})).await.unwrap();
    assert_eq!(picture(kept.json().await.unwrap()), changed);
    let cleared = patch(json!({"picture": null})).await.unwrap();
    assert_eq!(picture(cleared.json().await.unwrap()), None);

    for id in ["", "Bow saw", &"a".repeat(65)] {
        let refused = patch(json!({ "picture": id })).await.unwrap();
        problem(refused, 422, "validation").await;
        let draft = json!({"name": "awl", "picture": id});
        let items = format!("{base}/items");
        let refused = common::http().post(items).json(&draft).send().await;
        problem(refused.unwrap(), 422, "validation").await;
    }
}

#[tokio::test]
async fn a_picture_order_that_cannot_be_taken_is_refused() {
    let (base, service, _dir) = serve().await;
    let item = create(&base, json!({"name": "saw"})).await;
    let target = AttachmentTarget::Item(item.id);
    let photo = service.attach(target, "a.png", "image/png", "png".into());
    let photo = photo.await.unwrap().id;
    let items = format!("{base}/items");
    let url = format!("{items}/{}", item.id.0);

    let created = json!({"name": "awl", "picture_attachment_ids": [photo.0]});
    let refused = common::http().post(&items).json(&created).send().await;
    problem(refused.unwrap(), 422, "validation").await;
    for ids in [
        json!([photo.0, photo.0]),
        json!([99]),
        json!((1..=1001).collect::<Vec<_>>()),
        json!(null),
    ] {
        let change = json!({ "picture_attachment_ids": ids });
        let refused = common::http().patch(&url).json(&change).send().await;
        problem(refused.unwrap(), 422, "validation").await;
    }

    let change = json!({"picture_attachment_ids": [photo.0]});
    let ordered = common::http().patch(&url).json(&change).send().await;
    let ordered: Item = ordered.unwrap().json().await.unwrap();
    assert_eq!(ordered.image_ids, [photo]);
}

#[tokio::test]
async fn item_tags_can_be_set_on_create_and_patch_atomically() {
    let (base, service, _dir) = serve().await;
    let http = common::http();
    let tools = service.create_tag("tools").await.unwrap();
    let spare = service.create_tag("spare").await.unwrap();

    // Unknown tag on create returns 404 and leaves no item behind.
    let bad_create = http
        .post(format!("{base}/items"))
        .json(&json!({"name": "ghost", "tag_ids": [tools.id.0, 999]}))
        .send()
        .await
        .unwrap();
    problem(bad_create, 404, "not_found").await;
    let listed: Page<Item> = http
        .get(format!("{base}/items"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed.total, 0);

    // Create with tag_ids sets them atomically.
    let item = create(
        &base,
        json!({"name": "drill", "tag_ids": [tools.id.0, tools.id.0]}),
    )
    .await;
    let url = format!("{base}/items/{}", item.id.0);
    let tags: Vec<Tag> = http
        .get(format!("{url}/tags"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(tags, vec![tools.clone()]);

    // Patch omitting tag_ids keeps tags untouched.
    let renamed: Item = http
        .patch(&url)
        .json(&json!({"name": "driver"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(renamed.name, "driver");
    assert_eq!(
        service.item_tags(item.id).await.unwrap(),
        vec![tools.clone()]
    );

    // Patch with unknown tag returns 404 and rolls back name and tag changes.
    let bad_patch = http
        .patch(&url)
        .json(&json!({"name": "nope", "tag_ids": [spare.id.0, 777]}))
        .send()
        .await
        .unwrap();
    problem(bad_patch, 404, "not_found").await;
    assert_eq!(service.get_item(item.id).await.unwrap(), renamed);
    assert_eq!(
        service.item_tags(item.id).await.unwrap(),
        vec![tools.clone()]
    );

    // Patch with only tag_ids updates updated_at and replaces tags.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let retagged: Item = http
        .patch(&url)
        .json(&json!({"tag_ids": [spare.id.0]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(retagged.updated_at, renamed.updated_at);
    assert_eq!(service.item_tags(item.id).await.unwrap(), vec![spare]);

    // Patch with empty tag_ids clears tags.
    let cleared = http
        .patch(&url)
        .json(&json!({"tag_ids": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(cleared.status(), 200);
    assert!(service.item_tags(item.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn the_list_pages_and_filters() {
    let (base, _service, _dir) = serve().await;
    for (name, archived) in [("a", false), ("b", true), ("c", false)] {
        create(&base, json!({"name": name, "archived": archived})).await;
    }
    let list = |query: &str| common::http().get(format!("{base}/items?{query}")).send();

    for (query, total, names) in [
        ("", 2, vec!["c", "a"]),
        ("archived=include&limit=1&offset=1", 3, vec!["b"]),
        ("archived=only", 1, vec!["b"]),
    ] {
        let page: Page<Item> = list(query).await.unwrap().json().await.unwrap();

        let listed: Vec<_> = page.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!((page.total, listed), (total, names), "{query}");
    }
    for query in ["limit=0", "limit=201", "offset=-1"] {
        problem(list(query).await.unwrap(), 422, "validation").await;
    }
    for query in ["limt=1", "limit=many", "archived=yes"] {
        problem(list(query).await.unwrap(), 400, "invalid_request").await;
    }
}

#[tokio::test]
async fn each_kind_of_refusal_has_its_status_and_code() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    let items = format!("{base}/items");
    let post = |body: String| {
        http.post(&items)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
    };
    let huge = format!("{{\"name\": \"{}\"}}", "a".repeat(2 * 1024 * 1024));

    for (body, status, code) in [
        ("{".to_owned(), 400, "invalid_request"),
        (json!({"name": " "}).to_string(), 422, "validation"),
        (
            json!({"name": "a", "quantity": -1}).to_string(),
            422,
            "validation",
        ),
        (
            json!({"name": "a", "parent_id": 9}).to_string(),
            404,
            "not_found",
        ),
        // Only old archives may still use this name.
        (
            json!({"name": "a", "location_id": null}).to_string(),
            422,
            "validation",
        ),
        (huge, 413, "payload_too_large"),
    ] {
        problem(post(body).await.unwrap(), status, code).await;
    }
    let plain = http.post(&items).body("{}").send().await.unwrap();
    problem(plain, 415, "unsupported_media_type").await;
    let bad_id = http.get(format!("{items}/one")).send().await.unwrap();
    problem(bad_id, 400, "invalid_request").await;
    create(&base, json!({"name": "saw"})).await;
    for (delta, code) in [
        (-2, "insufficient_quantity"),
        (i64::MAX, "quantity_overflow"),
    ] {
        let response = http
            .post(format!("{items}/1/adjust"))
            .json(&json!({ "delta": delta }))
            .send()
            .await
            .unwrap();
        problem(response, 409, code).await;
    }
}

#[tokio::test]
async fn a_failing_database_is_a_500_that_does_not_say_why() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();
    let router = build_router(service, ServerOptions::default());
    pool.close().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/v1/items", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });

    let response = common::http().get(url).send().await.unwrap();

    let problem = problem(response, 500, "internal").await;
    assert_eq!(problem.detail, "internal server error");
}

#[tokio::test]
async fn a_client_still_sending_a_refused_write_gets_the_refusal() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();

    // A reset in place of the answer is a race, so one try proves little.
    for _ in 0..20 {
        let refused = http
            .post(format!("{base}/items"))
            .header("sec-fetch-site", "cross-site")
            .body(vec![b' '; 8 * 1024 * 1024]);
        problem(refused.send().await.unwrap(), 403, "cross_site_request").await;
        // No route takes this one, so it is a fallback that leaves the body unread.
        let lost = http
            .post(format!("{base}/nothing"))
            .body(vec![b' '; 8 * 1024 * 1024]);
        problem(lost.send().await.unwrap(), 404, "not_found").await;
        // Expecting anything but `100-continue`, a client sends its body right away.
        let expecting = http
            .post(format!("{base}/nothing"))
            .header(header::EXPECT, "anything")
            .body(vec![b' '; 8 * 1024 * 1024]);
        problem(expecting.send().await.unwrap(), 404, "not_found").await;
    }
}

#[tokio::test]
async fn a_write_a_browser_sends_for_another_site_is_refused() {
    let (base, _service, _dir) = serve().await;
    let own = base.strip_suffix("/api/v1").unwrap().to_owned();
    let http = common::http();
    let post = |headers: &[(&str, &str)]| {
        let mut request = http
            .post(format!("{base}/items"))
            .json(&json!({"name": "x"}));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send()
    };
    let elsewhere = "http://elsewhere.example";

    for refused in [
        &[("sec-fetch-site", "cross-site")][..],
        &[("sec-fetch-site", "same-site")],
        &[("origin", elsewhere)],
        &[("origin", "null")],
    ] {
        let response = post(refused).await.unwrap();
        problem(response, 403, "cross_site_request").await;
    }
    for allowed in [
        &[][..],
        &[("sec-fetch-site", "same-origin")],
        &[("sec-fetch-site", "none")],
        &[("origin", own.as_str())],
        // A proxy may rewrite `Host`, so the browser's own verdict counts first.
        &[("sec-fetch-site", "same-origin"), ("origin", elsewhere)],
    ] {
        assert_eq!(post(allowed).await.unwrap().status(), 201, "{allowed:?}");
    }
    let read = http.get(format!("{base}/items"));
    let read = read.header("sec-fetch-site", "cross-site").send().await;
    assert_eq!(read.unwrap().json::<Page<Item>>().await.unwrap().total, 5);
}
