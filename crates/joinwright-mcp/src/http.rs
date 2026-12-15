//! Streamable HTTP at `/mcp`, for local clients only.

use crate::JoinwrightServer;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// The largest request body accepted; a larger one gets 413. rmcp 3.14 already caps
/// bodies at 4 MiB by default; I set the limit here so it is visible and doesn't
/// change under me with rmcp. A large project to import is well under a megabyte.
pub const MAX_REQUEST_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Serves `server` on `listener` until `shutdown` is cancelled. Every session gets a
/// clone of the server, and clones share one FreeCAD, so all clients see the same
/// documents.
///
/// The server has no authentication, so it trusts only local callers. rmcp's default
/// allowed hosts are the loopback names, so a request whose `Host` is anything else
/// gets 403, which stops DNS rebinding. A browser page sends an `Origin`, and only
/// pages served from this same local address and port are allowed, so another site
/// open in the browser can't drive the server. Clients that send no `Origin`, which
/// is what MCP clients outside a browser do, are not affected.
pub async fn serve(
    server: JoinwrightServer,
    listener: TcpListener,
    shutdown: CancellationToken,
) -> Result<(), String> {
    let port = listener
        .local_addr()
        .map_err(|error| format!("couldn't read the listening address: {error}"))?
        .port();
    let config = StreamableHttpServerConfig::default()
        .with_cancellation_token(shutdown.child_token())
        .with_max_request_body_bytes(MAX_REQUEST_BODY_BYTES)
        .with_allowed_origins([
            format!("http://localhost:{port}"),
            format!("http://127.0.0.1:{port}"),
            format!("http://[::1]:{port}"),
        ])
        .enforce_origin_validation();
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    let router = axum::Router::new().route_service("/mcp", service);
    axum::serve(listener, router)
        .with_graceful_shutdown(async move { shutdown.cancelled().await })
        .await
        .map_err(|error| format!("the HTTP server failed: {error}"))
}
