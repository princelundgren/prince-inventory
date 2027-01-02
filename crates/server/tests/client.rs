//! Every client method against the real router.

mod common;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, LOCATION};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::routing::any;
use common::{TEST_KEY, serve, serve_with_upload_limit};
use prince_inventory_client::{ClientError, InventoryClient};
use prince_inventory_core::{
    ArchivedFilter, AttachmentTarget, CommentDraft, CommentTarget, DeleteMode, EntityType,
    FieldDeleteMode, FieldDraft, FieldFilter, FieldKey, FieldPreset, FieldType, FieldValueCount,
    Filename, ItemDraft, ItemFilter, ItemId, ItemPatch, LocationDraft, LocationFilter,
    LocationPatch, MimeType, PageRequest, Quantity, TagCount, TagDraft, TagMode,
};
use prince_inventory_server::service::Service;
use tempfile::TempDir;
use tokio::net::TcpListener;

async fn client() -> (InventoryClient, Service, TempDir) {
    let (base, service, dir) = serve().await;
    let base = base.strip_suffix("/api/v1").unwrap();
    let client = InventoryClient::new(base, Some(TEST_KEY.to_owned())).unwrap();
    (client, service, dir)
}

#[track_caller]
fn assert_refused<T: std::fmt::Debug>(result: Result<T, ClientError>, status: u16, code: &str) {
    match result {
        Err(ClientError::Problem {
            status: answered,
            problem,
        }) => assert_eq!((answered, problem.code.as_str()), (status, code)),
        other => panic!("expected a {status} problem, got {other:?}"),
    }
}

/// Before and after every time a test can run at.
const EARLY: &str = "2000-01-01T00:00:00Z";
const LATE: &str = "2100-01-01T00:00:00+01:00";

#[tokio::test]
async fn health_answers() {
    let (client, _service, _dir) = client().await;

    assert_eq!(client.health().await.unwrap().status, "ok");
}

#[tokio::test]
async fn items_are_managed_listed_and_searched() {
    let (client, _service, _dir) = client().await;
    let saw = client
        .create_item(&ItemDraft::new("bow saw"))
        .await
        .unwrap();
    client.create_item(&ItemDraft::new("hammer")).await.unwrap();

    let patch = ItemPatch {
        archived: Some(true),
        ..ItemPatch::default()
    };
    let patched = client.patch_item(saw.id, &patch).await.unwrap();
    let adjusted = client.adjust_quantity(saw.id, 2).await.unwrap();

    assert!(patched.archived);
    assert_eq!(adjusted.quantity.get(), saw.quantity.get() + 2);
    assert_eq!(client.get_item(saw.id).await.unwrap(), adjusted);
    let second = PageRequest::new(Some(1), Some(1)).unwrap();
    let page = client
        .list_items(&ArchivedFilter::Include.into(), second)
        .await;
    let page = page.unwrap();
    assert_eq!((page.total, page.limit, page.offset), (2, 1, 1));
    let archived = ArchivedFilter::Only.into();
    let found = client.search_items("sa", &archived, PageRequest::default());
    assert_eq!(found.await.unwrap().items, [adjusted]);
    client.delete_item(saw.id).await.unwrap();
    assert_refused(client.get_item(saw.id).await, 404, "not_found");
    assert_refused(client.adjust_quantity(saw.id, 1).await, 404, "not_found");
}

