//! Codes of an authenticator app, for the tests of the server alone: `pinv`'s tests share the
//! rest of `common`.

#![allow(dead_code)]

use prince_inventory_core::PersonId;
use prince_inventory_server::db;
use sha2::{Digest, Sha256};

/// The secret of the authenticator app in the tests that turn codes on.
pub const SECRET: &[u8; 20] = b"12345678901234567890";

/// The code an authenticator app with `secret` shows now, or `steps` of 30 seconds from now.
pub fn app_code(secret: &[u8], steps: i64) -> String {
    let totp = totp_rs::Builder::new().with_secret(secret.to_vec());
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let time = now.saturating_add_signed(steps * 30);
    totp.build().unwrap().generate(time).to_string()
}

/// A code that is not the app's now, nor one step before or up to two after, so that it is still
/// wrong if the next step begins before the server checks it.
pub fn wrong_code(secret: &[u8]) -> String {
    let right: Vec<String> = (-1..=2).map(|steps| app_code(secret, steps)).collect();
    let mut codes = (0..).map(|code| format!("{code:06}"));
    codes.find(|code| !right.contains(code)).unwrap()
}

/// Turns codes on for the first person in the database of [`service`], with [`SECRET`] and these
/// recovery codes, written without hyphens.
pub async fn turn_codes_on(dir: &std::path::Path, recovery_codes: &[&str]) {
    turn_codes_on_for(dir, PersonId(1), recovery_codes).await;
}

/// As [`turn_codes_on`], for `person`.
pub async fn turn_codes_on_for(dir: &std::path::Path, person: PersonId, recovery_codes: &[&str]) {
    let url = format!("sqlite://{}", dir.join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query("INSERT INTO codes (user_id, secret, last_step) VALUES (?, ?, 0)")
        .bind(person.0)
        .bind(SECRET.as_slice())
        .execute(&pool)
        .await
        .unwrap();
    for code in recovery_codes {
        let digest: String = Sha256::digest(code)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query("INSERT INTO recovery_codes (code_hash, user_id) VALUES (?, ?)")
            .bind(digest)
            .bind(person.0)
            .execute(&pool)
            .await
            .unwrap();
    }
}
