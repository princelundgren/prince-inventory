//! Each session, code, passkey and API key belongs to one person.

#[path = "common/codes.rs"]
mod codes;
mod common;
#[path = "common/passkeys.rs"]
mod passkeys;

use codes::{SECRET, app_code, turn_codes_on, turn_codes_on_for, wrong_code};
use common::{PASSWORD, add_person, problem};
use passkeys::{
    Device, Site, add_passkey, options, passkeys as listed, post, send, serve, sign_in,
    start_adding,
};
use prince_inventory_core::{Person, PersonId};
use prince_inventory_server::db;
use prince_inventory_server::service::Service;
use reqwest::{Client, Response, header};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tempfile::TempDir;

const ANN: PersonId = PersonId(1);
const ANNS_RECOVERY: &str = "ABCDEFGHIJKLMNOP";
const BOS_RECOVERY: &str = "QRSTUVWXYZ234567";

/// A server of Ann, the first person, and Bo, each with a session.
struct Household {
    base: String,
    site: Site,
    service: Service,
    dir: TempDir,
    pool: SqlitePool,
    bo: PersonId,
    anns_cookie: String,
    bos_cookie: String,
}

async fn household() -> Household {
    let (base, service, dir) = serve().await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query("UPDATE users SET name = 'Ann', name_key = 'ann' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    let anns_cookie = cookie(&service, ANN).await;
    let bos_cookie = cookie(&service, bo).await;
    Household {
        base,
        site: Site::public(),
        service,
        dir,
        pool,
        bo,
        anns_cookie,
        bos_cookie,
    }
}

async fn cookie(service: &Service, person: PersonId) -> String {
    let token = service.start_session_of(person).await.unwrap();
    format!("pinv_session={token}")
}

async fn is_signed_in(service: &Service, cookie: &str) -> bool {
    let token = cookie.strip_prefix("pinv_session=").unwrap();
    service.session_is_valid(token).await.unwrap()
}

impl Household {
    async fn post(&self, path: &str, cookie: &str, body: Value) -> Response {
        send(post(&self.base, path, &self.site, cookie), &body).await
    }

    async fn log_in(&self, code: &str) -> Response {
        let body = json!({ "name": "Ann", "password": PASSWORD, "code": code });
        self.post("auth/login", "", body).await
    }

    /// The secret of a new authenticator app of the session's person.
    async fn start_codes(&self, cookie: &str, code: Option<&str>) -> Value {
        let body = json!({ "password": PASSWORD, "code": code });
        let started = self.post("auth/codes/start", cookie, body).await;
        assert_eq!(started.status(), 200);
        started.json().await.unwrap()
    }

    async fn confirm_codes(&self, cookie: &str, started: &Value) -> Response {
        let secret = started["secret"].as_str().unwrap();
        let secret = totp_rs::Secret::try_from_base32(secret).unwrap();
        let body = json!({ "code": app_code(secret.as_bytes(), 0) });
        self.post("auth/codes", cookie, body).await
    }

    async fn create_key(&self, cookie: &str, name: &str) -> Value {
        let body = json!({ "name": name, "scope": "read", "password": PASSWORD });
        let created = self.post("api-keys", cookie, body).await;
        assert_eq!(created.status(), 201);
        created.json().await.unwrap()
    }

    async fn delete(&self, path: String, cookie: &str) -> Response {
        let request = Client::new().delete(format!("{}/{path}", self.base));
        let request = request
            .header(header::HOST, &self.site.host)
            .header(header::ORIGIN, &self.site.origin)
            .header(header::COOKIE, cookie);
        request.send().await.unwrap()
    }

    async fn wrong_in_a_row(&self, person: PersonId) -> i64 {
        sqlx::query_scalar("SELECT wrong_in_a_row FROM codes WHERE user_id = ?")
            .bind(person.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn turning_codes_on_touches_only_ones_own() {
    let home = household().await;
    let (ann, bo) = (&home.anns_cookie, &home.bos_cookie);
    let (base, site) = (&home.base, &home.site);
    add_passkey(base, site, ann, &mut Device::new(), "tablet").await;
    add_passkey(base, site, bo, &mut Device::new(), "laptop").await;
    home.create_key(ann, "ann script").await;
    home.create_key(bo, "bo script").await;
    let anns_other = cookie(&home.service, ANN).await;
    let bos_secret = home.start_codes(bo, None).await;
    let anns_secret = home.start_codes(ann, None).await;

    let on = home.confirm_codes(ann, &anns_secret).await;

    assert_eq!(on.status(), 200);
    let on: Value = on.json().await.unwrap();
    assert_eq!(on["passkeys"], json!(["tablet"]));
    assert_eq!(on["api_keys"], json!(["ann script"]));
    assert!(!is_signed_in(&home.service, ann).await);
    assert!(!is_signed_in(&home.service, &anns_other).await);
    assert!(is_signed_in(&home.service, bo).await);
    assert!(!home.service.codes_state(home.bo).await.unwrap().on);
    assert!(home.service.codes_state(ANN).await.unwrap().on);
    // Bo's new secret still waits for him.
    let bos_on = home.confirm_codes(bo, &bos_secret).await;
    assert_eq!(bos_on.status(), 200);
}

#[tokio::test]
async fn one_persons_codes_are_not_anothers() {
    let home = household().await;
    turn_codes_on(home.dir.path(), &[ANNS_RECOVERY]).await;
    turn_codes_on_for(home.dir.path(), home.bo, &[BOS_RECOVERY]).await;

    let wrong = home.log_in(&wrong_code(SECRET)).await;
    problem(wrong, 401, "wrong_code").await;
    let borrowed = home.log_in(BOS_RECOVERY).await;
    problem(borrowed, 401, "wrong_code").await;

    assert_eq!(home.wrong_in_a_row(ANN).await, 1);
    assert_eq!(home.wrong_in_a_row(home.bo).await, 0);
    let bos = home.service.codes_state(home.bo).await.unwrap();
    assert_eq!((bos.on, bos.recovery_codes_left), (true, 1));
}

#[tokio::test]
async fn replacing_and_turning_off_codes_keeps_anothers() {
    let home = household().await;
    turn_codes_on(home.dir.path(), &[ANNS_RECOVERY]).await;
    turn_codes_on_for(home.dir.path(), home.bo, &[BOS_RECOVERY]).await;
    let body = json!({ "password": PASSWORD, "code": app_code(SECRET, 0) });

    let replaced = home
        .post("auth/codes/recovery", &home.anns_cookie, body)
        .await;
    assert_eq!(replaced.status(), 200);
    let body = json!({ "password": PASSWORD, "code": app_code(SECRET, 1) });
    let off = home.post("auth/codes/off", &home.anns_cookie, body).await;

    assert_eq!(off.status(), 204);
    assert!(!home.service.codes_state(ANN).await.unwrap().on);
    let bos = home.service.codes_state(home.bo).await.unwrap();
    assert_eq!((bos.on, bos.recovery_codes_left), (true, 1));
}

#[tokio::test]
async fn codes_are_told_to_their_owner() {
    let home = household().await;
    turn_codes_on_for(home.dir.path(), home.bo, &[BOS_RECOVERY]).await;

    for (cookie, on) in [(&home.anns_cookie, false), (&home.bos_cookie, true)] {
        let request = Client::new().get(format!("{}/auth/codes", home.base));
        let answer = request.header(header::COOKIE, cookie).send().await;
        let answer: Value = answer.unwrap().json().await.unwrap();
        assert_eq!(answer["on"], on);
    }
}

#[tokio::test]
async fn the_authenticator_app_names_the_account_after_the_person() {
    let home = household().await;
    // A colon separates issuer from account in the address, so the app is shown a space.
    let cy = add_person(home.dir.path(), "Cy:2").await;
    let cys_cookie = cookie(&home.service, cy).await;

    for (cookie, account) in [(&home.bos_cookie, "Bo"), (&cys_cookie, "Cy%202")] {
        let started = home.start_codes(cookie, None).await;
        let url = started["url"].as_str().unwrap();
        let prefix = format!("otpauth://totp/PrinceInventory:{account}?");
        assert!(url.starts_with(&prefix), "{url}");
    }
}

#[tokio::test]
async fn passkeys_and_their_names_are_each_persons_own() {
    let home = household().await;
    let (base, site) = (&home.base, &home.site);
    let (ann, bo) = (&home.anns_cookie, &home.bos_cookie);
    let anns = add_passkey(base, site, ann, &mut Device::new(), "phone").await;
    let bos = add_passkey(base, site, bo, &mut Device::new(), "phone").await;
    assert_eq!(listed(base, ann).await, std::slice::from_ref(&anns));
    assert_eq!(listed(base, bo).await, std::slice::from_ref(&bos));

    let bos_path = format!("auth/passkeys/{}", bos["id"]);
    problem(home.delete(bos_path, ann).await, 404, "not_found").await;
    assert!(is_signed_in(&home.service, ann).await);
    let anns_path = format!("auth/passkeys/{}", anns["id"]);
    let removed = home.delete(anns_path, ann).await;

    assert_eq!(removed.status(), 204);
    assert!(is_signed_in(&home.service, bo).await);
    assert_eq!(listed(base, bo).await, [bos]);
}

#[tokio::test]
async fn each_person_has_room_for_20_passkeys() {
    let home = household().await;
    for n in 0..20_i64 {
        sqlx::query(
            "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
             VALUES (1, ?, 'other.example.com', ?, '{}')",
        )
        .bind(format!("filler {n}"))
        .bind(n.to_le_bytes().as_slice())
        .execute(&home.pool)
        .await
        .unwrap();
    }

    let full = start_adding(&home.base, &home.site, &home.anns_cookie, "one more", None).await;
    let room = start_adding(&home.base, &home.site, &home.bos_cookie, "filler 0", None).await;

    problem(full, 409, "conflict").await;
    assert_eq!(room.status(), 200);
}

#[tokio::test]
async fn a_device_is_asked_for_the_persons_own_passkey() {
    let home = household().await;
    let (base, site) = (&home.base, &home.site);
    let mut device = Device::new();
    add_passkey(base, site, &home.anns_cookie, &mut device, "tablet").await;

    let anns = options(start_adding(base, site, &home.anns_cookie, "two", None).await).await;
    let bos = options(start_adding(base, site, &home.bos_cookie, "two", None).await).await;

    assert_eq!(
        (&anns["user"]["name"], &bos["user"]["name"]),
        (&json!("Ann"), &json!("Bo"))
    );
    assert_eq!(bos["user"]["displayName"], "Bo");
    assert_ne!(anns["user"]["id"], bos["user"]["id"]);
    assert_eq!(anns["excludeCredentials"].as_array().unwrap().len(), 1);
    assert!(
        bos["excludeCredentials"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
}

#[tokio::test]
async fn a_passkey_signs_in_its_owner_and_unlocks_their_codes_only() {
    let home = household().await;
    let mut device = Device::new();
    add_passkey(
        &home.base,
        &home.site,
        &home.bos_cookie,
        &mut device,
        "phone",
    )
    .await;
    turn_codes_on(home.dir.path(), &[]).await;
    turn_codes_on_for(home.dir.path(), home.bo, &[]).await;
    sqlx::query("UPDATE codes SET wrong_in_a_row = 10")
        .execute(&home.pool)
        .await
        .unwrap();

    let signed_in = sign_in(&home.base, &home.site, &mut device).await;

    assert_eq!(signed_in.status(), 204);
    let cookie = signed_in.headers()["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let token = cookie.strip_prefix("pinv_session=").unwrap();
    let person = home.service.session_person(token).await.unwrap();
    let bo = Person {
        id: home.bo,
        name: "Bo".to_owned(),
    };
    assert_eq!(person, Some(bo));
    assert_eq!(home.wrong_in_a_row(home.bo).await, 0);
    assert_eq!(home.wrong_in_a_row(ANN).await, 10);
}

#[tokio::test]
async fn a_key_belongs_to_its_creator_and_anyone_revokes_it() {
    let home = household().await;

    let created = home.create_key(&home.bos_cookie, "bo script").await;

    let owner: i64 = sqlx::query_scalar("SELECT user_id FROM api_keys WHERE name = 'bo script'")
        .fetch_one(&home.pool)
        .await
        .unwrap();
    assert_eq!(owner, home.bo.0);
    let request = Client::new().get(format!("{}/api-keys", home.base));
    let keys = request
        .header(header::COOKIE, &home.anns_cookie)
        .send()
        .await;
    let keys: Vec<Value> = keys.unwrap().json().await.unwrap();
    assert!(keys.iter().any(|key| key["name"] == "bo script"));
    let path = format!("api-keys/{}", created["key"]["id"]);
    assert_eq!(home.delete(path, &home.anns_cookie).await.status(), 204);
}

#[tokio::test]
async fn another_persons_password_confirms_nothing() {
    let home = household().await;
    let hash = password_auth::generate_hash("another horse battery");
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(home.bo.0)
        .execute(&home.pool)
        .await
        .unwrap();
    let cookie = cookie(&home.service, home.bo).await;

    let body = json!({ "password": PASSWORD });
    let refused = home.post("auth/codes/start", &cookie, body).await;

    problem(refused, 401, "wrong_password").await;
}

#[tokio::test]
async fn a_reset_password_leaves_others_codes_and_passkeys() {
    let home = household().await;
    let (base, site) = (&home.base, &home.site);
    add_passkey(base, site, &home.bos_cookie, &mut Device::new(), "phone").await;
    turn_codes_on_for(home.dir.path(), home.bo, &[BOS_RECOVERY]).await;

    prince_inventory_server::service::reset_password(&home.pool, Some("Ann"), "the new password")
        .await
        .unwrap();

    assert_eq!(home.service.passkeys(home.bo).await.unwrap().len(), 1);
    assert!(home.service.codes_state(home.bo).await.unwrap().on);
    assert!(!is_signed_in(&home.service, &home.bos_cookie).await);
}
