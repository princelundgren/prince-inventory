pub mod archive;
#[allow(dead_code)]
pub mod mcp;

use std::future::pending;

use prince_inventory_core::{
    EntityType, FieldDraft, FieldKey, FieldType, PersonId, ProblemDetails,
};
use prince_inventory_server::service::Service;
use prince_inventory_server::{
    ConnectionLimits, DEFAULT_MAX_UPLOAD_BYTES, ServerOptions, build_router, db,
};
use reqwest::{Response, header};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// A `manage` API key that every database of [`service`] knows, under the name `test suite`.
#[allow(dead_code)]
pub const TEST_KEY: &str = "pinv_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The admin password of the tests that set one.
#[allow(dead_code)]
pub const PASSWORD: &str = "correct horse battery";

/// An HTTP client that sends [`TEST_KEY`].
#[allow(dead_code)]
pub fn http() -> reqwest::Client {
    let key = format!("Bearer {TEST_KEY}").parse().unwrap();
    let headers = header::HeaderMap::from_iter([(header::AUTHORIZATION, key)]);
    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .unwrap()
}

/// A service on a file database; the directory is removed when dropped.
pub async fn service() -> (Service, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    db::migrate(&pool).await.unwrap();
    let digest: String = Sha256::digest(TEST_KEY)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    sqlx::query(
        "INSERT INTO api_keys (name, scope, token_hash) VALUES ('test suite', 'manage', ?)",
    )
    .bind(digest)
    .execute(&pool)
    .await
    .unwrap();
    let service = Service::open(pool, dir.path().join("attachments")).unwrap();
    (service, dir)
}

/// Adds a person named `name` to the database of [`service`], with the first person's password.
#[allow(dead_code)]
pub async fn add_person(dir: &std::path::Path, name: &str) -> PersonId {
    let url = format!("sqlite://{}", dir.join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO users (name, name_key, password_hash) \
         SELECT ?, ?, password_hash FROM users WHERE id = 1 RETURNING id",
    )
    .bind(name)
    .bind(name.to_lowercase())
    .fetch_one(&pool)
    .await
    .unwrap();
    PersonId(id)
}

/// Adds a field of a type that needs nothing but a name.
#[allow(dead_code)]
pub async fn define(service: &Service, entity: EntityType, key: &str, field_type: FieldType) {
    let draft = FieldDraft::new(key, field_type);
    let key = FieldKey::parse(key).unwrap();
    service.create_field(entity, &key, &draft).await.unwrap();
}

/// The API served on a free port over a fresh database, with its base URL ending in `/api/v1`.
#[allow(dead_code)]
pub async fn serve() -> (String, Service, TempDir) {
    serve_with_upload_limit(DEFAULT_MAX_UPLOAD_BYTES).await
}

/// As [`serve`], taking files of at most `max_upload_bytes`.
#[allow(dead_code)]
pub async fn serve_with_upload_limit(max_upload_bytes: u64) -> (String, Service, TempDir) {
    serve_with(ServerOptions {
        max_upload_bytes,
        ..ServerOptions::default()
    })
    .await
}

/// As [`serve`], with these options.
#[allow(dead_code)]
pub async fn serve_with(options: ServerOptions) -> (String, Service, TempDir) {
    let (service, dir) = service().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let router = build_router(service.clone(), options);
    let limits = ConnectionLimits::default();
    tokio::spawn(prince_inventory_server::serve(
        listener,
        router,
        limits,
        pending(),
    ));
    (base, service, dir)
}

/// Checks that the answer is a problem document with this status and code, and returns it.
#[allow(dead_code)]
pub async fn problem(response: Response, status: u16, code: &str) -> ProblemDetails {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let problem: ProblemDetails = response.json().await.unwrap();
    assert_eq!((problem.status, problem.code.as_str()), (status, code));
    assert_eq!(problem.problem_type, "about:blank");
    problem
}

/// A request whose head has been sent and let in, and whose body has not.
#[allow(dead_code)]
pub struct HeldRequest {
    connection: BufReader<TcpStream>,
    body: String,
}

#[allow(dead_code)]
impl HeldRequest {
    /// Sends the head of `method` on `path` below `base`, with the lines of `headers`, and waits
    /// for the server to ask for the body.
    pub async fn open(base: &str, method: &str, path: &str, headers: &str, body: &str) -> Self {
        let (address, prefix) = base
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let head = format!(
            "{method} /{prefix}/{path} HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\n\
             Content-Length: {}\r\n{headers}\r\n",
            body.len()
        );
        let mut connection = BufReader::new(TcpStream::connect(address).await.unwrap());
        connection.write_all(head.as_bytes()).await.unwrap();
        // The server asks for the body once it has let the caller in.
        let mut answer = String::new();
        connection.read_line(&mut answer).await.unwrap();
        assert_eq!(answer, "HTTP/1.1 100 Continue\r\n");
        connection.read_line(&mut answer).await.unwrap();
        Self {
            connection,
            body: body.to_owned(),
        }
    }

    /// Sends the body and returns the status line of the answer.
    pub async fn send_body(mut self) -> String {
        self.connection
            .write_all(self.body.as_bytes())
            .await
            .unwrap();
        let mut status = String::new();
        self.connection.read_line(&mut status).await.unwrap();
        status.trim_end().to_owned()
    }

    /// Sends the body and returns the whole answer to a request that closes its connection.
    pub async fn send_body_for_answer(mut self) -> String {
        self.connection
            .write_all(self.body.as_bytes())
            .await
            .unwrap();
        let mut answer = String::new();
        self.connection.read_to_string(&mut answer).await.unwrap();
        answer
    }
}
