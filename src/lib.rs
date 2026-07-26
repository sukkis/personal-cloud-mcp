use rmcp::{
    ServerHandler,
    model::{Implementation, ServerCapabilities, ServerInfo},
};

mod credentials;
mod list_files;
mod webdav;

/// The one directory this server is allowed to touch. Hardcoded, not a
/// parameter, anywhere in this crate (including tests) for iteration 1 —
/// this is a security boundary, not a default.
pub const SANDBOX_DIRECTORY: &str = "ai-sandbox";

pub struct PersonalCloudMcpServer;

impl ServerHandler for PersonalCloudMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().build()).with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        )
    }
}
