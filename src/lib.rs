use std::sync::Arc;

use rmcp::{
    Json, ServerHandler,
    handler::server::router::tool::ToolRouter,
    model::{Implementation, ServerCapabilities, ServerInfo},
    tool, tool_handler, tool_router,
};

pub mod credentials;
mod list_files;
mod webdav;

use credentials::NextcloudCredentials;
use list_files::{ListFilesResult, list_sandbox_files};

/// The one directory this server is allowed to touch. Hardcoded, not a
/// parameter, anywhere in this crate (including tests) for iteration 1 —
/// this is a security boundary, not a default.
pub const SANDBOX_DIRECTORY: &str = "ai-sandbox";

#[derive(Clone)]
pub struct PersonalCloudMcpServer {
    credentials: Arc<NextcloudCredentials>,
    tool_router: ToolRouter<Self>,
}

impl PersonalCloudMcpServer {
    pub fn new(credentials: NextcloudCredentials) -> Self {
        Self {
            credentials: Arc::new(credentials),
            tool_router: Self::tool_router(),
        }
    }
}

#[tool_router(router = tool_router)]
impl PersonalCloudMcpServer {
    #[tool(
        name = "list_files",
        description = "List the contents of the AI sandbox directory on Nextcloud."
    )]
    pub async fn list_files(&self) -> Result<Json<ListFilesResult>, String> {
        let entries = list_sandbox_files(&self.credentials)
            .await
            .map_err(|err| err.to_string())?;
        Ok(Json(ListFilesResult {
            path: SANDBOX_DIRECTORY.to_string(),
            entries,
        }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for PersonalCloudMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        )
    }
}
