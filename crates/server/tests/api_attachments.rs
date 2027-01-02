mod common;

use std::time::Duration;

use common::{TEST_KEY, problem, serve, serve_with_upload_limit};
use prince_inventory_core::{
    Attachment, AttachmentTarget, ItemDraft, LocationDraft, Page, PageRequest,
};
use prince_inventory_server::service::Service;
use reqwest::header;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

#[tokio::test]
async fn attachments_are_listed_read_and_deleted() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let place = service.create_location(&LocationDraft::new("bench")).await;
    let place = place.unwrap().id;
    let attach = async |target, name| {
        let stored = service.attach(target, name, "text/plain", b"abc".to_vec());
        stored.await.unwrap()
    };
    let on_item = attach(AttachmentTarget::Item(item), "item.txt").await;
    let on_place = attach(AttachmentTarget::Location(place), "place.txt").await;
    let http = common::http();

    for (path, expected) in [("items/1", &on_item), ("locations/1", &on_place)] {
        let page = http.get(format!("{base}/{path}/attachments")).send();
        let page: Page<Attachment> = page.await.unwrap().json().await.unwrap();
        assert_eq!((page.total, &page.items[0]), (1, expected), "{path}");
    }
    let missing = http.get(format!("{base}/items/9/attachments")).send();
    problem(missing.await.unwrap(), 404, "not_found").await;
    let url = format!("{base}/attachments/{}", on_item.id.0);
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<Attachment>().await.unwrap(), on_item);
    assert_eq!(http.delete(&url).send().await.unwrap().status(), 204);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn an_upload_stores_the_raw_body_with_its_name_and_type() {
    let (base, service, _dir) = serve().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    service
        .create_location(&LocationDraft::new("bench"))
        .await
        .unwrap();
    let http = common::http();
    let of_item = format!("{base}/items/1/attachments");

    let upload = http.post(format!("{of_item}?filename=manual%201.pdf"));
    let upload = upload
        .header(header::CONTENT_TYPE, "application/pdf")
        .body("abc");
    let created = upload.send().await.unwrap();

    assert_eq!(created.status(), 201);
    assert_eq!(created.headers()[header::LOCATION], "/api/v1/attachments/1");
    let stored: Attachment = created.json().await.unwrap();
    assert_eq!(stored.filename.as_str(), "manual 1.pdf");
    assert_eq!(stored.mime_type.as_str(), "application/pdf");
    assert_eq!(service.read_attachment(stored.id).await.unwrap(), b"abc");
    let untyped = http.post(format!("{base}/locations/1/attachments?filename=a"));
    let untyped: Attachment = untyped
        .body("x")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(untyped.mime_type.as_str(), "application/octet-stream");
    for (path, status, code) in [
        ("items/1/attachments", 400, "invalid_request"),
        (
            "items/1/attachments?filename=a&overwrite=true",
            400,
            "invalid_request",
        ),
        ("items/1/attachments?filename=..", 422, "validation"),
        ("items/9/attachments?filename=a", 404, "not_found"),
    ] {
        let refused = http.post(format!("{base}/{path}")).body("abc").send();
        problem(refused.await.unwrap(), status, code).await;
    }
}

#[tokio::test]
async fn a_file_may_be_larger_than_a_json_body_may_be() {
    let (base, service, _dir) = serve().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let url = format!("{base}/items/1/attachments?filename=a");

    let upload = common::http().post(url).body(vec![0; 3 * 1024 * 1024]);

    assert_eq!(upload.send().await.unwrap().status(), 201);
}

/// Sends `request` as written and returns the answer's status line.
async fn status_line(base: &str, request: &str) -> String {
    let address = base.strip_prefix("http://").unwrap();
    let address = address.strip_suffix("/api/v1").unwrap();
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut lines = BufReader::new(connection).lines();
    let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line());
    line.await.expect("an answer").unwrap().unwrap()
}

