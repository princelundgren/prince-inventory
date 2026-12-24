mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs;

use cli::Pinv;

#[tokio::test]
async fn the_skill_is_printed_without_a_server_or_a_valid_config() {
    // Nothing listens here, and neither the config file nor the token could be used.
    let pinv = Pinv::new("not a url");
    let config = pinv.config_home().join("pinv");
    fs::create_dir(&config).unwrap();
    fs::write(config.join("config.toml"), "not toml [").unwrap();

    let run = pinv
        .command(&["skill"])
        .env("PINV_TOKEN", "two words")
        .output()
        .await
        .unwrap();

    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert_eq!(run.stdout, include_bytes!("../SKILL.md"));
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[tokio::test]
async fn the_skill_is_neither_json_nor_a_write() {
    let pinv = Pinv::new("http://127.0.0.1:1");

    for option in ["--json", "--dry-run"] {
        let run = pinv.run(&["skill", option]).await;

        assert_eq!((run.code, run.stdout.as_str()), (Some(2), ""), "{option}");
        assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    }
}
