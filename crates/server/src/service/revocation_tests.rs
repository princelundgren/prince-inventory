//! A password reset or a removal between the check of the caller, and of the password where one is
//! asked for, and the write stops the write.
//! Over HTTP the gate and the check refuse such a caller first, so only here can it come between.

use prince_inventory_core::{ApiKeyDraft, ApiKeyId, FilterButtons, PasskeyId, PersonId, Scope};
use sqlx::SqlitePool;
use tempfile::TempDir;
use url::Url;
use webauthn_authenticator_rs::WebauthnAuthenticator as _;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::WebauthnBuilder;
use webauthn_rs::prelude::{AuthenticationResult, Passkey, Uuid};

use super::{Refusal, Service, ServiceError, reset_password};
use crate::db;
use crate::token::digest;

const PASSWORD: &str = "correct horse battery";
const RECOVERY: &str = "ABCDEFGHIJKLMNOP";

#[derive(Debug, Clone, Copy)]
enum Meanwhile {
    Reset,
    Removal,
}

/// Ann, whose password has just been checked, with a session, codes on, one passkey and one API
/// key.
struct Checked {
    service: Service,
    pool: SqlitePool,
    session: String,
    hash: String,
    /// A second passkey, not yet stored, and the ID of a stored one as the browser has it.
    new_passkey: Passkey,
    stored_id: serde_json::Value,
    _dir: TempDir,
}

async fn checked() -> Checked {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();
    service.set_first_password(PASSWORD).await.unwrap();
    // Has not joined, so can be given a link.
    sqlx::query("INSERT INTO users (id, name, name_key) VALUES (2, 'Cleo', 'cleo')")
        .execute(&pool)
        .await
        .unwrap();
    let session = service.start_session().await.unwrap();
    let (stored, stored_id) = passkey();
    let added = service.add_passkey(&session, "phone", "localhost", &stored);
    added.await.unwrap().unwrap();
    sqlx::query("INSERT INTO codes (user_id, secret, last_step) VALUES (1, x'00', 0)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO recovery_codes (code_hash, user_id) VALUES (?, 1)")
        .bind(digest(RECOVERY))
        .execute(&pool)
        .await
        .unwrap();
    let key = ApiKeyDraft {
        name: "kept".to_owned(),
        scope: Scope::Read,
    };
    service.create_api_key(&key).await.unwrap();
    let person = service.session_person(&session).await.unwrap().unwrap();
    let hash = service.verified_password_hash(person.id, PASSWORD).await;
    Checked {
        hash: hash.unwrap().unwrap(),
        service,
        pool,
        session,
        new_passkey: passkey().0,
        stored_id,
        _dir: dir,
    }
}

/// A passkey and its ID in base64.
fn passkey() -> (Passkey, serde_json::Value) {
    let origin = Url::parse("http://localhost").unwrap();
    let webauthn = WebauthnBuilder::new("localhost", &origin).unwrap();
    let webauthn = webauthn.build().unwrap();
    let (options, state) = webauthn
        .start_passkey_registration(Uuid::new_v4(), "Ann", "Ann", None)
        .unwrap();
    let made = SoftPasskey::new(true).do_registration(origin, options);
    let made = made.unwrap();
    let passkey = webauthn.finish_passkey_registration(&made, &state);
    let id = serde_json::to_value(&made).unwrap()["id"].clone();
    (passkey.unwrap(), id)
}

impl Checked {
    async fn then(&self, meanwhile: Meanwhile) {
        match meanwhile {
            Meanwhile::Reset => {
                reset_password(&self.pool, None, "the new password")
                    .await
                    .unwrap();
            }
            // By hand, so that the sessions and credentials are all still there.
            Meanwhile::Removal => {
                sqlx::query("UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z'")
                    .execute(&self.pool)
                    .await
                    .unwrap();
            }
        }
    }

