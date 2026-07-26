// Step 1: MCP server skeleton. Updated in Step 6: PersonalCloudMcpServer
// now requires credentials to construct, and registers the list_files
// tool — so "reports empty tool list" is no longer the correct behavior to
// assert; it's repurposed to assert the one tool we actually expect.
mod common;

use common::{fake_credentials, init_request, initialized_notification, list_tools_request};
use personal_cloud_mcp::PersonalCloudMcpServer;
use rmcp::{
    RoleClient, ServiceExt,
    model::{ServerJsonRpcMessage, ServerResult},
    transport::{IntoTransport, Transport},
};

#[tokio::test]
async fn server_reports_its_own_identity_on_initialize() {
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let server = PersonalCloudMcpServer::new(fake_credentials("https://cloud.example.com"));
    let _server = tokio::spawn(async move { server.serve(server_transport).await });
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
async fn server_reports_the_list_files_tool() {
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let server = PersonalCloudMcpServer::new(fake_credentials("https://cloud.example.com"));
    let server_handle = tokio::spawn(async move { server.serve(server_transport).await });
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
    assert_eq!(
        list.tools.len(),
        1,
        "expected exactly one registered tool, got {:?}",
        list.tools
    );
    assert_eq!(list.tools[0].name, "list_files");

    let result = server_handle.await.unwrap();
    result.unwrap().cancel().await.unwrap();
}
