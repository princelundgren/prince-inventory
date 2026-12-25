//! An MCP client, speaking as the versions of the protocol do.

use reqwest::{Client, RequestBuilder, header};
use serde_json::{Value, json};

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
