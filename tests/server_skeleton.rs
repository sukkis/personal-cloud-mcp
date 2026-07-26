// Step 1: MCP server skeleton, no tools yet.
// Drives PersonalCloudMcpServer over an in-memory duplex transport, playing
// the client role by hand (raw JSON-RPC messages) rather than spawning a
// real subprocess over literal stdio.

use personal_cloud_mcp::PersonalCloudMcpServer;
use rmcp::{
    RoleClient, ServiceExt,
    model::{ClientJsonRpcMessage, ServerJsonRpcMessage, ServerResult},
    transport::{IntoTransport, Transport},
};

fn msg(raw: &str) -> ClientJsonRpcMessage {
    serde_json::from_str(raw).expect("invalid test message JSON")
}

fn init_request() -> ClientJsonRpcMessage {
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

fn initialized_notification() -> ClientJsonRpcMessage {
    msg(r#"{ "jsonrpc": "2.0", "method": "notifications/initialized" }"#)
}

fn list_tools_request(id: u64) -> ClientJsonRpcMessage {
    msg(&format!(
        r#"{{ "jsonrpc": "2.0", "id": {id}, "method": "tools/list" }}"#
    ))
}

#[tokio::test]
async fn server_reports_its_own_identity_on_initialize() {
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let _server = tokio::spawn(async move { PersonalCloudMcpServer.serve(server_transport).await });
    let mut client = IntoTransport::<RoleClient, _, _>::into_transport(client_transport);

    client.send(init_request()).await.unwrap();
    let response = client.receive().await.unwrap();

    let ServerJsonRpcMessage::Response(r) = response else {
        panic!("expected initialize response, got {response:?}");
    };
    let ServerResult::InitializeResult(init) = r.result else {
        panic!("expected InitializeResult, got {:?}", r.result);
    };
    assert_eq!(init.server_info.name, env!("CARGO_PKG_NAME"));
}

#[tokio::test]
async fn server_reports_empty_tool_list() {
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let server_handle =
        tokio::spawn(async move { PersonalCloudMcpServer.serve(server_transport).await });
    let mut client = IntoTransport::<RoleClient, _, _>::into_transport(client_transport);

    client.send(init_request()).await.unwrap();
    let _init_response = client.receive().await.unwrap();
    client.send(initialized_notification()).await.unwrap();
    client.send(list_tools_request(2)).await.unwrap();

    let response = client.receive().await.unwrap();
    let ServerJsonRpcMessage::Response(r) = response else {
        panic!("expected tools/list response, got {response:?}");
    };
    let ServerResult::ListToolsResult(list) = r.result else {
        panic!("expected ListToolsResult, got {:?}", r.result);
    };
    assert!(
        list.tools.is_empty(),
        "expected zero tools registered, got {:?}",
        list.tools
    );

    let result = server_handle.await.unwrap();
    result.unwrap().cancel().await.unwrap();
}
