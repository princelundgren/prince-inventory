//! Listing people over HTTP.

mod common;

use common::{PASSWORD, add_person, serve};
use prince_inventory_server::db;
use prince_inventory_server::service::remove_person_named;
use reqwest::{Client, header};
use serde_json::{Value, json};

#[tokio::test]
async fn those_not_removed_are_listed_by_name_saying_who_has_joined() {
    let (base, service, dir) = serve().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    add_person(dir.path(), "Cleo").await;
    add_person(dir.path(), "Dee").await;
    remove_person_named(&pool, "Dee").await.unwrap();
    sqlx::query("INSERT INTO users (name, name_key) VALUES ('Bo', 'bo')")
        .execute(&pool)
        .await
        .unwrap();
    let cookie = format!("pinv_session={}", service.start_session().await.unwrap());

    let request = Client::new().get(format!("{base}/people"));
    let listed = request.header(header::COOKIE, cookie).send().await.unwrap();

    assert_eq!(listed.status(), 200);
    let listed: Value = listed.json().await.unwrap();
    assert_eq!(
        listed,
        json!([
            { "id": 1, "name": "Ann", "joined": true },
            { "id": 4, "name": "Bo", "joined": false },
            { "id": 2, "name": "Cleo", "joined": true },
        ])
    );
}
