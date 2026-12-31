//! Adding people over HTTP, and the one-time link they join by.

#[path = "common/codes.rs"]
mod codes;
mod common;

use codes::{SECRET, app_code, turn_codes_on, wrong_code};
use common::{PASSWORD, add_person, problem, serve};
use prince_inventory_core::{ItemDraft, MAX_ARCHIVE_PEOPLE};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, remove_person_named, reset_password};
use reqwest::{Client, Response, header};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tempfile::TempDir;

/// A server of Ann, with a session.
struct Household {
    base: String,
    service: Service,
    dir: TempDir,
    pool: SqlitePool,
    cookie: String,
}

async fn household() -> Household {
    let (base, service, dir) = serve().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    let cookie = format!("pinv_session={}", service.start_session().await.unwrap());
    Household {
        base,
        service,
        dir,
        pool,
        cookie,
    }
}

impl Household {
    async fn post(&self, path: &str, body: Value) -> Response {
        let request = Client::new().post(format!("{}/{path}", self.base));
        let request = request.header(header::COOKIE, &self.cookie);
        request.json(&body).send().await.unwrap()
    }

    async fn add(&self, name: &str) -> Response {
        let body = json!({ "name": name, "password": PASSWORD });
        self.post("people", body).await
    }

    async fn people(&self) -> Value {
        let request = Client::new().get(format!("{}/people", self.base));
        let listed = request.header(header::COOKIE, &self.cookie).send().await;
        let listed = listed.unwrap();
        assert_eq!(listed.status(), 200);
        listed.json().await.unwrap()
    }

    /// The token of a new person's link.
    async fn link_of(&self, name: &str) -> String {
        let link: Value = self.add(name).await.json().await.unwrap();
        link["token"].as_str().unwrap().to_owned()
    }

    async fn expire_links(&self) {
        sqlx::query("UPDATE join_links SET expires_at = '2000-01-01T00:00:00.000Z'")
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// As the join page asks, with no session.
    async fn join_name(&self, token: &str) -> Response {
        let request = Client::new().post(format!("{}/auth/join/name", self.base));
        let body = json!({ "token": token });
        request.json(&body).send().await.unwrap()
    }

    /// Joins from a browser that holds `cookie`.
    async fn join(&self, token: &str, password: &str, cookie: &str) -> Response {
        let request = Client::new().post(format!("{}/auth/join", self.base));
        let request = request.header(header::COOKIE, cookie);
        let body = json!({ "token": token, "password": password });
        request.json(&body).send().await.unwrap()
    }

    async fn links(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM join_links")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn an_added_person_is_listed_as_not_joined_and_gets_a_link_for_a_day() {
    let home = household().await;

    let added = home.add("  Bo ").await;

    assert_eq!(added.status(), 201);
    assert_eq!(added.headers()[header::LOCATION], "/api/v1/people/2");
    let link: Value = added.json().await.unwrap();
    assert_eq!(link["person"], json!({ "id": 2, "name": "Bo" }));
    assert_eq!(link["token"].as_str().unwrap().len(), 64);
    let (stored, hours): (String, f64) = sqlx::query_as(
        "SELECT token_hash, (julianday(expires_at) - julianday('now')) * 24 FROM join_links",
    )
    .fetch_one(&home.pool)
    .await
    .unwrap();
    assert_ne!(stored, link["token"].as_str().unwrap());
    assert!(hours > 23.9 && hours <= 24.0, "{hours}");
    assert_eq!(
        home.people().await,
        json!([
            { "id": 1, "name": "Ann", "joined": true },
            { "id": 2, "name": "Bo", "joined": false },
        ])
    );
}

#[tokio::test]
async fn adding_takes_the_password_and_while_codes_are_on_a_code() {
    let home = household().await;
    let wrong = json!({ "name": "Bo", "password": "incorrect horse" });
    problem(home.post("people", wrong).await, 401, "wrong_password").await;
    turn_codes_on(home.dir.path(), &[]).await;
    problem(home.add("Bo").await, 401, "code_required").await;
    let body = |code: String| json!({ "name": "Bo", "password": PASSWORD, "code": code });
    let refused = home.post("people", body(wrong_code(SECRET))).await;
    problem(refused, 401, "wrong_code").await;
    assert_eq!(home.people().await.as_array().unwrap().len(), 1);
    assert_eq!(home.links().await, 0);

    let added = home.post("people", body(app_code(SECRET, 0))).await;

    assert_eq!(added.status(), 201);
}

#[tokio::test]
async fn a_name_is_taken_also_by_a_removed_person() {
    let home = household().await;
    add_person(home.dir.path(), "Cleo").await;
    remove_person_named(&home.pool, "Cleo").await.unwrap();

    for name in ["ann", "CLEO"] {
        problem(home.add(name).await, 409, "conflict").await;
    }
    problem(home.add("  ").await, 422, "validation").await;

    assert_eq!(home.people().await.as_array().unwrap().len(), 1);
    assert_eq!(home.links().await, 0);
}

#[tokio::test]
async fn a_21st_person_who_is_not_removed_is_refused() {
    let home = household().await;
    for number in 2..=19 {
        add_person(home.dir.path(), &format!("Person {number}")).await;
    }
    assert_eq!(home.add("Bo").await.status(), 201);

    problem(home.add("Cleo").await, 409, "conflict").await;
    remove_person_named(&home.pool, "Person 2").await.unwrap();

    assert_eq!(home.add("Cleo").await.status(), 201);
}

#[tokio::test]
async fn nobody_is_added_past_what_an_export_can_list_removed_people_included() {
    let home = household().await;
    // Ann and these make one person less than an export can list.
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < ? - 1) \
         INSERT INTO users (name, name_key, removed_at) \
         SELECT 'Gone ' || i, 'gone ' || i, '2030-01-01T00:00:00.000Z' FROM n",
    )
    .bind(MAX_ARCHIVE_PEOPLE as i64)
    .execute(&home.pool)
    .await
    .unwrap();
    assert_eq!(home.add("Bo").await.status(), 201);

