mod common;

use common::{define, problem, serve};
use prince_inventory_core::{
    EntityType, FieldType, ItemDraft, LocationDraft, MAX_SEARCH_QUERY_LEN, Page, Tag, TagCount,
};
use reqwest::header;
use serde_json::json;

#[tokio::test]
async fn a_tag_is_created_renamed_and_deleted() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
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
    let http = common::http();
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

#[tokio::test]
async fn tag_counts_respect_filters_search_and_order() {
    let (base, service, _dir) = serve().await;
    let http = common::http();
    define(&service, EntityType::Item, "brand", FieldType::Text).await;

    let garage = service
        .create_location(&LocationDraft::new("Garage"))
        .await
        .unwrap()
        .id;
    let mut bench_draft = LocationDraft::new("Bench");
    bench_draft.parent_id = Some(garage);
    let bench = service.create_location(&bench_draft).await.unwrap().id;

    let power = service.create_tag("Power").await.unwrap();
    let corded = service.create_tag("corded").await.unwrap();
    let battery = service.create_tag("Battery").await.unwrap();
    let _unused = service.create_tag("Unused").await.unwrap();

    for (name, loc, brand, archived, tags) in [
        (
            "Drill",
            Some(bench),
            "ApexTools",
            false,
            &[power.id, battery.id][..],
        ),
        (
            "Driver",
            Some(garage),
            "ApexTools",
            false,
            &[battery.id][..],
        ),
        (
            "Saw",
            Some(garage),
            "BrewLab",
            false,
            &[power.id, corded.id][..],
        ),
        ("Old Saw", Some(bench), "BrewLab", true, &[corded.id][..]),
    ] {
        let mut draft = ItemDraft::new(name);
        draft.location_id = loc;
        draft.archived = archived;
        draft.extra.insert("brand".to_owned(), json!(brand));
        let id = service.create_item(&draft).await.unwrap().id;
        for &tag_id in tags {
            service.add_item_tag(id, tag_id).await.unwrap();
        }
    }

    let get = async |path: &str| http.get(format!("{base}/{path}")).send().await.unwrap();

    // Active items only, sorted by count DESC then case-insensitive name ASC; unused tag excluded
    let all_active: Vec<TagCount> = get("tags/counts").await.json().await.unwrap();
    assert_eq!(
        all_active,
        [
            TagCount {
                id: battery.id,
                name: "Battery".to_owned(),
                count: 2
            },
            TagCount {
                id: power.id,
                name: "Power".to_owned(),
                count: 2
            },
            TagCount {
                id: corded.id,
                name: "corded".to_owned(),
                count: 1
            },
        ]
    );

    // Archived include
    let with_archived: Vec<TagCount> = get("tags/counts?archived=include")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        with_archived,
        [
            TagCount {
                id: battery.id,
                name: "Battery".to_owned(),
                count: 2
            },
            TagCount {
                id: corded.id,
                name: "corded".to_owned(),
                count: 2
            },
            TagCount {
                id: power.id,
                name: "Power".to_owned(),
                count: 2
            },
        ]
    );

    // Location + nested + search + OR field filter
    let scoped: Vec<TagCount> = get(&format!(
        "tags/counts?location={}&nested=true&q=saw&archived=include&field=brand%3DBrewLab&field=brand%3DApexTools",
        garage.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(
        scoped,
        [
            TagCount {
                id: corded.id,
                name: "corded".to_owned(),
                count: 2
            },
            TagCount {
                id: power.id,
                name: "Power".to_owned(),
                count: 1
            },
        ]
    );

    // Tag filtering with tag_mode=any vs default all
    let any_tag: Vec<TagCount> = get(&format!(
        "tags/counts?tag={}&tag={}&tag_mode=any",
        battery.id.0, corded.id.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(
        any_tag,
        [
            TagCount {
                id: battery.id,
                name: "Battery".to_owned(),
                count: 2
            },
            TagCount {
                id: power.id,
                name: "Power".to_owned(),
                count: 2
            },
            TagCount {
                id: corded.id,
                name: "corded".to_owned(),
                count: 1
            },
        ]
    );
    let all_tags: Vec<TagCount> = get(&format!(
        "tags/counts?tag={}&tag={}",
        battery.id.0, corded.id.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert!(all_tags.is_empty());

    // Blank q returns empty list
    let blank_q: Vec<TagCount> = get("tags/counts?q=%20%20").await.json().await.unwrap();
    assert!(blank_q.is_empty());

    // Validation and error handling
    let long_q = format!("q={}", "a".repeat(MAX_SEARCH_QUERY_LEN + 1));
    let too_many_tags = "tag=1&".repeat(21);
    for (query, status, code) in [
        ("nested=true", 422, "validation"),
        ("location=999", 404, "not_found"),
        ("tag=999", 404, "not_found"),
        ("field=unknown%3D1", 422, "validation"),
        (long_q.as_str(), 422, "validation"),
        (too_many_tags.as_str(), 422, "validation"),
        ("unknown=1", 400, "invalid_request"),
        ("tag_mode=invalid", 400, "invalid_request"),
    ] {
        problem(get(&format!("tags/counts?{query}")).await, status, code).await;
    }
}