#[tokio::test]
async fn every_part_of_a_filter_is_sent() {
    let (client, service, _dir) = client().await;
    let house = LocationDraft::new("house");
    let house = client.create_location(&house).await.unwrap().id;
    let mut attic = LocationDraft::new("attic");
    attic.parent_id = Some(house);
    let attic = client.create_location(&attic).await.unwrap().id;
    common::define(&service, EntityType::Item, "note", FieldType::Text).await;
    let mut saw = ItemDraft::new("saw");
    saw.location_id = Some(attic);
    saw.extra.insert("note".to_owned(), "50% & a=b+c".into());
    common::define(&service, EntityType::Item, "length", FieldType::Integer).await;
    saw.extra.insert("length".to_owned(), 30.into());
    let saw = client.create_item(&saw).await.unwrap();
    let mut tags = Vec::new();
    for name in ["old", "sharp"] {
        let name = name.to_owned();
        let tag = client.create_tag(&TagDraft { name }).await.unwrap().id;
        client.add_item_tag(saw.id, tag).await.unwrap();
        tags.push(tag);
    }
    let unused = TagDraft {
        name: "unused".to_owned(),
    };
    let unused = client.create_tag(&unused).await.unwrap().id;
    let all = ItemFilter {
        archived: ArchivedFilter::Exclude,
        location: Some(LocationFilter {
            id: house,
            nested: true,
        }),
        tags,
        tag_mode: TagMode::All,
        fields: vec![FieldFilter::parse("note=50% & a=b+c").unwrap()],
        field_min: vec![FieldFilter::parse("length=30").unwrap()],
        field_max: vec![FieldFilter::parse("length=30").unwrap()],
        name: Some("SA".to_owned()),
        quantity_min: Some(Quantity::ONE),
        quantity_max: Some(Quantity::ONE),
        created_from: Some(EARLY.to_owned()),
        created_before: Some(LATE.to_owned()),
        updated_from: Some(EARLY.to_owned()),
        updated_before: Some(LATE.to_owned()),
    };
    let page = PageRequest::default();

    let listed = client.list_items(&all, page).await.unwrap();
    let found = client.search_items("saw", &all, page).await.unwrap();

    assert_eq!(listed.items, std::slice::from_ref(&saw));
    assert_eq!(found.items, std::slice::from_ref(&saw));
    let mut any_tag = all.clone();
    any_tag.tags.push(unused);
    any_tag.tag_mode = TagMode::Any;
    assert_eq!(
        client.list_items(&any_tag, page).await.unwrap().items,
        std::slice::from_ref(&saw)
    );
    assert_eq!(
        client
            .search_items("saw", &any_tag, page)
            .await
            .unwrap()
            .items,
        [saw]
    );
    let mut others = vec![all; 13];
    others[0].archived = ArchivedFilter::Only;
    others[1].location.as_mut().unwrap().nested = false;
    others[2].tags.push(unused);
    others[3].fields[0].value = "50%".to_owned();
    others[4].field_min[0].value = "31".to_owned();
    others[5].field_max[0].value = "29".to_owned();
    others[6].name = Some("drill".to_owned());
    others[7].quantity_min = Some(Quantity::new(2).unwrap());
    others[8].quantity_max = Some(Quantity::new(0).unwrap());
    others[9].created_from = Some(LATE.to_owned());
    others[10].created_before = Some(EARLY.to_owned());
    others[11].updated_from = Some(LATE.to_owned());
    others[12].updated_before = Some(EARLY.to_owned());
    for other in others {
        let listed = client.list_items(&other, page).await.unwrap();
        assert!(listed.items.is_empty(), "{other:?}");
        let found = client.search_items("saw", &other, page).await.unwrap();
        assert!(found.items.is_empty(), "{other:?}");
    }
}

