mod common;

use common::{mcp, service};
use prince_inventory_core::{
    Comment, CommentAuthor, CommentId, CommentTarget, DeleteMode, ItemDraft, ItemId, LocationDraft,
    LocationId, MAX_COMMENT_LEN, PageRequest, PersonId, Scope, ValidationError,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Entity, Service, ServiceError};
use serde_json::json;

#[tokio::test]
async fn creates_lists_edits_and_deletes_comments_on_items_and_locations() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Shelf"))
        .await
        .unwrap();

    let first = service
        .create_comment(CommentTarget::Item(item.id), "  First note\nLine 2  ")
        .await
        .unwrap();
    let second = service
        .create_comment(CommentTarget::Item(item.id), "Second note")
        .await
        .unwrap();
    let on_location = service
        .create_comment(CommentTarget::Location(location.id), "Top rack")
        .await
        .unwrap();

    assert_eq!(first.target, CommentTarget::Item(item.id));
    assert_eq!(first.body, "First note\nLine 2");
    assert_eq!(first.created_at, first.updated_at);
    assert_eq!(service.get_comment(first.id).await.unwrap(), first);

    let item_page = service
        .list_comments(
            CommentTarget::Item(item.id),
            PageRequest::new(Some(1), Some(0)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(item_page.total, 2);
    assert_eq!(item_page.items, std::slice::from_ref(&first));

    let item_page_2 = service
        .list_comments(
            CommentTarget::Item(item.id),
            PageRequest::new(Some(10), Some(1)).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(item_page_2.total, 2);
    assert_eq!(item_page_2.items, std::slice::from_ref(&second));

    let loc_page = service
        .list_comments(CommentTarget::Location(location.id), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(loc_page.total, 1);
    assert_eq!(loc_page.items, std::slice::from_ref(&on_location));

    // Unchanged body keeps updated_at untouched.
    let same = service
        .edit_comment(first.id, "  First note\nLine 2  ")
        .await
        .unwrap();
    assert_eq!(same, first);

    // Changed body updates body and updated_at.
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    let edited = service
        .edit_comment(first.id, "Updated note")
        .await
        .unwrap();
    assert_eq!(edited.body, "Updated note");
    assert_eq!(edited.created_at, first.created_at);
    assert!(edited.updated_at > first.updated_at);

    service.delete_comment(first.id).await.unwrap();
    assert!(matches!(
        service.get_comment(first.id).await,
        Err(ServiceError::NotFound {
            entity: Entity::Comment,
            id,
        }) if id == first.id.0
    ));
    let remaining = service
        .list_comments(CommentTarget::Item(item.id), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(remaining.total, 1);
    assert_eq!(remaining.items, [second]);
}

#[tokio::test]
async fn rejects_blank_too_long_and_missing_targets_or_comments() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("Saw")).await.unwrap();
    let comment = service
        .create_comment(CommentTarget::Item(item.id), "Valid")
        .await
        .unwrap();

    for blank in ["", "   \n\t "] {
        assert!(matches!(
            service
                .create_comment(CommentTarget::Item(item.id), blank)
                .await,
            Err(ServiceError::Validation(ValidationError::EmptyComment))
        ));
        assert!(matches!(
            service.edit_comment(comment.id, blank).await,
            Err(ServiceError::Validation(ValidationError::EmptyComment))
        ));
    }

    let too_long = "x".repeat(MAX_COMMENT_LEN + 1);
    assert!(matches!(
        service
            .create_comment(CommentTarget::Item(item.id), &too_long)
            .await,
        Err(ServiceError::Validation(
            ValidationError::CommentTooLong { .. }
        ))
    ));
    assert!(matches!(
        service.edit_comment(comment.id, &too_long).await,
        Err(ServiceError::Validation(
            ValidationError::CommentTooLong { .. }
        ))
    ));

    assert!(matches!(
        service
            .create_comment(CommentTarget::Item(ItemId(99)), "Note")
            .await,
        Err(ServiceError::NotFound {
            entity: Entity::Item,
            id: 99,
        })
    ));
    assert!(matches!(
        service
            .list_comments(
                CommentTarget::Location(LocationId(99)),
                PageRequest::default()
            )
            .await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            id: 99,
        })
    ));
    assert!(matches!(
        service.edit_comment(CommentId(99), "Note").await,
        Err(ServiceError::NotFound {
            entity: Entity::Comment,
            id: 99,
        })
    ));
    assert!(matches!(
        service.delete_comment(CommentId(99)).await,
        Err(ServiceError::NotFound {
            entity: Entity::Comment,
            id: 99,
        })
    ));
}

