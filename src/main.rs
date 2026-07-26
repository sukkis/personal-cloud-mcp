use personal_cloud_mcp::PersonalCloudMcpServer;
use rmcp::{ServiceExt, transport::io::stdio};

// The MCP stdio transport uses stdout for the JSON-RPC protocol stream.
// Logging must go to stderr only, or it would corrupt that stream.
#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let service = PersonalCloudMcpServer.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
