mod common;

use common::service;
use prince_inventory_core::{
    ArchivedFilter, AttachmentTarget, ItemDraft, LocationDraft, Page, PageRequest,
};

fn page(limit: i64, offset: i64) -> PageRequest {
    PageRequest::new(Some(limit), Some(offset)).unwrap()
}

fn names<T>(page: &Page<T>, name: impl Fn(&T) -> &str) -> Vec<&str> {
    page.items.iter().map(name).collect()
}

#[tokio::test]
async fn every_list_returns_one_page_and_the_total() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("saw a")).await.unwrap();
    let target = AttachmentTarget::Item(item.id);
    // Shares its numeric ID with the item, so a list of the item's files must tell them apart.
    let place = service.create_location(&LocationDraft::new("a")).await;
    service
        .attach(
            AttachmentTarget::Location(place.unwrap().id),
            "elsewhere",
            "text/plain",
            b"x".to_vec(),
        )
        .await
        .unwrap();
    let hammer = ItemDraft::new("hammer");
    for name in ["b", "c", "d"] {
        let draft = ItemDraft::new(format!("saw {name}"));
        service.create_item(&draft).await.unwrap();
    }
    service.create_item(&hammer).await.unwrap();
    for name in ["b", "c", "d"] {
        let draft = LocationDraft::new(name);
        service.create_location(&draft).await.unwrap();
    }
    for name in ["a", "b", "c", "d"] {
        service.create_tag(name).await.unwrap();
        service
            .attach(target, name, "text/plain", name.into())
            .await
            .unwrap();
    }
    let middle = page(1, 2);

    let items = service
        .list_items(&ArchivedFilter::Exclude.into(), middle)
        .await
        .unwrap();
    let locations = service.list_locations(middle).await.unwrap();
    let tags = service.list_tags(middle).await.unwrap();
    let files = service.list_attachments(target, middle).await.unwrap();
    let found = service
        .search_items("saw", &ArchivedFilter::Exclude.into(), middle)
        .await
        .unwrap();

    assert_eq!(names(&items, |item| &item.name), ["saw c"]);
    assert_eq!(names(&locations, |location| &location.name), ["c"]);
    assert_eq!(names(&tags, |tag| &tag.name), ["c"]);
    assert_eq!(names(&files, |file| file.filename.as_str()), ["c"]);
    assert_eq!(names(&found, |item| &item.name), ["saw c"]);
    assert_eq!((items.total, items.limit, items.offset), (5, 1, 2));
    for (total, limit, offset) in [
        (locations.total, locations.limit, locations.offset),
        (tags.total, tags.limit, tags.offset),
        (files.total, files.limit, files.offset),
        (found.total, found.limit, found.offset),
    ] {
        assert_eq!((total, limit, offset), (4, 1, 2));
    }
}

#[tokio::test]
async fn a_page_past_the_end_is_empty_and_keeps_the_total() {
    let (service, _dir) = service().await;
    service.create_item(&ItemDraft::new("saw")).await.unwrap();

    let items = service
        .list_items(&ArchivedFilter::Exclude.into(), page(10, 5))
        .await
        .unwrap();
    let unmatched = service
        .search_items("", &ArchivedFilter::Exclude.into(), PageRequest::default())
        .await
        .unwrap();

    assert!(items.items.is_empty());
    assert_eq!(items.total, 1);
    assert_eq!((items.limit, items.offset), (10, 5));
    assert_eq!(unmatched.total, 0);
}

#[tokio::test]
async fn the_archived_filter_counts_what_it_returns() {
    let (service, _dir) = service().await;
    for (name, archived) in [("saw a", false), ("saw b", true), ("saw c", false)] {
        let mut draft = ItemDraft::new(name);
        draft.archived = archived;
        service.create_item(&draft).await.unwrap();
    }
    let two = page(2, 0);

    for (filter, total, newest, best) in [
        (
            ArchivedFilter::default(),
            2,
            &["saw c", "saw a"][..],
            &["saw a", "saw c"][..],
        ),
        (
            ArchivedFilter::Include,
            3,
            &["saw c", "saw b"],
            &["saw a", "saw b"],
        ),
        (ArchivedFilter::Only, 1, &["saw b"], &["saw b"]),
    ] {
        let listed = service.list_items(&filter.into(), two).await.unwrap();
        let found = service
            .search_items("saw", &filter.into(), two)
            .await
            .unwrap();

        for (page, rows) in [(listed, newest), (found, best)] {
            assert_eq!(page.total, total, "{filter:?}");
            assert_eq!(names(&page, |item| &item.name), rows, "{filter:?}");
        }
    }
}