#[tokio::test]
async fn tags_are_managed_and_put_on_items() {
    let (client, _service, _dir) = client().await;
    let item = client.create_item(&ItemDraft::new("saw")).await.unwrap().id;
    let draft = |name: &str| TagDraft {
        name: name.to_owned(),
    };
    let tag = client.create_tag(&draft("wood")).await.unwrap();

    let renamed = client.rename_tag(tag.id, &draft("oak")).await.unwrap();
    client.add_item_tag(item, tag.id).await.unwrap();

    assert_eq!(client.get_tag(tag.id).await.unwrap(), renamed);
    assert_eq!(
        client.item_tags(item).await.unwrap(),
        std::slice::from_ref(&renamed)
    );
    let listed = client.list_tags(PageRequest::default()).await.unwrap();
    assert_eq!(listed.items, std::slice::from_ref(&renamed));
    let counts = client
        .list_tag_counts(Some(&ItemFilter::default()), Some("saw"))
        .await
        .unwrap();
    assert_eq!(
        counts,
        [TagCount {
            id: renamed.id,
            name: renamed.name.clone(),
            count: 1,
        }]
    );
    let archived = ItemFilter::from(ArchivedFilter::Only);
    assert!(
        client
            .list_tag_counts(Some(&archived), None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        client
            .list_tag_counts(None, Some("hammer"))
            .await
            .unwrap()
            .is_empty()
    );
    client.remove_item_tag(item, tag.id).await.unwrap();
    assert!(client.item_tags(item).await.unwrap().is_empty());
    client.delete_tag(tag.id).await.unwrap();
    assert_refused(client.get_tag(tag.id).await, 404, "not_found");
    assert_refused(client.create_tag(&draft(" ")).await, 422, "validation");
}

#[tokio::test]
async fn locations_are_managed_and_read_as_a_tree() {
    let (client, _service, _dir) = client().await;
    let house = client.create_location(&LocationDraft::new("house")).await;
    let house = house.unwrap().id;
    let attic = client.create_location(&LocationDraft::new("attic")).await;
    let attic = attic.unwrap().id;
    let mut draft = ItemDraft::new("saw");
    draft.location_id = Some(attic);
    let item = client.create_item(&draft).await.unwrap().id;

    let move_in = LocationPatch {
        parent_id: Some(Some(house)),
        ..LocationPatch::default()
    };
    let moved = client.patch_location(attic, &move_in).await.unwrap();

    assert_eq!(client.get_location(attic).await.unwrap(), moved);
    let listed = client.list_locations(PageRequest::default()).await.unwrap();
    assert_eq!(listed.total, 2);
    let tree = client.location_tree().await.unwrap();
    assert_eq!(tree[0].children[0].id, attic);
    let kept = client.delete_location(attic, DeleteMode::RefuseIfNotEmpty);
    assert_refused(kept.await, 409, "not_empty");
    let reassigned = client.delete_location(attic, DeleteMode::ReassignTo(house));
    reassigned.await.unwrap();
    assert_eq!(
        client.get_item(item).await.unwrap().location_id,
        Some(house)
    );
    client
        .delete_location(house, DeleteMode::Unlink)
        .await
        .unwrap();
    assert_eq!(client.get_item(item).await.unwrap().location_id, None);
}

#[tokio::test]
async fn fields_and_presets_are_managed() {
    let (client, _service, _dir) = client().await;
    let key = FieldKey::parse("size").unwrap();
    let entity = EntityType::Item;
    let mut draft = FieldDraft::new("Size", FieldType::Integer);
    let created = client.create_field(entity, &key, &draft).await.unwrap();
    assert_eq!(client.get_field(entity, &key).await.unwrap(), created);
    draft.name = "Length".to_owned();

    let updated = client.update_field(entity, &key, &draft).await.unwrap();

    assert_eq!(client.list_fields(entity).await.unwrap(), [updated]);
    let mut item = ItemDraft::new("screw");
    item.extra.insert("size".to_owned(), 3.into());
    client.create_item(&item).await.unwrap();
    assert_eq!(
        client
            .list_field_values(entity, &key, None, None)
            .await
            .unwrap(),
        [FieldValueCount {
            value: "3".to_owned(),
            count: 1
        }]
    );
    assert_eq!(
        client
            .list_field_values(entity, &key, Some(&ItemFilter::default()), Some("screw"))
            .await
            .unwrap(),
        [FieldValueCount {
            value: "3".to_owned(),
            count: 1
        }]
    );
    let archived = ItemFilter::from(ArchivedFilter::Only);
    assert!(
        client
            .list_field_values(entity, &key, Some(&archived), None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        client
            .list_field_values(entity, &key, None, Some("hammer"))
            .await
            .unwrap()
            .is_empty()
    );
    let kept = client.delete_field(entity, &key, FieldDeleteMode::RefuseIfUsed);
    assert_refused(kept.await, 409, "field_has_values");
    let discarded = client.delete_field(entity, &key, FieldDeleteMode::DiscardValues);
    assert_eq!(discarded.await.unwrap(), 1);
    let added = client.apply_field_preset(FieldPreset::Consumables).await;
    assert_eq!(client.list_fields(entity).await.unwrap(), added.unwrap());
}

#[tokio::test]
async fn files_are_uploaded_downloaded_and_deleted() {
    let (client, _service, _dir) = client().await;
    let item = client
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let place = client.create_location(&LocationDraft::new("bench")).await;
    let place = place.unwrap().id;
    let name = Filename::parse("kvitto å&1.pdf").unwrap();
    let kind = MimeType::parse("application/pdf").unwrap();

    for target in [
        AttachmentTarget::Item(item),
        AttachmentTarget::Location(place),
    ] {
        let content = vec![0, 159, 255];
        let stored = client.upload_attachment(target, &name, &kind, content.clone());
        let stored = stored.await.unwrap();

        assert_eq!((&stored.filename, &stored.mime_type), (&name, &kind));
        let listed = client
            .list_attachments(target, PageRequest::default())
            .await;
        assert_eq!(listed.unwrap().items, std::slice::from_ref(&stored));
        assert_eq!(client.get_attachment(stored.id).await.unwrap(), stored);
        let downloaded = client.download_attachment(&stored).await;
        assert_eq!(downloaded.unwrap(), content);
        client.delete_attachment(stored.id).await.unwrap();
        assert_refused(client.download_attachment(&stored).await, 404, "not_found");
    }
}

#[tokio::test]
async fn an_upload_over_the_limit_is_a_typed_problem() {
    let (base, service, _dir) = serve_with_upload_limit(1024 * 1024).await;
    let base = base.strip_suffix("/api/v1").unwrap();
    let client = InventoryClient::new(base, Some(TEST_KEY.to_owned())).unwrap();
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let name = Filename::parse("a").unwrap();
    let kind = MimeType::parse("text/plain").unwrap();

    let target = AttachmentTarget::Item(item);
    let file = vec![0; 8 * 1024 * 1024];
    // The answer comes while the file is still being sent, a race one try could miss.
    for _ in 0..20 {
        let refused = client.upload_attachment(target, &name, &kind, file.clone());
        assert_refused(refused.await, 413, "payload_too_large");
    }
}

/// A client of a server that gives every request the same answer.
async fn client_answered(status: StatusCode, headers: HeaderMap, body: String) -> InventoryClient {
    let answer = move || std::future::ready((status, headers.clone(), body.clone()));
    let router = Router::new().fallback(answer);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    InventoryClient::new(url, None).unwrap()
}

#[tokio::test]
async fn an_error_is_a_problem_when_it_says_so_and_parses() {
    let problem = serde_json::json!({
        "type": "about:blank",
        "title": "Conflict",
        "status": 409,
        "detail": "taken",
        "code": "conflict",
    })
    .to_string();
    let problem = problem.as_str();

    for (content_type, body, is_problem) in [
        ("application/problem+json; charset=utf-8", problem, true),
        ("Application/Problem+JSON", problem, true),
        ("application/json", problem, false),
        ("application/problem+json", "{", false),
    ] {
        let headers =
            HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(content_type))]);
        let client = client_answered(StatusCode::CONFLICT, headers, body.to_owned()).await;

        let error = client.health().await.unwrap_err();

        match error {
            ClientError::Problem { problem, .. } if is_problem => {
                assert_eq!(problem.code, "conflict", "{content_type}");
            }
            ClientError::UnexpectedStatus { body: raw, .. } if !is_problem => {
                assert_eq!(raw, body, "{content_type}");
            }
            other => panic!("{content_type}: {other}"),
        }
    }
}