#[tokio::test]
async fn deleting_item_or_location_cleans_up_its_comments_and_fts_rows() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();

    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Bin"))
        .await
        .unwrap();
    let item_comment = service
        .create_comment(CommentTarget::Item(item.id), "Lent to neighbor")
        .await
        .unwrap();
    let loc_comment = service
        .create_comment(CommentTarget::Location(location.id), "Broken latch")
        .await
        .unwrap();

    service.delete_item(item.id).await.unwrap();
    service
        .delete_location(location.id, DeleteMode::RefuseIfNotEmpty)
        .await
        .unwrap();

    assert!(matches!(
        service.get_comment(item_comment.id).await,
        Err(ServiceError::NotFound {
            entity: Entity::Comment,
            ..
        })
    ));
    assert!(matches!(
        service.get_comment(loc_comment.id).await,
        Err(ServiceError::NotFound {
            entity: Entity::Comment,
            ..
        })
    ));
    let comment_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM comments")
        .fetch_one(&pool)
        .await
        .unwrap();
    let fts_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(comment_rows, 0);
    assert_eq!(fts_rows, 0);
}

#[tokio::test]
async fn sql_delete_triggers_clean_up_polymorphic_comments() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();

    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Bin"))
        .await
        .unwrap();
    service
        .create_comment(CommentTarget::Item(item.id), "Note on item")
        .await
        .unwrap();
    service
        .create_comment(CommentTarget::Location(location.id), "Note on loc")
        .await
        .unwrap();

    sqlx::query("DELETE FROM items WHERE id = ?")
        .bind(item.id.0)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM locations WHERE id = ?")
        .bind(location.id.0)
        .execute(&pool)
        .await
        .unwrap();

    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM comments")
        .fetch_one(&pool)
        .await
        .unwrap();
    let fts_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    assert_eq!(fts_rows, 0);
}

#[tokio::test]
async fn comments_starting_with_nul_pass_the_check_constraint() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();

    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let created = service
        .create_comment(CommentTarget::Item(item.id), "\0note")
        .await
        .unwrap();
    assert_eq!(created.body, "\0note");

    let updated = service.edit_comment(created.id, "\0edited").await.unwrap();
    assert_eq!(updated.body, "\0edited");

    // Blank bodies still fail the database CHECK constraint directly.
    let blank = sqlx::query(
        "INSERT INTO comments (entity_type, entity_id, body) VALUES ('item', ?, '   ')",
    )
    .bind(item.id.0)
    .execute(&pool)
    .await;
    assert!(blank.is_err());
}

#[tokio::test]
async fn a_comment_is_by_whoever_wrote_it_and_stays_theirs() {
    let (base, service, dir) = common::serve().await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query(
        "INSERT INTO users (id, name, name_key, password_hash) VALUES (1, 'Ann', 'ann', 'hash')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let ann = PersonId(1);
    let bo = common::add_person(dir.path(), "Bo").await;
    let anns_key = mcp::key(&service, Scope::Write).await;
    sqlx::query("UPDATE api_keys SET user_id = 1 WHERE name = 'write'")
        .execute(&pool)
        .await
        .unwrap();
    let anns_session = service.start_session_of(ann).await.unwrap();
    let bos_session = service.start_session_of(bo).await.unwrap();
    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Shelf"))
        .await
        .unwrap();
    let client = reqwest::Client::new();
    let on_item = format!("{base}/items/{}/comments", item.id.0);
    let on_location = format!("{base}/locations/{}/comments", location.id.0);
    let anns = Some(CommentAuthor {
        id: ann,
        name: "Ann".to_owned(),
        removed: false,
    });

    let with_session = client
        .post(&on_item)
        .header("cookie", format!("pinv_session={anns_session}"));
    let with_key = client.post(&on_location).bearer_auth(&anns_key);
    let ownerless = common::http().post(&on_item);
    let mut written = Vec::new();
    for request in [with_session, with_key, ownerless] {
        let response = request
            .json(&json!({"body": "Oiled"}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        written.push(response.json::<Comment>().await.unwrap());
    }
    let authors: Vec<_> = written.iter().map(|c| c.author.clone()).collect();
    assert_eq!(authors, [anns.clone(), anns.clone(), None]);

    let edited = client
        .patch(format!("{base}/comments/{}", written[0].id.0))
        .header("cookie", format!("pinv_session={bos_session}"))
        .json(&json!({"body": "Oiled twice"}))
        .send()
        .await
        .unwrap();
    assert_eq!(edited.status(), 200);
    assert_eq!(edited.json::<Comment>().await.unwrap().author, anns);

    sqlx::query("UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let listed = service
        .list_comments(CommentTarget::Item(item.id), PageRequest::default())
        .await
        .unwrap();
    let removed: Vec<_> = listed
        .items
        .iter()
        .map(|c| c.author.as_ref().map(|a| a.removed))
        .collect();
    assert_eq!(removed, [Some(true), None]);
}
