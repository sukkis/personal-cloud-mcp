use personal_cloud_mcp::PersonalCloudMcpServer;
use personal_cloud_mcp::credentials::load_credentials;
use rmcp::{ServiceExt, transport::io::stdio};

// The MCP stdio transport uses stdout for the JSON-RPC protocol stream.
// Logging must go to stderr only, or it would corrupt that stream.
//
// load_credentials's errors only ever name the missing key, never a value
// (see src/credentials.rs), so letting `main`'s default error reporting
// print it via `{:?}` to stderr and exit non-zero is already safe.
#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let credentials = load_credentials(getfrompass::try_get_from_pass)?;
    let service = PersonalCloudMcpServer::new(credentials)
        .serve(stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}
