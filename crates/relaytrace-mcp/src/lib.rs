//! Stateless MCP server crate for `relaytrace` built on `rmcp`.

#![forbid(unsafe_code)]

pub mod http;
pub mod params;
pub mod server;

use std::sync::Arc;

use relaytrace_core::BridgeService;
use rmcp::ServiceExt;
use rmcp::service::ServerInitializeError;
use thiserror::Error;

pub use http::{build_http_router, serve_http};
pub use params::*;
pub use relaytrace_core;
pub use server::RelayTraceMcpServer;

/// Errors returned while running the `relaytrace` MCP transport server.
#[derive(Debug, Error)]
pub enum McpServerError {
    #[error("mcp initialization failed: {0}")]
    Initialize(#[from] Box<ServerInitializeError>),

    #[error("mcp server task failed: {0}")]
    Join(#[from] tokio::task::JoinError),

    #[error("http server io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Serves `RelayTraceMcpServer` over stdin/stdout JSON-RPC until the client disconnects (EOF).
///
/// Logs are routed through `tracing`; callers must ensure the subscriber writes strictly to stderr
/// so stdout remains clean for the MCP wire protocol.
pub async fn serve_stdio(service: Arc<BridgeService>) -> Result<(), McpServerError> {
    let server = RelayTraceMcpServer::new(service);
    let transport = rmcp::transport::stdio_pipes();
    let running = match server.serve(transport).await {
        Ok(running) => running,
        Err(
            ServerInitializeError::ExpectedInitializeRequest(None)
            | ServerInitializeError::ConnectionClosed(_),
        ) => {
            tracing::debug!("stdin closed before MCP initialize handshake");
            return Ok(());
        }
        Err(err) => return Err(McpServerError::Initialize(Box::new(err))),
    };

    let reason = running.waiting().await?;
    tracing::debug!(?reason, "relaytrace MCP stdio server stopped");
    Ok(())
}
