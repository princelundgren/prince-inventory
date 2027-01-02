mod common;

#[path = "../examples/sample_archive/dataset.rs"]
mod dataset;

use std::collections::HashMap;
use std::fs;

use common::service;
use dataset::{build_sample_archive, default_demo_dir};
use prince_inventory_core::{
    ArchivedFilter, AttachmentTarget, CommentTarget, EntityType, ItemFilter, ItemId,
    LocationFilter, LocationId, LocationNode, PageRequest, Picture, Quantity, TagId,
};
use tokio::io::AsyncReadExt;

fn max_tree_depth(nodes: &[LocationNode]) -> usize {
    nodes
        .iter()
        .map(|node| 1 + max_tree_depth(&node.children))
        .max()
        .unwrap_or(0)
}

#[tokio::test]
async fn sample_archive_is_reproducible_and_restores_into_fresh_service() {
    let demo_dir = default_demo_dir();
    let (archive, stats) = build_sample_archive(&demo_dir).await.unwrap();
    let (second, _) = build_sample_archive(&demo_dir).await.unwrap();

    assert_eq!(
        archive, second,
        "sample archive generation must be deterministic"
    );
    assert_eq!(stats.items, 300);
    assert_eq!(stats.active_items, 280);
    assert_eq!(stats.archived_items, 20);
    assert_eq!(stats.locations, 32);
    assert_eq!(stats.tags, 21);
    assert_eq!(stats.fields, 11);
    assert_eq!(stats.attachments, 79);
    assert_eq!(stats.unique_files, 76);
    assert_eq!(stats.comments, 54);
    assert_eq!(stats.edited_comments, 19);

    let (service, _dir) = service().await;
    let mut incoming = service.receive_archive(64 * 1024 * 1024).unwrap();
    incoming.write(&archive).await.unwrap();
    service.restore_archive(incoming).await.unwrap();

    // Verify active, archived, and combined item counts and newest-first ordering.
    let active = service
        .list_items(
            &ItemFilter::default(),
            PageRequest::new(Some(200), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(active.total, 280);
    assert_eq!(active.items[0].id, ItemId(300));

    let archived = service
        .list_items(
            &ItemFilter::from(ArchivedFilter::Only),
            PageRequest::new(Some(50), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(archived.total, 20);

    let page2 = service
        .list_items(
            &ItemFilter::from(ArchivedFilter::Include),
            PageRequest::new(Some(200), Some(200)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page2.total, 300);
    assert_eq!(page2.items.len(), 100);

    // A misspelt id would leave a sample item without its drawing.
    let library: Vec<Picture> =
        serde_json::from_str(include_str!("../../../pictures/index.json")).unwrap();
    let page1 = service
        .list_items(
            &ItemFilter::from(ArchivedFilter::Include),
            PageRequest::new(Some(200), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    let mut with_picture = 0;
    for item in page1.items.iter().chain(&page2.items) {
        if let Some(id) = &item.picture {
            with_picture += 1;
            let is_known = library.iter().any(|picture| picture.id == *id);
            assert!(is_known, "{}: no picture {}", item.name, id.as_str());
        }
    }
    assert_eq!(with_picture, 300);

    // Pin catalog expansion on item 21 so dataset.rs stays in lockstep with web/src/demo/seed.ts.
    let driver = page2
        .items
        .iter()
        .find(|item| item.id == ItemId(21))
        .unwrap();
    assert_eq!(driver.name, "Impact driver");
    assert_eq!(driver.code.as_ref().unwrap().as_str(), "0000000021");
    assert_eq!(driver.location_id, Some(LocationId(2)));
    assert_eq!(driver.created_at, "2025-02-15T08:00:00.000Z");
    assert_eq!(driver.updated_at, "2025-03-01T10:15:00.000Z");
    assert_eq!(driver.extra["condition"], "Good");
    assert_eq!(driver.extra["brand"], "ApexTools");
    assert_eq!(driver.extra["power_source"], serde_json::json!(["Battery"]));
    assert_eq!(driver.extra["purchased_on"], "2023-06-01");
    assert_eq!(driver.extra["warranty_months"], 36);
    assert_eq!(driver.extra["model_number"], "AT-ID18");
    assert_eq!(driver.extra["price"].as_f64(), Some(149.0));
    assert_eq!(driver.extra["insured"], false);
    assert_eq!(
        driver.extra["reference_url"],
        "https://example.com/manuals/at-id18"
    );
    let mut driver_tag_ids: Vec<_> = service
        .item_tags(ItemId(21))
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    driver_tag_ids.sort_by_key(|id| id.0);
    assert_eq!(driver_tag_ids, vec![TagId(7), TagId(8), TagId(9)]);

    let bits = page2
        .items
        .iter()
        .find(|item| item.id == ItemId(42))
        .unwrap();
    assert_eq!(bits.name, "Screwdriver bits");
    assert_eq!(bits.quantity, Quantity::new(25).unwrap());
    assert_eq!(bits.extra["condition"], "New");

    // Verify 4-level location hierarchy and nested item filtering.
    let tree = service.location_tree().await.unwrap();
    assert_eq!(tree.len(), 7);
    assert_eq!(max_tree_depth(&tree), 4);

    let garage_nested = service
        .list_items(
            &ItemFilter {
                location: Some(LocationFilter {
                    id: LocationId(1),
                    nested: true,
                }),
                ..ItemFilter::default()
            },
            PageRequest::new(Some(200), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    assert!(
        garage_nested
            .items
            .iter()
            .any(|item| item.location_id == Some(LocationId(13))),
        "nested filter on Garage must include items in 4th-level Hex Bits Tray"
    );

    // Verify tags and custom fields.
    let tags = service
        .list_tags(PageRequest::new(Some(50), Some(0)).unwrap())
        .await
        .unwrap();
    assert_eq!(tags.total, 21);
    assert_eq!(
        service.list_fields(EntityType::Item).await.unwrap().len(),
        9
    );
    assert_eq!(
        service
            .list_fields(EntityType::Location)
            .await
            .unwrap()
            .len(),
        2
    );

    // Verify skewed brand distribution across all 300 items.
    let all_first = service
        .list_items(
            &ItemFilter::from(ArchivedFilter::Include),
            PageRequest::new(Some(200), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    let mut brand_counts: HashMap<String, usize> = HashMap::new();
    let mut unplaced_count = 0usize;
    let all_items: Vec<_> = all_first.items.iter().chain(page2.items.iter()).collect();
    // Items are listed newest-first by ID; creation timestamps must run non-increasing with them.
    for pair in all_items.windows(2) {
        assert!(
            pair[0].created_at >= pair[1].created_at,
            "item {} ({}) must not predate older item {} ({})",
            pair[0].id.0,
            pair[0].created_at,
            pair[1].id.0,
            pair[1].created_at
        );
    }
    for item in &all_items {
        if item.location_id.is_none() {
            unplaced_count += 1;
        }
        if let Some(brand) = item.extra.get("brand").and_then(|v| v.as_str()) {
            *brand_counts.entry(brand.to_owned()).or_default() += 1;
        }
    }
    assert_eq!(unplaced_count, 6);
    assert_eq!(brand_counts.len(), 18);
    assert!(brand_counts["ApexTools"] > brand_counts["MarkMate"] * 5);

    // Verify attachments and stored bytes round-trip cleanly.
    let drill_attachments = service
        .list_attachments(AttachmentTarget::Item(ItemId(20)), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(drill_attachments.total, 6);
    let stored_manual = service
        .read_attachment(drill_attachments.items[0].id)
        .await
        .unwrap();
    let disk_manual = fs::read(demo_dir.join("assets/drill-manual.pdf")).unwrap();
    assert_eq!(stored_manual, disk_manual);

    // The drill's product picture is the one shown, ahead of its other pictures.
    let drill = service.get_item(ItemId(20)).await.unwrap();
    let primary = drill.primary_image_id.expect("the drill has pictures");
    assert_eq!(
        drill_attachments
            .items
            .iter()
            .find(|attachment| attachment.id == primary)
            .map(|attachment| attachment.filename.as_str()),
        Some("drill-product.png")
    );

    // Verify comments (including edited timestamps) and FTS5 search across comments and fields.
    let grinder_comments = service
        .list_comments(CommentTarget::Item(ItemId(12)), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(grinder_comments.total, 2);
    assert!(
        grinder_comments
            .items
            .iter()
            .any(|comment| comment.updated_at != comment.created_at)
    );

    let by_comment = service
        .search_items("runout", &ItemFilter::default(), PageRequest::default())
        .await
        .unwrap();
    assert!(by_comment.items.iter().any(|item| item.id == ItemId(20)));

    let by_brand = service
        .search_items("BrewLab", &ItemFilter::default(), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(by_brand.total, 17);

    let by_description = service
        .search_items(
            "blow-molded",
            &ItemFilter::default(),
            PageRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(by_description.items.len(), 1);
    assert_eq!(by_description.items[0].id, ItemId(19));

    // Restoring the exact same archive a second time must be idempotent.
    let mut repeat = service.receive_archive(64 * 1024 * 1024).unwrap();
    repeat.write(&archive).await.unwrap();
    service.restore_archive(repeat).await.unwrap();
    let after_repeat = service
        .list_items(
            &ItemFilter::from(ArchivedFilter::Include),
            PageRequest::new(Some(1), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_repeat.total, 300);

    let mut export = service.export_archive().await.unwrap();
    let mut exported = Vec::with_capacity(export.size_bytes() as usize);
    export.read_to_end(&mut exported).await.unwrap();
    assert_eq!(exported, archive);
}
