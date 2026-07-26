// Opt-in smoke test against your REAL Nextcloud instance, using whatever
// credentials are configured in your local `pass` store via `getfrompass`.
// Never runs in CI or a plain `cargo test` — only via
// `cargo test --features local` (see the Justfile's `test` recipe).
// Codifies docs/list_files.md's Step 7 manual verification as a repeatable
// check, instead of a one-off manual step that's easy to forget the exact
// procedure for.
//
// Requires (see README.md): the three `personal-cloud-mcp/nextcloud/*`
// getfrompass entries configured, and at least one file or directory
// actually present in your `ai-sandbox` folder.
#![cfg(feature = "local")]

mod common;

use common::{call_tool_request, init_request, initialized_notification};
use personal_cloud_mcp::PersonalCloudMcpServer;
use personal_cloud_mcp::credentials::load_credentials;
use rmcp::{
    RoleClient, ServiceExt,
    model::{ServerJsonRpcMessage, ServerResult},
    transport::{IntoTransport, Transport},
};

#[tokio::test]
async fn list_files_against_real_nextcloud() {
    // Production code logs full error detail via `tracing` (never returned
    // to callers, per ARCHITECTURE.md) — install a subscriber so a failure
    // here shows the real underlying error, not just the terse client-
    // facing string. `with_test_writer` routes output through libtest's
    // per-test capturing so it shows up in the failure report. This is
    // the only test that talks to a real external service, so this is
    // worth keeping permanently, not just as a one-off diagnostic.
    tracing_subscriber::fmt().with_test_writer().try_init().ok();

    let credentials = load_credentials(getfrompass::try_get_from_pass)
        .expect("getfrompass entries must be configured locally to run this test — see README.md");

    let (server_transport, client_transport) = tokio::io::duplex(4096);
    let server = PersonalCloudMcpServer::new(credentials);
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
        "list_files failed against the real Nextcloud instance: {result:?}"
    );
    let structured = result
        .structured_content
        .expect("list_files should return structured content");

    assert_eq!(
        structured.get("path").and_then(|v| v.as_str()),
        Some("ai-sandbox"),
        "unexpected path in response: {structured:?}"
    );

    let entries = structured
        .get("entries")
        .and_then(|v| v.as_array())
        .expect("expected an entries array");
    assert!(
        !entries.is_empty(),
        "expected at least one file or directory in ai-sandbox — drop a file \
         (e.g. \"hello\") into your ai-sandbox folder to run this test, see README.md"
    );

    let result = server_handle.await.unwrap();
    result.unwrap().cancel().await.unwrap();
}