#[tokio::test]
async fn a_file_over_the_limit_is_refused_without_waiting_for_its_end() {
    let (base, service, _dir) = serve_with_upload_limit(8).await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let head = format!(
        "POST /api/v1/items/1/attachments?filename=a HTTP/1.1\r\nHost: localhost\r\n\
         Authorization: Bearer {TEST_KEY}\r\n"
    );

    let exact = common::http().post(format!("{base}/items/1/attachments?filename=a"));
    assert_eq!(exact.body("12345678").send().await.unwrap().status(), 201);
    // Neither request is ever finished: the first sends no body, the second no last chunk.
    for request in [
        format!("{head}Content-Length: 9\r\n\r\n"),
        format!("{head}Transfer-Encoding: chunked\r\n\r\n5\r\n12345\r\n4\r\n6789\r\n"),
    ] {
        let status = status_line(&base, &request).await;
        assert_eq!(status, "HTTP/1.1 413 Payload Too Large", "{request}");
    }
    let stored = service.list_attachments(AttachmentTarget::Item(item), PageRequest::default());
    assert_eq!(stored.await.unwrap().total, 1);
}

#[tokio::test]
async fn an_upload_that_cannot_succeed_is_refused_before_its_file_is_sent() {
    let (base, service, _dir) = serve().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();

    for (path, content_type, expected) in [
        ("items/1/attachments?filename=..", "text/plain", "422"),
        ("items/1/attachments?filename=a", "nonsense", "422"),
        ("items/9/attachments?filename=a", "text/plain", "404"),
    ] {
        let request = format!(
            "POST /api/v1/{path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: {content_type}\r\n\
             Authorization: Bearer {TEST_KEY}\r\nContent-Length: 5\r\n\r\n"
        );
        let status = status_line(&base, &request).await;
        assert!(status.contains(expected), "{path}: {status}");
    }
}

#[tokio::test]
async fn a_client_still_sending_its_file_gets_the_refusal() {
    let (base, _service, _dir) = serve().await;
    let url = format!("{base}/items/1/attachments?filename=a");
    let (small, service, _small_dir) = serve_with_upload_limit(1024 * 1024).await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let too_large = format!("{small}/items/1/attachments?filename=a");
    let file = vec![0; 8 * 1024 * 1024];
    let http = common::http();

    // The reset this guards against is a race, so one attempt could miss it.
    for _ in 0..20 {
        let response = http.post(&url).body(file.clone()).send().await.unwrap();
        problem(response, 404, "not_found").await;
        let cross_site = http.post(&url).header("sec-fetch-site", "cross-site");
        let response = cross_site.body(file.clone()).send().await.unwrap();
        problem(response, 403, "cross_site_request").await;
        let response = http.post(&too_large).body(file.clone()).send().await;
        problem(response.unwrap(), 413, "payload_too_large").await;
    }
}

#[tokio::test]
async fn a_client_waiting_for_leave_to_send_gets_the_refusal_instead() {
    let (base, _service, _dir) = serve().await;
    let request = format!(
        "POST /api/v1/items/9/attachments?filename=a HTTP/1.1\r\nHost: localhost\r\n\
         Authorization: Bearer {TEST_KEY}\r\n\
         Expect: 100-continue\r\nContent-Length: 5\r\n\r\n"
    );

    let address = base.strip_prefix("http://").unwrap();
    let address = address.strip_suffix("/api/v1").unwrap();
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    // Told to stop by the server closing, without waiting out a drain for a body nobody sends.
    let closed = tokio::time::timeout(
        Duration::from_secs(2),
        connection.read_to_string(&mut answer),
    );

    closed.await.expect("a closed connection").unwrap();
    assert!(answer.starts_with("HTTP/1.1 404 Not Found\r\n"), "{answer}");
}

#[tokio::test]
async fn an_attachment_list_takes_a_page_and_nothing_else() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    for name in ["a.txt", "b.txt"] {
        let target = AttachmentTarget::Item(item);
        let stored = service.attach(target, name, "text/plain", b"abc".to_vec());
        stored.await.unwrap();
    }
    let http = common::http();
    let get = |query: &str| {
        http.get(format!("{base}/items/{}/attachments{query}", item.0))
            .send()
    };

    let page = get("?limit=1&offset=0").await.unwrap();

    let page: Page<Attachment> = page.json().await.unwrap();
    assert_eq!((page.total, page.items.len()), (2, 1));
    problem(get("?extra=1").await.unwrap(), 400, "invalid_request").await;
    problem(get("?limit=0").await.unwrap(), 422, "validation").await;
}

