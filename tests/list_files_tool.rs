// Step 6: end-to-end test of the `list_files` MCP tool — real MCP protocol
// messages over an in-memory transport, backed by a wiremock server
// standing in for Nextcloud. This is the integration point: it should
// read as "does calling this tool do what I'd expect," not re-derive the
// pieces (Steps 2-5) underneath it again.
mod common;

use common::{call_tool_request, fake_credentials, init_request, initialized_notification};
use personal_cloud_mcp::PersonalCloudMcpServer;
use rmcp::{
    RoleClient, ServiceExt,
    model::{ServerJsonRpcMessage, ServerResult},
    transport::{IntoTransport, Transport},
};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

const SUCCESS_BODY: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
        <d:getlastmodified>Tue, 15 Jul 2025 08:00:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/notes.txt</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype/>
        <d:getcontentlength>1024</d:getcontentlength>
        <d:getlastmodified>Tue, 15 Jul 2025 10:00:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

#[tokio::test]
async fn list_files_tool_returns_the_expected_envelope() {
    let mock_server = MockServer::start().await;
    Mock::given(method("PROPFIND"))
        .respond_with(ResponseTemplate::new(207).set_body_string(SUCCESS_BODY))
        .mount(&mock_server)
        .await;

    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let server = PersonalCloudMcpServer::new(fake_credentials(&mock_server.uri()));
    let server_handle = tokio::spawn(async move { server.serve(server_transport).await });
    let mut client = IntoTransport::<RoleClient, _, _>::into_transport(client_transport);

    client.send(init_request()).await.unwrap();
    let _init_response = client.receive().await.unwrap();
    client.send(initialized_notification()).await.unwrap();
    client
        .send(call_tool_request(2, "list_files"))
        .await
        .unwrap();

    let response = client.receive().await.unwrap();
    let ServerJsonRpcMessage::Response(r) = response else {
        panic!("expected tools/call response, got {response:?}");
    };
    let ServerResult::CallToolResult(result) = r.result else {
        panic!("expected CallToolResult, got {:?}", r.result);
    };

    assert_eq!(
        result.is_error,
        Some(false),
        "tool call reported an error: {result:?}"
    );
    let structured = result
        .structured_content
        .expect("list_files should return structured content");
    assert_eq!(
        structured,
        serde_json::json!({
            "path": "ai-sandbox",
            "entries": [
                {
                    "name": "notes.txt",
                    "is_directory": false,
                    "size_bytes": 1024,
                    "last_modified": "2025-07-15T10:00:00Z"
                }
            ]
        })
    );

    let result = server_handle.await.unwrap();
    result.unwrap().cancel().await.unwrap();
}
