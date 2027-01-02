//! Each person's choice of the item-list filters that are buttons.

mod common;

use common::{PASSWORD, add_person, problem, serve};
use prince_inventory_core::{MAX_FIELDS_PER_ENTITY, PersonId};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, remove_person_named};
use reqwest::{Client, Response, header};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A server of Ann and Bo, who can both sign in.
struct Household {
    base: String,
    dir: TempDir,
    ann: String,
    bo: String,
}

async fn household() -> Household {
    let (base, service, dir) = serve().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    Household {
        base,
        ann: cookie_of(&service, PersonId(1)).await,
        bo: cookie_of(&service, bo).await,
        dir,
    }
}

async fn cookie_of(service: &Service, person: PersonId) -> String {
    let token = service.start_session_of(person).await.unwrap();
    format!("pinv_session={token}")
}

impl Household {
    fn url(&self) -> String {
        format!("{}/auth/me/filter-buttons", self.base)
    }

    async fn put(&self, cookie: &str, body: &Value) -> Response {
        let request = Client::new().put(self.url()).header(header::COOKIE, cookie);
        request.json(body).send().await.unwrap()
    }

    /// A `put` that the test builds on, so it must succeed.
    async fn set(&self, cookie: &str, body: &Value) {
        assert_eq!(self.put(cookie, body).await.status(), 200);
    }

    async fn buttons(&self, cookie: &str) -> Value {
        let request = Client::new().get(self.url()).header(header::COOKIE, cookie);
        let answer = request.send().await.unwrap();
        assert_eq!(answer.status(), 200);
        answer.json().await.unwrap()
    }
}

#[tokio::test]
async fn the_chosen_filters_are_answered_in_their_order() {
    let home = household().await;
    let chosen = json!({"filters": ["field:voltage", "archived", "tag"]});

    let answer = home.put(&home.ann, &chosen).await;

    assert_eq!(answer.status(), 200);
    assert_eq!(answer.json::<Value>().await.unwrap(), chosen);
    assert_eq!(home.buttons(&home.ann).await, chosen);
}

#[tokio::test]
async fn no_choice_is_null_and_no_buttons_is_an_empty_list() {
    let home = household().await;
    assert_eq!(home.buttons(&home.ann).await, json!({"filters": null}));

    home.set(&home.ann, &json!({"filters": []})).await;
    assert_eq!(home.buttons(&home.ann).await, json!({"filters": []}));

    let reset = home.put(&home.ann, &json!({"filters": null})).await;
    assert_eq!(reset.status(), 200);
    assert_eq!(home.buttons(&home.ann).await, json!({"filters": null}));
}

#[tokio::test]
async fn each_person_has_their_own_choice() {
    let home = household().await;

    home.set(&home.ann, &json!({"filters": ["tag"]})).await;
    assert_eq!(home.buttons(&home.bo).await, json!({"filters": null}));

    home.set(&home.bo, &json!({"filters": ["archived"]})).await;
    assert_eq!(home.buttons(&home.ann).await, json!({"filters": ["tag"]}));
    assert_eq!(
        home.buttons(&home.bo).await,
        json!({"filters": ["archived"]})
    );
}

const BUILT_IN: [&str; 7] = [
    "tag", "archived", "name", "location", "quantity", "created", "updated",
];

/// Every built-in filter and as many field keys as there can be item fields.
fn fullest_choice() -> Vec<String> {
    let fields = (0..MAX_FIELDS_PER_ENTITY).map(|number| format!("field:{number:k>64}"));
    BUILT_IN
        .map(str::to_owned)
        .into_iter()
        .chain(fields)
        .collect()
}

#[tokio::test]
async fn every_filter_there_can_be_is_taken_and_not_one_more() {
    let home = household().await;
    let mut filters = fullest_choice();

    let full = home.put(&home.ann, &json!({ "filters": filters })).await;
    assert_eq!(full.status(), 200);

    filters.push("field:one_more".to_owned());
    let over = home.put(&home.ann, &json!({ "filters": filters })).await;
    problem(over, 422, "validation").await;
}

#[tokio::test]
async fn a_refused_choice_leaves_the_stored_one() {
    let home = household().await;
    let chosen = json!({"filters": ["tag"]});
    home.set(&home.ann, &chosen).await;

    for body in [
        json!({"filters": ["tag", "tag"]}),
        json!({"filters": ["field:a", "field:a"]}),
        json!({"filters": ["colour"]}),
        json!({"filters": ["field:"]}),
        json!({"filters": ["field:Voltage"]}),
        json!({"filters": [format!("field:{}", "a".repeat(65))]}),
        json!({"filters": "tag"}),
        json!({"filters": [], "other": 1}),
        json!({}),
    ] {
        let answer = home.put(&home.ann, &body).await;

        problem(answer, 422, "validation").await;
    }

    assert_eq!(home.buttons(&home.ann).await, chosen);
}

#[tokio::test]
async fn an_api_key_neither_reads_nor_changes_a_choice() {
    let home = household().await;

    let read = common::http().get(home.url()).send().await.unwrap();
    let body = json!({"filters": ["tag"]});
    let write = common::http().put(home.url()).json(&body).send().await;

    problem(read, 403, "insufficient_scope").await;
    problem(write.unwrap(), 403, "insufficient_scope").await;
    assert_eq!(home.buttons(&home.ann).await, json!({"filters": null}));
}

#[tokio::test]
async fn removing_a_person_clears_their_choice() {
    let home = household().await;
    home.set(&home.bo, &json!({"filters": ["tag"]})).await;
    let url = format!(
        "sqlite://{}",
        home.dir.path().join("inventory.db").display()
    );
    let pool = db::connect_sqlite(&url).await.unwrap();

    remove_person_named(&pool, "Bo").await.unwrap();

    let stored: Option<String> =
        sqlx::query_scalar("SELECT filter_buttons FROM users WHERE name = 'Bo'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, None);
}

#[tokio::test]
async fn a_person_from_an_earlier_database_has_made_no_choice() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(12, &pool).await.unwrap();
    sqlx::query("INSERT INTO users (id, name, name_key) VALUES (1, 'Ann', 'ann')")
        .execute(&pool)
        .await
        .unwrap();

    db::migrate(&pool).await.unwrap();

    let stored: Option<String> = sqlx::query_scalar("SELECT filter_buttons FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, None);
}
