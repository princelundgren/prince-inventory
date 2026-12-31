mod common;

use common::service;
use prince_inventory_core::ValidationError;
use prince_inventory_server::db;
use prince_inventory_server::service::{ServiceError, reset_password};
use sqlx::SqlitePool;
use tempfile::TempDir;

const PASSWORD: &str = "correct horse battery";

async fn pool(dir: &TempDir) -> SqlitePool {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    db::connect_sqlite(&url).await.unwrap()
}

async fn names(dir: &TempDir) -> Vec<(String, String)> {
    sqlx::query_as("SELECT name, name_key FROM users")
        .fetch_all(&pool(dir).await)
        .await
        .unwrap()
}

async fn stored_hash(dir: &TempDir) -> String {
    sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&pool(dir).await)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_password_is_stored_as_an_argon2id_hash_and_checked() {
    let (service, dir) = service().await;
    assert!(!service.has_password().await.unwrap());
    assert!(!service.check_password(PASSWORD).await.unwrap());

    assert!(service.set_first_password(PASSWORD).await.unwrap());

    assert!(stored_hash(&dir).await.starts_with("$argon2id$"));
    assert!(service.has_password().await.unwrap());
    assert!(service.check_password(PASSWORD).await.unwrap());
    assert!(!service.check_password("incorrect horse").await.unwrap());
}

#[tokio::test]
async fn only_the_first_of_two_passwords_set_at_once_is_kept() {
    let (service, _dir) = service().await;
    let (first, second) = ("first password", "second password");

    let (one, other) = tokio::join!(
        service.set_first_password(first),
        service.set_first_password(second)
    );
    let (one, other) = (one.unwrap(), other.unwrap());

    assert!(one != other, "{one} {other}");
    let (winner, loser) = if one {
        (first, second)
    } else {
        (second, first)
    };
    assert!(service.check_password(winner).await.unwrap());
    assert!(!service.check_password(loser).await.unwrap());
}

#[tokio::test]
async fn a_password_that_breaks_the_length_rule_is_not_set() {
    let (service, _dir) = service().await;

    let refused = service.set_first_password("eleven char").await;

    assert!(matches!(
        refused,
        Err(ServiceError::Validation(ValidationError::PasswordLength))
    ));
    assert!(!service.has_password().await.unwrap());
}

#[tokio::test]
async fn the_first_persons_name_is_trimmed_and_keyed_in_lowercase() {
    let (service, dir) = service().await;

    assert!(service.set_first_person(" Åsa ", PASSWORD).await.unwrap());

    assert_eq!(names(&dir).await, [("Åsa".to_owned(), "åsa".to_owned())]);
}

#[tokio::test]
async fn a_reset_keeps_the_persons_name() {
    let (service, dir) = service().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();

    reset_password(&pool(&dir).await, None, "the new password")
        .await
        .unwrap();

    assert_eq!(names(&dir).await, [("Ann".to_owned(), "ann".to_owned())]);
    assert!(service.check_password("the new password").await.unwrap());
}

#[tokio::test]
async fn a_reset_with_nobody_yet_makes_a_person_named_admin() {
    let (_service, dir) = service().await;

    reset_password(&pool(&dir).await, None, PASSWORD)
        .await
        .unwrap();

    assert_eq!(
        names(&dir).await,
        [("admin".to_owned(), "admin".to_owned())]
    );
}
