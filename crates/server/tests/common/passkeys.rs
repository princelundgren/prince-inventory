//! A passkey device and the addresses it is used at, for the tests of the server alone.

#![allow(dead_code)]

use prince_inventory_server::service::Service;
use prince_inventory_server::{PublicUrl, ServerOptions};
use reqwest::{Client, RequestBuilder, Response, header};
use serde_json::{Value, json};
use tempfile::TempDir;
use url::Url;
use webauthn_authenticator_rs::WebauthnAuthenticator as _;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};

use crate::common::{PASSWORD, serve_with};

pub const PUBLIC_URL: &str = "https://inventory.example.com";

/// A server known by [`PUBLIC_URL`], whose password is [`PASSWORD`].
pub async fn serve() -> (String, Service, TempDir) {
    let public: PublicUrl = PUBLIC_URL.parse().unwrap();
    let (base, service, dir) = serve_with(ServerOptions {
        public_urls: vec![public],
        ..ServerOptions::default()
    })
    .await;
    service.set_first_password(PASSWORD).await.unwrap();
    (base, service, dir)
}

/// The `name=value` of a new session's cookie.
pub async fn session(service: &Service) -> String {
    format!("pinv_session={}", service.start_session().await.unwrap())
}

/// Where a browser is: its `Host` and `Origin`.
#[derive(Clone)]
pub struct Site {
    pub host: String,
    pub origin: String,
}

impl Site {
    pub fn new(origin: &str) -> Self {
        let host = origin.split_once("://").unwrap().1.to_owned();
        Self {
            host,
            origin: origin.to_owned(),
        }
    }

    pub fn public() -> Self {
        Self::new(PUBLIC_URL)
    }

    /// The server of `base`, reached as `localhost`.
    pub fn local(base: &str) -> Self {
        let port = base.trim_end_matches("/api/v1").rsplit_once(':').unwrap().1;
        Self::new(&format!("http://localhost:{port}"))
    }

    fn headers(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.header(header::HOST, &self.host);
        request.header(header::ORIGIN, &self.origin)
    }
}

/// A `POST` as the pages of `site` send it, with the cookie unless it is empty.
pub fn post(base: &str, path: &str, site: &Site, cookie: &str) -> RequestBuilder {
    let request = site.headers(Client::new().post(format!("{base}/{path}")));
    if cookie.is_empty() {
        return request;
    }
    request.header(header::COOKIE, cookie)
}

pub async fn send(request: RequestBuilder, body: &Value) -> Response {
    request.json(body).send().await.unwrap()
}

/// A device that keeps passkeys and verifies its user.
pub struct Device(SoftPasskey);

impl Device {
    pub fn new() -> Self {
        Self(SoftPasskey::new(true))
    }

    /// The `credential` the browser answers `options` with at `site`.
    pub fn make(&mut self, site: &Site, options: &Value) -> Value {
        let options: CreationChallengeResponse =
            serde_json::from_value(json!({ "publicKey": options })).unwrap();
        let origin = Url::parse(&site.origin).unwrap();
        let made = self.0.do_registration(origin, options).unwrap();
        serde_json::to_value(made).unwrap()
    }

    /// The `credential` the browser signs `options` with at `site`.
    pub fn sign(&mut self, site: &Site, options: &Value) -> Value {
        let options: RequestChallengeResponse =
            serde_json::from_value(json!({ "publicKey": options })).unwrap();
        let origin = Url::parse(&site.origin).unwrap();
        let signed = self.0.do_authentication(origin, options).unwrap();
        serde_json::to_value(signed).unwrap()
    }
}

pub async fn start_sign_in(base: &str, site: &Site) -> Response {
    let request = post(base, "auth/login/passkey/start", site, "");
    request.send().await.unwrap()
}

/// The `id` and `options` of a new challenge to sign in.
pub async fn challenge(base: &str, site: &Site) -> (String, Value) {
    let response = start_sign_in(base, site).await;
    assert_eq!(response.status(), 200);
    let answer: Value = response.json().await.unwrap();
    let id = answer["id"].as_str().unwrap().to_owned();
    (id, answer["options"].clone())
}

pub async fn finish_sign_in(base: &str, site: &Site, id: &str, credential: &Value) -> Response {
    let body = json!({ "id": id, "credential": credential });
    send(post(base, "auth/login/passkey", site, ""), &body).await
}

/// A whole sign-in with the passkey of `device`.
pub async fn sign_in(base: &str, site: &Site, device: &mut Device) -> Response {
    let (id, options) = challenge(base, site).await;
    let signed = device.sign(site, &options);
    finish_sign_in(base, site, &id, &signed).await
}

/// Starts adding a passkey named `name`.
pub async fn start_adding(
    base: &str,
    site: &Site,
    cookie: &str,
    name: &str,
    code: Option<&str>,
) -> Response {
    let body = json!({ "name": name, "password": PASSWORD, "code": code });
    send(post(base, "auth/passkeys/start", site, cookie), &body).await
}

/// The `options` of a start that is expected to succeed.
pub async fn options(response: Response) -> Value {
    assert_eq!(response.status(), 200);
    let answer: Value = response.json().await.unwrap();
    answer["options"].clone()
}

pub async fn finish_adding(base: &str, site: &Site, cookie: &str, credential: &Value) -> Response {
    let body = json!({ "credential": credential });
    send(post(base, "auth/passkeys", site, cookie), &body).await
}

/// Adds a passkey of `device` and returns what was stored of it.
pub async fn add_passkey(
    base: &str,
    site: &Site,
    cookie: &str,
    device: &mut Device,
    name: &str,
) -> Value {
    let options = options(start_adding(base, site, cookie, name, None).await).await;
    let made = device.make(site, &options);
    let added = finish_adding(base, site, cookie, &made).await;
    assert_eq!(added.status(), 201);
    added.json().await.unwrap()
}

pub async fn passkeys(base: &str, cookie: &str) -> Vec<Value> {
    let request = Client::new().get(format!("{base}/auth/passkeys"));
    let response = request.header(header::COOKIE, cookie).send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}
