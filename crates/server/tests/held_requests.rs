//! A write held open while its caller stops being one.

mod common;

use common::{HeldRequest, serve};
use prince_inventory_core::{ApiKeyDraft, AttachmentTarget, ItemDraft, Scope};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, reset_password};
use tempfile::TempDir;

const UNAUTHENTICATED: &str = "HTTP/1.1 401 Unauthorized";

/// The `Cookie` line of a new session.
async fn session(service: &Service) -> String {
    service.set_first_password(common::PASSWORD).await.unwrap();
    let token = service.start_session().await.unwrap();
    format!("Cookie: pinv_session={token}\r\n")
}

/// Ends every session, as the command does.
async fn reset(dir: &TempDir) {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    reset_password(&pool, None, "a new admin password")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_write_whose_session_was_reset_while_held_open_changes_nothing() {
    let (base, service, dir) = serve().await;
    let headers = session(&service).await + "Content-Type: application/json\r\n";
    let held = HeldRequest::open(&base, "POST", "tags", &headers, r#"{"name":"wood"}"#).await;

    reset(&dir).await;

    assert_eq!(held.send_body().await, UNAUTHENTICATED);
    assert_eq!(
        service.list_tags(Default::default()).await.unwrap().total,
        0
    );
}

#[tokio::test]
async fn a_write_whose_key_was_revoked_while_held_open_changes_nothing() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let draft = ApiKeyDraft {
        name: "tablet".to_owned(),
        scope: Scope::Write,
    };
    let key = service.create_api_key(&draft).await.unwrap();
    let headers = format!(
        "Authorization: Bearer {}\r\nContent-Type: application/json\r\n",
        key.token
    );
    let path = format!("items/{}", item.id.0);
    let held = HeldRequest::open(&base, "PATCH", &path, &headers, r#"{"name":"saw"}"#).await;

    service.revoke_api_key(key.key.id).await.unwrap();

    assert_eq!(held.send_body().await, UNAUTHENTICATED);
    assert_eq!(service.get_item(item.id).await.unwrap().name, "drill");
}

#[tokio::test]
async fn an_upload_whose_session_was_reset_while_held_open_stores_nothing() {
    let (base, service, dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let headers = session(&service).await + "Content-Type: text/plain\r\n";
    let path = format!("items/{}/attachments?filename=a", item.id.0);
    let held = HeldRequest::open(&base, "POST", &path, &headers, "abc").await;

    reset(&dir).await;

    assert_eq!(held.send_body().await, UNAUTHENTICATED);
    let target = AttachmentTarget::Item(item.id);
    let stored = service.list_attachments(target, Default::default()).await;
    assert_eq!(stored.unwrap().total, 0);
}

#[tokio::test]
async fn a_key_requested_with_a_session_that_ended_is_not_created() {
    let (base, service, dir) = serve().await;
    let headers = session(&service).await + "Content-Type: application/json\r\n";
    // The password after the reset, so that only the ended session refuses this.
    let body = r#"{"name":"intruder","scope":"manage","password":"a new admin password"}"#;
    let held = HeldRequest::open(&base, "POST", "api-keys", &headers, body).await;

    reset(&dir).await;

    assert_eq!(held.send_body().await, UNAUTHENTICATED);
    let keys = service.list_api_keys().await.unwrap();
    let names: Vec<&str> = keys.iter().map(|key| key.name.as_str()).collect();
    assert_eq!(names, ["test suite"]);
}