    /// Every stored credential, to see that a refused write left them alone.
    async fn stored(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT 'session ' || token_hash FROM sessions \
             UNION ALL SELECT 'link ' || token_hash FROM join_links \
             UNION ALL SELECT 'password ' || coalesce(password_hash, '-') || ' ' || name FROM users \
             UNION ALL SELECT 'codes ' || last_step || ' ' || wrong_in_a_row FROM codes \
             UNION ALL SELECT 'recovery ' || code_hash FROM recovery_codes \
             UNION ALL SELECT 'passkey ' || name || ' ' || counter FROM passkeys \
             UNION ALL SELECT 'key ' || name FROM api_keys \
             UNION ALL SELECT 'buttons ' || coalesce(filter_buttons, '-') FROM users \
             UNION ALL SELECT 'handle ' || hex(passkey_user_id) FROM users",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

/// Runs `$write` after each kind of change to the account, and expects it to be refused.
macro_rules! refused_after_a_reset_or_removal {
    ($name:ident, |$ann:ident| $write:expr) => {
        #[tokio::test]
        async fn $name() {
            for meanwhile in [Meanwhile::Reset, Meanwhile::Removal] {
                let $ann = checked().await;
                $ann.then(meanwhile).await;
                let before = $ann.stored().await;

                let outcome = $write.await.unwrap();

                assert!(
                    matches!(outcome, Err(Refusal::Stale)),
                    "{meanwhile:?} did not stop it"
                );
                assert_eq!($ann.stored().await, before, "{meanwhile:?}");
            }
        }
    };
}

refused_after_a_reset_or_removal!(no_sign_in_with_the_password, |ann| ann
    .service
    .start_session_for(PersonId(1), &ann.hash, Some(RECOVERY)));

refused_after_a_reset_or_removal!(no_code_is_used_for_a_new_secret, |ann| ann
    .service
    .spend_code(&ann.session, Some(RECOVERY)));

refused_after_a_reset_or_removal!(no_codes_are_turned_on, |ann| ann.service.turn_codes_on(
    &ann.session,
    b"12345678901234567890",
    1
));

refused_after_a_reset_or_removal!(no_recovery_codes_are_replaced, |ann| ann
    .service
    .replace_recovery_codes(&ann.session, Some(RECOVERY)));

refused_after_a_reset_or_removal!(no_codes_are_turned_off, |ann| ann
    .service
    .turn_codes_off(&ann.session, Some(RECOVERY)));

refused_after_a_reset_or_removal!(no_api_key_is_created, |ann| ann
    .service
    .create_api_key_for_session(
        &ann.session,
        Some(RECOVERY),
        &ApiKeyDraft {
            name: "script".to_owned(),
            scope: Scope::Read,
        },
    ));

refused_after_a_reset_or_removal!(no_password_is_changed, |ann| ann.service.change_password(
    &ann.session,
    Some(RECOVERY),
    &ann.hash,
    "battery staple horse"
));

refused_after_a_reset_or_removal!(no_person_is_added, |ann| ann.service.add_person(
    &ann.session,
    Some(RECOVERY),
    "Bo"
));

refused_after_a_reset_or_removal!(nobody_is_removed, |ann| ann
    .service
    .remove_person_for_session(&ann.session, Some(RECOVERY), PersonId(2)));

refused_after_a_reset_or_removal!(no_join_link_is_made, |ann| ann.service.new_join_link(
    &ann.session,
    Some(RECOVERY),
    PersonId(2)
));

#[tokio::test]
async fn nobody_joins_after_a_reset_or_removal_or_once_joined() {
    for meanwhile in [
        "a reset",
        "UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z'",
        "UPDATE users SET password_hash = 'set since'",
        "UPDATE join_links SET expires_at = '2000-01-01T00:00:00.000Z'",
    ] {
        let ann = checked().await;
        let link = ann
            .service
            .new_join_link(&ann.session, Some(RECOVERY), PersonId(2))
            .await
            .unwrap()
            .unwrap();
        match meanwhile {
            "a reset" => ann.then(Meanwhile::Reset).await,
            by_hand => {
                sqlx::query(by_hand).execute(&ann.pool).await.unwrap();
            }
        }
        let before = ann.stored().await;

        let joined = ann.service.join(&link.token, "battery staple horse", None);

        assert_eq!(joined.await.unwrap(), None, "{meanwhile} did not stop it");
        assert_eq!(ann.stored().await, before, "{meanwhile}");
    }
}

#[tokio::test]
async fn no_password_is_changed_after_another_change() {
    let ann = checked().await;
    sqlx::query("UPDATE users SET password_hash = 'replaced since'")
        .execute(&ann.pool)
        .await
        .unwrap();
    let before = ann.stored().await;

    let outcome = ann.service.change_password(
        &ann.session,
        Some(RECOVERY),
        &ann.hash,
        "battery staple horse",
    );

    assert!(matches!(outcome.await.unwrap(), Err(Refusal::Stale)));
    assert_eq!(ann.stored().await, before);
}

#[tokio::test]
async fn nobody_is_renamed_after_a_reset_or_removal() {
    for meanwhile in [Meanwhile::Reset, Meanwhile::Removal] {
        let ann = checked().await;
        ann.then(meanwhile).await;
        let before = ann.stored().await;

        let outcome = ann.service.rename(&ann.session, "Annie").await;

        assert!(
            matches!(outcome, Err(ServiceError::CallerGone)),
            "{meanwhile:?} did not stop it"
        );
        assert_eq!(ann.stored().await, before, "{meanwhile:?}");
    }
}

#[tokio::test]
async fn no_filter_buttons_are_stored_after_a_reset_or_removal() {
    for meanwhile in [Meanwhile::Reset, Meanwhile::Removal] {
        let ann = checked().await;
        ann.then(meanwhile).await;
        let before = ann.stored().await;

        let none = FilterButtons {
            filters: Some(Vec::new()),
        };
        let outcome = ann.service.set_filter_buttons(&ann.session, none).await;

        assert!(
            matches!(outcome, Err(ServiceError::CallerGone)),
            "{meanwhile:?} did not stop it"
        );
        assert_eq!(ann.stored().await, before, "{meanwhile:?}");
    }
}

refused_after_a_reset_or_removal!(no_passkey_is_begun, |ann| async {
    let begun = ann
        .service
        .begin_passkey(&ann.session, Some(RECOVERY), "laptop", "localhost");
    begun.await.map(|outcome| outcome.map(drop))
});

refused_after_a_reset_or_removal!(no_passkey_is_added, |ann| ann.service.add_passkey(
    &ann.session,
    "laptop",
    "localhost",
    &ann.new_passkey
));

refused_after_a_reset_or_removal!(no_passkey_is_removed, |ann| ann
    .service
    .remove_passkey(&ann.session, PasskeyId(1)));

refused_after_a_reset_or_removal!(no_api_key_is_revoked, |ann| ann
    .service
    .revoke_api_key_for_session(&ann.session, ApiKeyId(1)));

#[tokio::test]
async fn no_sign_in_with_a_passkey() {
    for meanwhile in [Meanwhile::Reset, Meanwhile::Removal] {
        let ann = checked().await;
        let signed: AuthenticationResult = serde_json::from_value(serde_json::json!({
            "cred_id": ann.stored_id,
            "needs_update": false,
            "user_verified": true,
            "backup_state": false,
            "backup_eligible": false,
            "counter": 1,
            "extensions": {},
        }))
        .unwrap();
        ann.then(meanwhile).await;
        let before = ann.stored().await;

        let started = ann.service.start_session_with_passkey(&signed).await;

        assert!(started.unwrap().is_none(), "{meanwhile:?} did not stop it");
        assert_eq!(ann.stored().await, before, "{meanwhile:?}");
    }
}

#[tokio::test]
async fn a_removed_persons_passkey_is_not_offered() {
    let ann = checked().await;
    ann.then(Meanwhile::Removal).await;

    let offered = ann.service.credentials("localhost").await.unwrap();

    assert!(offered.is_empty(), "{} offered", offered.len());
    assert!(!ann.service.has_credentials("localhost").await.unwrap());
}
