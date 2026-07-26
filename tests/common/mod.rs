// Shared JSON-RPC test helpers for driving PersonalCloudMcpServer over an
// in-memory transport, playing the client role by hand. Not every helper is
// used by every test binary that includes this module — that's expected.
#![allow(dead_code)]

use personal_cloud_mcp::credentials::NextcloudCredentials;
use rmcp::model::ClientJsonRpcMessage;
use zeroize::Zeroizing;

pub fn msg(raw: &str) -> ClientJsonRpcMessage {
    serde_json::from_str(raw).expect("invalid test message JSON")
}

pub fn init_request() -> ClientJsonRpcMessage {
    msg(r#"{
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "0.0.1" }
            }
        }"#)
}

pub fn initialized_notification() -> ClientJsonRpcMessage {
    msg(r#"{ "jsonrpc": "2.0", "method": "notifications/initialized" }"#)
}

pub fn list_tools_request(id: u64) -> ClientJsonRpcMessage {
    msg(&format!(
        r#"{{ "jsonrpc": "2.0", "id": {id}, "method": "tools/list" }}"#
    ))
}

pub fn call_tool_request(id: u64, name: &str) -> ClientJsonRpcMessage {
    msg(&format!(
        r#"{{ "jsonrpc": "2.0", "id": {id}, "method": "tools/call", "params": {{ "name": "{name}", "arguments": {{}} }} }}"#
    ))
}

/// Credentials for tests. Only the host matters for tests that actually
/// make a request (point it at a `wiremock` server); tests that never
/// touch the network can pass any placeholder host.
pub fn fake_credentials(host: &str) -> NextcloudCredentials {
    NextcloudCredentials {
        host: host.to_string(),
        username: Zeroizing::new("alice".to_string()),
        app_password: Zeroizing::new("app-password-123".to_string()),
    }
}