#[tokio::test]
async fn only_the_start_of_a_huge_error_body_is_read() {
    let status = StatusCode::BAD_GATEWAY;
    let client = client_answered(status, HeaderMap::new(), "x".repeat(1024 * 1024)).await;

    let error = client.health().await.unwrap_err();

    let ClientError::UnexpectedStatus { status: 502, body } = error else {
        panic!("{error}");
    };
    assert_eq!(body.len(), 64 * 1024);
}

/// A client of a server that redirects everything to a path that answers 200.
async fn client_redirected(status: StatusCode) -> InventoryClient {
    let router = Router::new()
        .route("/elsewhere", any(async || StatusCode::OK))
        .fallback(move || std::future::ready((status, [(LOCATION, "/elsewhere")])));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    InventoryClient::new(url, None).unwrap()
}

#[tokio::test]
async fn a_redirect_is_an_error_and_is_not_followed() {
    let see_other = client_redirected(StatusCode::SEE_OTHER).await;
    let temporary = client_redirected(StatusCode::TEMPORARY_REDIRECT).await;
    let name = Filename::parse("a").unwrap();
    let kind = MimeType::parse("text/plain").unwrap();
    let target = AttachmentTarget::Item(ItemId(1));

    let deleted = see_other.delete_item(ItemId(1)).await;
    let uploaded = temporary.upload_attachment(target, &name, &kind, b"a".to_vec());

    assert!(matches!(
        deleted,
        Err(ClientError::UnexpectedStatus { status: 303, .. })
    ));
    assert!(matches!(
        uploaded.await,
        Err(ClientError::UnexpectedStatus { status: 307, .. })
    ));
}

#[tokio::test]
async fn comments_are_managed_on_items_and_locations() {
    let (client, _service, _dir) = client().await;
    let item = client.create_item(&ItemDraft::new("drill")).await.unwrap();
    let location = client
        .create_location(&LocationDraft::new("bench"))
        .await
        .unwrap();

    let added = client
        .create_comment(
            CommentTarget::Item(item.id),
            &CommentDraft {
                body: "Checked brushes".to_owned(),
            },
        )
        .await
        .unwrap();
    let loc_comment = client
        .create_comment(
            CommentTarget::Location(location.id),
            &CommentDraft {
                body: "Top drawer".to_owned(),
            },
        )
        .await
        .unwrap();

    assert_eq!(client.get_comment(added.id).await.unwrap(), added);
    let page = client
        .list_comments(CommentTarget::Item(item.id), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(page.items, std::slice::from_ref(&added));
    let loc_page = client
        .list_comments(CommentTarget::Location(location.id), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(loc_page.items, [loc_comment]);

    let edited = client
        .edit_comment(
            added.id,
            &CommentDraft {
                body: "Replaced brushes".to_owned(),
            },
        )
        .await
        .unwrap();
    assert_eq!(edited.body, "Replaced brushes");

    client.delete_comment(added.id).await.unwrap();
    assert_refused(client.get_comment(added.id).await, 404, "not_found");
}