/// The `Content-Type` and `Content-Disposition` of downloading a file stored with these.
async fn served_as(base: &str, service: &Service, name: &str, mime_type: &str) -> (String, String) {
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let target = AttachmentTarget::Item(item);
    let stored = service
        .attach(target, name, mime_type, b"abc".to_vec())
        .await;
    let url = format!("{base}/attachments/{}/content", stored.unwrap().id.0);
    let response = common::http().get(url).send().await.unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    let header = |name| response.headers()[name].to_str().unwrap().to_owned();
    let served = (
        header(header::CONTENT_TYPE),
        header(header::CONTENT_DISPOSITION),
    );
    assert_eq!(response.bytes().await.unwrap(), "abc");
    served
}

#[tokio::test]
async fn only_safe_images_pdfs_and_plain_text_are_shown_inline() {
    let (base, service, _dir) = serve().await;

    for (mime_type, sent_as) in [
        ("image/png", "image/png"),
        ("image/jpeg", "image/jpeg"),
        ("image/gif", "image/gif"),
        ("image/webp", "image/webp"),
        ("image/avif", "image/avif"),
        ("application/pdf", "application/pdf"),
        // A browser reads the last type of a comma-separated list, so no parameter is passed on.
        ("IMAGE/PNG ; a=b, text/html", "image/png"),
        ("text/plain", "text/plain; charset=utf-8"),
        (
            "TEXT/PLAIN; charset=utf-7, text/html",
            "text/plain; charset=utf-8",
        ),
    ] {
        let (content_type, disposition) = served_as(&base, &service, "a", mime_type).await;
        assert_eq!(content_type, sent_as, "{mime_type}");
        assert!(disposition.starts_with("inline; "), "{mime_type}");
    }
    for mime_type in [
        "text/html",
        "TEXT/HTML; charset=utf-8",
        "image/svg+xml",
        "Image/SVG+XML;charset=utf-8",
        "text/html;image/png",
        "application/octet-stream",
        "text/csv",
    ] {
        let (content_type, disposition) = served_as(&base, &service, "a", mime_type).await;
        assert_eq!(content_type, "application/octet-stream", "{mime_type}");
        assert!(disposition.starts_with("attachment; "), "{mime_type}");
    }
}

#[tokio::test]
async fn a_file_name_cannot_break_out_of_the_disposition_header() {
    let (base, service, _dir) = serve().await;

    for (name, ascii, encoded) in [
        ("plain-1.txt", "plain-1.txt", "plain-1.txt"),
        (r#"a"; x="b"#, "a_; x=_b", "a%22%3B%20x%3D%22b"),
        ("100%.txt", "100_.txt", "100%25.txt"),
        (
            "kvitto å€.pdf",
            "kvitto __.pdf",
            "kvitto%20%C3%A5%E2%82%AC.pdf",
        ),
        ("a\u{2028}b'c*", "a_b'c*", "a%E2%80%A8b%27c%2A"),
    ] {
        let (_, disposition) = served_as(&base, &service, name, "text/csv").await;
        let expected = format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}");
        assert_eq!(disposition, expected);
    }
}

#[tokio::test]
async fn a_large_file_comes_back_whole_and_a_missing_one_is_a_404() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("drill"))
        .await
        .unwrap()
        .id;
    let content: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
    let target = AttachmentTarget::Item(item);
    let stored = service
        .attach(target, "a", "video/mp4", content.clone())
        .await;
    let http = common::http();
    let url = format!("{base}/attachments/{}/content", stored.unwrap().id.0);

    let response = http.get(url).send().await.unwrap();

    assert_eq!(response.content_length(), Some(content.len() as u64));
    assert!(response.bytes().await.unwrap() == content);
    let missing = http.get(format!("{base}/attachments/9/content")).send();
    problem(missing.await.unwrap(), 404, "not_found").await;
}
