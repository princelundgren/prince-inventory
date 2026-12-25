//! An MCP client, speaking as the versions of the protocol do.

use prince_inventory_core::{ApiKeyDraft, Scope};
use prince_inventory_server::service::Service;
use reqwest::{Client, RequestBuilder, header};
use serde_json::{Value, json};

use super::http;

/// A version whose clients start with `initialize`.
pub const OLDER_VERSION: &str = "2025-06-18";
/// A version without it, each request saying who asks.
pub const CURRENT_VERSION: &str = "2026-07-28";

/// The JSON-RPC request `method` to the endpoint below `base`.
pub fn request(client: &Client, base: &str, method: &str, params: Value) -> RequestBuilder {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    client
        .post(format!("{base}/mcp"))
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&body)
}

/// The parameters an older client initializes with.
pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": OLDER_VERSION,
        "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"},
    })
}

/// The token of a new API key with the scope.
pub async fn key(service: &Service, scope: Scope) -> String {
    let draft = ApiKeyDraft {
        name: scope.as_str().to_owned(),
        scope,
    };
    service.create_api_key(&draft).await.unwrap().token
}

/// The answer to `method` from a client of an older version with the test key.
pub async fn ask(base: &str, method: &str, params: Value) -> Value {
    let request = request(&http(), base, method, params);
    let response = request
        .header("MCP-Protocol-Version", OLDER_VERSION)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

/// The text a tool answers the test key, and whether it says it failed.
pub async fn call(base: &str, tool: &str, arguments: Value) -> (bool, String) {
    let params = json!({"name": tool, "arguments": arguments});
    let answer = ask(base, "tools/call", params).await;
    outcome(&answer)
}

/// The single text of a tool's result, and whether the result is an error.
pub fn outcome(answer: &Value) -> (bool, String) {
    let result = &answer["result"];
    assert!(result.get("structuredContent").is_none(), "{answer}");
    let content = result["content"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"));
    let [text] = content.as_slice() else {
        panic!("{answer}")
    };
    let text = text["text"].as_str().unwrap().to_owned();
    (result["isError"] == true, text)
}

/// The data of a tool that did not fail.
pub async fn data(base: &str, tool: &str, arguments: Value) -> Value {
    let (failed, text) = call(base, tool, arguments).await;
    assert!(!failed, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// The `code` of a tool that failed.
pub async fn refusal(base: &str, tool: &str, arguments: Value) -> String {
    let (failed, text) = call(base, tool, arguments).await;
    assert!(failed, "{text}");
    let error: Value = serde_json::from_str(&text).unwrap_or_else(|_| panic!("{text}"));
    error["code"].as_str().unwrap().to_owned()
}
