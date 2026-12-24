mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::Pinv;
use common::serve;
use prince_inventory_server::service::Service;
use tempfile::TempDir;

/// `pinv` against a server with these tags.
async fn with_tags(names: &[&str]) -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    for name in names {
        service.create_tag(name).await.unwrap();
    }
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

#[tokio::test]
async fn a_page_says_when_there_is_more() {
    let (pinv, _service, _dir) = with_tags(&["b", "a", "c"]).await;

    let first = pinv.run(&["tag", "list", "--limit", "2"]).await;
    let rest = pinv.run(&["tag", "list", "--offset", "2"]).await;
    let beyond = pinv.run(&["tag", "list", "--offset", "3"]).await;
    let too_many = pinv.run(&["tag", "list", "--limit", "201"]).await;

    assert_eq!(
        first.stdout,
        "a\nb\n1 more of 3: continue with --offset 2\n"
    );
    assert_eq!(rest.stdout, "c\n");
    assert_eq!((beyond.code, beyond.stdout.as_str()), (Some(0), ""));
    assert_eq!(too_many.code, Some(2));
}
