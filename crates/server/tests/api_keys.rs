mod common;

use common::service;
use prince_inventory_core::{ApiKeyDraft, ApiKeyId, Scope, ValidationError};
use prince_inventory_server::db;
use prince_inventory_server::service::{Entity, ServiceError};

fn draft(name: &str, scope: Scope) -> ApiKeyDraft {
    ApiKeyDraft {
        name: name.to_owned(),
        scope,
    }
}

#[test]
fn each_scope_includes_the_one_before_it() {
    assert!(Scope::Read < Scope::Write && Scope::Write < Scope::Manage);
}

#[tokio::test]
async fn a_key_has_its_scope_until_it_is_revoked() {
    let (service, _dir) = service().await;
    let other = draft("other", Scope::Read);
    let other = service.create_api_key(&other).await.unwrap().token;
    for scope in [Scope::Read, Scope::Write, Scope::Manage] {
        let created = service
            .create_api_key(&draft(scope.as_str(), scope))
            .await
            .unwrap();
        let token = created.token;
        let secret = token.strip_prefix("pinv_").unwrap();
        assert_eq!(secret.len(), 64);
        assert!(
            secret
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );

        assert_eq!(service.scope_of_api_key(&token).await.unwrap(), Some(scope));
        let last = if token.ends_with('0') { "1" } else { "0" };
        let changed = format!("{}{last}", &token[..token.len() - 1]);
        for wrong in [changed.as_str(), secret, ""] {
            assert_eq!(service.scope_of_api_key(wrong).await.unwrap(), None);
        }
        service.revoke_api_key(created.key.id).await.unwrap();
        assert_eq!(service.scope_of_api_key(&token).await.unwrap(), None);
        let kept = service.scope_of_api_key(&other).await.unwrap();
        assert_eq!(kept, Some(Scope::Read));
    }
}

#[tokio::test]
async fn keys_are_listed_by_name() {
    let (service, _dir) = service().await;
    let tablet = draft("  tablet ", Scope::Read);
    let tablet = service.create_api_key(&tablet).await.unwrap().key;
    let backup = draft("backup", Scope::Manage);
    let backup = service.create_api_key(&backup).await.unwrap().key;

    let listed = service.list_api_keys().await.unwrap();

    assert_eq!(tablet.name, "tablet");
    let [first, second, common] = listed.as_slice() else {
        panic!("{listed:?}");
    };
    assert_eq!([first, second], [&backup, &tablet]);
    assert_eq!(common.name, "test suite");
}

#[tokio::test]
async fn a_name_that_is_taken_or_blank_is_refused() {
    let (service, _dir) = service().await;
    let taken = draft("tablet", Scope::Read);
    service.create_api_key(&taken).await.unwrap();

    let again = service.create_api_key(&taken).await;
    let blank = service.create_api_key(&draft("  ", Scope::Read)).await;

    assert!(matches!(again, Err(ServiceError::Conflict(_))), "{again:?}");
    assert!(matches!(
        blank,
        Err(ServiceError::Validation(ValidationError::EmptyName))
    ));
}

#[tokio::test]
async fn revoking_an_unknown_key_is_not_found() {
    let (service, _dir) = service().await;

    let refused = service.revoke_api_key(ApiKeyId(99)).await;

    assert!(matches!(
        refused,
        Err(ServiceError::NotFound {
            entity: Entity::ApiKey,
            id: 99
        })
    ));
}

#[tokio::test]
async fn the_database_holds_no_token() {
    let (service, dir) = service().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let key = draft("tablet", Scope::Read);
    let key = service.create_api_key(&key).await.unwrap().token;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();

    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT token_hash || ' ' || expires_at FROM sessions \
         UNION ALL SELECT name || ' ' || scope || ' ' || token_hash || ' ' || created_at \
         FROM api_keys WHERE name = 'tablet'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(stored.len(), 2);
    for token in [session.as_str(), key.strip_prefix("pinv_").unwrap()] {
        assert!(stored.iter().all(|row| !row.contains(token)), "{stored:?}");
    }
}

#[tokio::test]
async fn a_new_key_does_not_print_its_token() {
    let (service, _dir) = service().await;

    let new_key = service
        .create_api_key(&draft("tablet", Scope::Read))
        .await
        .unwrap();

    let printed = format!("{new_key:?}");
    assert!(printed.contains("[REDACTED]"), "{printed}");
    let secret = new_key.token.strip_prefix("pinv_").unwrap();
    assert!(!printed.contains(secret), "{printed}");
}