    problem(home.add("Cleo").await, 409, "conflict").await;

    assert_eq!(home.links().await, 1);
}

/// Asks `home` to remove the person `id`, as the session of `cookie`.
async fn remove(home: &Household, cookie: &str, id: i64) -> Response {
    let request = Client::new().post(format!("{}/people/{id}/remove", home.base));
    let request = request.header(header::COOKIE, cookie);
    let body = json!({ "password": PASSWORD });
    request.json(&body).send().await.unwrap()
}

/// Bo, who signs in with Ann's password, and the cookie of a session of theirs.
async fn joined_bo(home: &Household) -> String {
    let bo = add_person(home.dir.path(), "Bo").await;
    let token = home.service.start_session_of(bo).await.unwrap();
    format!("pinv_session={token}")
}

#[tokio::test]
async fn removing_takes_the_password_again_and_while_codes_are_on_a_code() {
    let home = household().await;
    joined_bo(&home).await;
    let wrong = json!({ "password": "incorrect horse" });
    let refused = home.post("people/2/remove", wrong).await;
    problem(refused, 401, "wrong_password").await;
    turn_codes_on(home.dir.path(), &[]).await;
    let refused = remove(&home, &home.cookie, 2).await;
    problem(refused, 401, "code_required").await;
    assert_eq!(home.people().await.as_array().unwrap().len(), 2);

    let body = json!({ "password": PASSWORD, "code": app_code(SECRET, 0) });
    let removed = home.post("people/2/remove", body).await;

    assert_eq!(removed.status(), 204);
    assert_eq!(home.people().await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn nobody_removes_themselves_and_only_a_person_there_is_removed() {
    let home = household().await;
    joined_bo(&home).await;

    problem(remove(&home, &home.cookie, 1).await, 409, "conflict").await;
    problem(remove(&home, &home.cookie, 3).await, 404, "not_found").await;
    assert_eq!(remove(&home, &home.cookie, 2).await.status(), 204);
    problem(remove(&home, &home.cookie, 2).await, 409, "conflict").await;

    assert_eq!(home.people().await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn two_who_remove_each_other_at_the_same_moment_leave_one() {
    let home = household().await;
    let bo = joined_bo(&home).await;

    let (by_ann, by_bo) = tokio::join!(remove(&home, &home.cookie, 2), remove(&home, &bo, 1));

    let mut statuses = [by_ann.status().as_u16(), by_bo.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [204, 401]);
    let left = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users WHERE removed_at IS NULL")
        .fetch_one(&home.pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}

#[tokio::test]
async fn a_removed_persons_session_and_api_key_stop_at_once() {
    let home = household().await;
    let bo = joined_bo(&home).await;
    let request = Client::new().post(format!("{}/api-keys", home.base));
    let body = json!({ "name": "script", "scope": "read", "password": PASSWORD });
    let request = request.header(header::COOKIE, &bo).json(&body);
    let key: Value = request.send().await.unwrap().json().await.unwrap();
    let items = || Client::new().get(format!("{}/items", home.base));
    let by_session = || items().header(header::COOKIE, &bo);
    let by_key = || items().bearer_auth(key["token"].as_str().unwrap());
    assert_eq!(by_session().send().await.unwrap().status(), 200);
    assert_eq!(by_key().send().await.unwrap().status(), 200);

    assert_eq!(remove(&home, &home.cookie, 2).await.status(), 204);

    assert_eq!(by_session().send().await.unwrap().status(), 401);
    assert_eq!(by_key().send().await.unwrap().status(), 401);
}

#[tokio::test]
async fn the_comments_of_a_removed_person_say_they_are_removed() {
    let home = household().await;
    let bo = joined_bo(&home).await;
    let item = home.service.create_item(&ItemDraft::new("Drill")).await;
    let path = format!("items/{}/comments", item.unwrap().id.0);
    let request = Client::new().post(format!("{}/{path}", home.base));
    let request = request.header(header::COOKIE, &bo);
    let added = request.json(&json!({ "body": "New chuck" })).send().await;
    assert_eq!(added.unwrap().status(), 201);

    assert_eq!(remove(&home, &home.cookie, 2).await.status(), 204);

    let request = Client::new().get(format!("{}/{path}", home.base));
    let listed = request.header(header::COOKIE, &home.cookie).send().await;
    let listed: Value = listed.unwrap().json().await.unwrap();
    assert_eq!(
        listed["items"][0]["author"],
        json!({ "id": 2, "name": "Bo", "removed": true })
    );
}

#[tokio::test]
async fn a_removed_person_who_never_joined_or_wrote_is_gone() {
    let home = household().await;
    assert_eq!(home.add("Bo").await.status(), 201);

    assert_eq!(remove(&home, &home.cookie, 2).await.status(), 204);

    let stored = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(&home.pool)
        .await
        .unwrap();
    assert_eq!(stored, 1);
    assert_eq!(home.add("Bo").await.status(), 201);
}

#[tokio::test]
async fn removing_a_person_ends_their_link_and_those_they_made() {
    let home = household().await;
    let bos = home.link_of("Bo").await;
    let cleo = add_person(home.dir.path(), "Cleo").await;
    let token = home.service.start_session_of(cleo).await.unwrap();
    let request = Client::new().post(format!("{}/people", home.base));
    let request = request.header(header::COOKIE, format!("pinv_session={token}"));
    let body = json!({ "name": "Dee", "password": PASSWORD });
    let dees: Value = request
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(remove(&home, &home.cookie, cleo.0).await.status(), 204);
    let dees = home.join(dees["token"].as_str().unwrap(), BOS_PASSWORD, "");
    problem(dees.await, 401, "join_link_invalid").await;
    assert_eq!(remove(&home, &home.cookie, 2).await.status(), 204);

    problem(home.join_name(&bos).await, 401, "join_link_invalid").await;
}

#[tokio::test]
async fn a_password_reset_ends_every_link() {
    let home = household().await;
    assert_eq!(home.add("Bo").await.status(), 201);

    reset_password(&home.pool, Some("Ann"), PASSWORD)
        .await
        .unwrap();

    assert_eq!(home.links().await, 0);
}

#[tokio::test]
async fn a_new_link_takes_the_password_again_and_replaces_the_old_one() {
    let home = household().await;
    let first: Value = home.add("Bo").await.json().await.unwrap();
    let wrong = json!({ "password": "incorrect horse" });
    let refused = home.post("people/2/join-link", wrong).await;
    problem(refused, 401, "wrong_password").await;

    let again = home
        .post("people/2/join-link", json!({ "password": PASSWORD }))
        .await;

    assert_eq!(again.status(), 200);
    let again: Value = again.json().await.unwrap();
    assert_eq!(again["person"], first["person"]);
    assert_ne!(again["token"], first["token"]);
    assert_eq!(home.links().await, 1);
}

#[tokio::test]
async fn nobody_who_has_joined_or_been_removed_gets_a_link() {
    let home = household().await;
    add_person(home.dir.path(), "Bo").await;
    add_person(home.dir.path(), "Cleo").await;
    remove_person_named(&home.pool, "Cleo").await.unwrap();
    let link = |id: i64| format!("people/{id}/join-link");

    for id in [1, 2, 3] {
        let refused = home.post(&link(id), json!({ "password": PASSWORD })).await;
        problem(refused, 409, "conflict").await;
    }
    let unknown = home.post(&link(4), json!({ "password": PASSWORD })).await;
    problem(unknown, 404, "not_found").await;

    assert_eq!(home.links().await, 0);
}

#[tokio::test]
async fn a_working_link_names_its_person_and_stays_usable() {
    let home = household().await;
    let token = home.link_of("Bo").await;

    for _ in 0..2 {
        let answer = home.join_name(&token).await;
        assert_eq!(answer.status(), 200);
        assert_eq!(
            answer.json::<Value>().await.unwrap(),
            json!({ "name": "Bo" })
        );
    }
}

#[tokio::test]
async fn an_unknown_expired_or_replaced_link_names_nobody() {
    let home = household().await;
    let replaced = home.link_of("Bo").await;
    let again = json!({ "password": PASSWORD });
    let again = home.post("people/2/join-link", again).await;
    let current = again.json::<Value>().await.unwrap()["token"].clone();
    let current = current.as_str().unwrap();
    let refused = async |token: &str| {
        let answer = home.join_name(token).await;
        problem(answer, 401, "join_link_invalid").await.detail
    };

    let unknown = refused("not a token").await;
    assert_eq!(refused(&replaced).await, unknown);
    home.expire_links().await;
    assert_eq!(refused(current).await, unknown);
}

const BOS_PASSWORD: &str = "battery staple horse";

#[tokio::test]
async fn joining_signs_in_as_that_person_and_ends_the_session_the_browser_had() {
    let home = household().await;
    let token = home.link_of("Bo").await;

    let joined = home.join(&token, BOS_PASSWORD, &home.cookie).await;

    assert_eq!(joined.status(), 204);
    let cookie = joined.headers()[header::SET_COOKIE].to_str().unwrap();
    let (_, session) = cookie.split(';').next().unwrap().split_once('=').unwrap();
    let person = home.service.session_person(session).await.unwrap();
    assert_eq!(person.unwrap().name, "Bo");
    let (_, old) = home.cookie.split_once('=').unwrap();
    assert!(!home.service.session_is_valid(old).await.unwrap());
    let log_in = json!({ "name": "Bo", "password": BOS_PASSWORD });
    assert_eq!(home.post("auth/login", log_in).await.status(), 204);
    let again = home.join(&token, "another password", "").await;
    problem(again, 401, "join_link_invalid").await;
}

#[tokio::test]
async fn an_expired_or_replaced_link_does_not_join() {
    let home = household().await;
    let replaced = home.link_of("Bo").await;
    let again = json!({ "password": PASSWORD });
    let again = home.post("people/2/join-link", again).await;
    let current = again.json::<Value>().await.unwrap()["token"].clone();
    let current = current.as_str().unwrap();

    let refused = home.join(&replaced, BOS_PASSWORD, "").await;
    problem(refused, 401, "join_link_invalid").await;
    home.expire_links().await;
    let refused = home.join(current, BOS_PASSWORD, "").await;
    problem(refused, 401, "join_link_invalid").await;

    assert_eq!(home.people().await[1]["joined"], false);
}

#[tokio::test]
async fn a_refused_password_leaves_the_link_usable() {
    let home = household().await;
    let token = home.link_of("Bo").await;

    let short = home.join(&token, "too short", "").await;
    problem(short, 422, "validation").await;
    let large = home.join(&token, &"a".repeat(8 * 1024), "").await;
    problem(large, 413, "payload_too_large").await;

    assert_eq!(home.join(&token, BOS_PASSWORD, "").await.status(), 204);
}

#[tokio::test]
async fn a_link_joins_once_when_used_twice_at_the_same_moment() {
    let home = household().await;
    let token = home.link_of("Bo").await;

    let (first, second) = tokio::join!(
        home.join(&token, BOS_PASSWORD, ""),
        home.join(&token, "another password", ""),
    );

    let mut statuses = [first.status().as_u16(), second.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [204, 401]);
}
