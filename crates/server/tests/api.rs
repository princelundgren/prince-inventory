mod common;

use common::{problem, serve};
use reqwest::Method;

#[tokio::test]
async fn an_unknown_api_path_is_a_problem_document() {
    let (base, _service, _dir) = serve().await;
    let root = base.trim_end_matches("/v1");
    let http = common::http();

    for url in [
        format!("{base}/nothing"),
        root.to_owned(),
        format!("{root}/"),
    ] {
        for method in [Method::GET, Method::POST] {
            let response = http.request(method, &url).send().await.unwrap();

            problem(response, 404, "not_found").await;
        }
    }
}

#[tokio::test]
async fn a_wrong_method_is_a_problem_document_that_names_the_allowed_ones() {
    let (base, _service, _dir) = serve().await;

    let response = common::http()
        .delete(format!("{base}/health"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.headers()["allow"], "GET,HEAD");
    problem(response, 405, "method_not_allowed").await;
}
