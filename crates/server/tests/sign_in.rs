//! The turn that sign-in and setup take, one guess at a time.

mod common;

use std::time::Duration;

use common::service;
use prince_inventory_core::ValidationError;
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, ServiceError};
use prince_inventory_server::sign_in::{SignIn, SignInError, new_setup_token};
use tempfile::TempDir;
use tokio::task::JoinSet;
use tokio::time::Instant;

const PASSWORD: &str = "correct horse battery";
const WRONG: &str = "incorrect horse";
const TOKEN: &str = "the setup token";

/// A sign-in on a database whose password is [`PASSWORD`].
async fn set_up() -> (SignIn, Service, TempDir) {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    (
        SignIn::new(service.clone(), None, Default::default()),
        service,
        dir,
    )
}

/// A sign-in on a database with no password, whose setup token is [`TOKEN`].
async fn first_run() -> (SignIn, Service, TempDir) {
    let (service, dir) = service().await;
    let sign_in = SignIn::new(service.clone(), Some(TOKEN.to_owned()), Default::default());
    (sign_in, service, dir)
}

#[tokio::test]
async fn the_password_starts_a_session() {
    let (sign_in, service, _dir) = set_up().await;

    let session = sign_in
        .log_in(None, PASSWORD.to_owned(), None)
        .await
        .unwrap();

    assert!(service.session_is_valid(&session).await.unwrap());
}

#[tokio::test]
async fn a_wrong_password_holds_the_turn_for_a_second() {
    let (sign_in, _service, _dir) = set_up().await;
    let started = Instant::now();

    let refused = sign_in.log_in(None, WRONG.to_owned(), None).await;

    assert!(matches!(refused, Err(SignInError::WrongPassword)));
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn signing_in_before_a_password_is_set_is_answered_at_once() {
    let (sign_in, _service, _dir) = first_run().await;
    // Holds the turn for a second.
    let guessing = sign_in.clone();
    let guess = tokio::spawn(async move {
        guessing
            .set_up(WRONG.to_owned(), "Ann".to_owned(), PASSWORD.to_owned())
            .await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = Instant::now();

    let refused = sign_in.log_in(None, PASSWORD.to_owned(), None).await;

    assert!(matches!(refused, Err(SignInError::SetupRequired)));
    assert!(started.elapsed() < Duration::from_millis(500));
    guess.await.unwrap().unwrap_err();
}

#[tokio::test]
async fn setup_takes_the_token_and_only_while_no_password_is_set() {
    let (sign_in, service, _dir) = first_run().await;
    let set = |token: &str| sign_in.set_up(token.to_owned(), "Ann".to_owned(), PASSWORD.to_owned());

    let started = Instant::now();
    let wrong = set(WRONG).await;
    assert!(matches!(wrong, Err(SignInError::WrongSetupToken)));
    assert!(started.elapsed() >= Duration::from_secs(1));
    let short = sign_in
        .set_up(TOKEN.to_owned(), "Ann".to_owned(), "short".to_owned())
        .await;
    assert!(matches!(
        short,
        Err(SignInError::Service(ServiceError::Validation(
            ValidationError::PasswordLength
        )))
    ));
    let session = set(TOKEN).await.unwrap();
    assert!(service.session_is_valid(&session).await.unwrap());

    let started = Instant::now();
    for token in [TOKEN, WRONG] {
        assert!(matches!(set(token).await, Err(SignInError::AlreadySetUp)));
    }
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn of_two_setups_at_once_one_loses() {
    let (sign_in, _service, _dir) = first_run().await;
    let set =
        |password: &str| sign_in.set_up(TOKEN.to_owned(), "Ann".to_owned(), password.to_owned());

    let outcomes = tokio::join!(set("the first password"), set("the second password"));

    assert!(
        matches!(
            outcomes,
            (Ok(_), Err(SignInError::AlreadySetUp)) | (Err(SignInError::AlreadySetUp), Ok(_))
        ),
        "{outcomes:?}"
    );
}

#[tokio::test]
async fn without_a_setup_token_setup_is_refused() {
    let (service, _dir) = service().await;
    let sign_in = SignIn::new(service, None, Default::default());

    let refused = sign_in
        .set_up(String::new(), "Ann".to_owned(), PASSWORD.to_owned())
        .await;

    assert!(matches!(refused, Err(SignInError::WrongSetupToken)));
}

#[tokio::test]
async fn only_five_guesses_are_taken_in_at_once() {
    let (sign_in, _service, _dir) = set_up().await;
    let started = Instant::now();
    let mut guesses = JoinSet::new();
    for _ in 0..8 {
        let guessing = sign_in.clone();
        guesses.spawn(async move {
            let outcome = guessing.log_in(None, WRONG.to_owned(), None).await;
            (outcome, started.elapsed())
        });
    }

    let outcomes = guesses.join_all().await;

    // A guess that was taken in holds its place for a second at least.
    let refused_at_once = outcomes.iter().filter(|(outcome, after)| {
        matches!(outcome, Err(SignInError::Busy)) && *after < Duration::from_millis(900)
    });
    assert_eq!(refused_at_once.count(), 3, "{outcomes:?}");
    sign_in
        .log_in(None, PASSWORD.to_owned(), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_reset_during_setup_leaves_its_setter_without_a_session() {
    let (sign_in, _service, dir) = first_run().await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    // Stands in for a reset that lands right after setup has stored its password.
    sqlx::query(
        "CREATE TRIGGER reset_at_once AFTER INSERT ON users \
         BEGIN UPDATE users SET password_hash = 'replaced'; END",
    )
    .execute(&pool)
    .await
    .unwrap();

    let refused = sign_in
        .set_up(TOKEN.to_owned(), "Ann".to_owned(), PASSWORD.to_owned())
        .await;

    assert!(
        matches!(refused, Err(SignInError::AlreadySetUp)),
        "{refused:?}"
    );
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[test]
fn a_setup_token_is_256_random_bits_in_hex() {
    let token = new_setup_token().unwrap();

    assert_eq!(token.len(), 64);
    assert!(
        token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    assert_ne!(token, new_setup_token().unwrap());
}
