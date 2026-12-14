#![allow(dead_code)]

use joinwright_core::catalog::Catalog;
use joinwright_mcp::JoinwrightServer;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;

pub struct Harness {
    pub client: RunningService<RoleClient, ()>,
    server: tokio::task::JoinHandle<()>,
}

pub async fn start() -> Harness {
    start_with(JoinwrightServer::new(Catalog::builtin())).await
}

pub async fn start_with(server: JoinwrightServer) -> Harness {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    let task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server starts");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connects");
    Harness {
        client,
        server: task,
    }
}

impl Harness {
    /// Calls a tool and returns its result, failing the test on a protocol error.
    pub async fn call(&self, tool: &str, arguments: Value) -> CallToolResult {
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        self.client
            .call_tool(CallToolRequestParams::new(tool.to_string()).with_arguments(arguments))
            .await
            .expect("no protocol error")
    }

    /// The structured content of a successful call.
    pub async fn ok(&self, tool: &str, arguments: Value) -> Value {
        let result = self.call(tool, arguments).await;
        assert_ne!(result.is_error, Some(true), "{tool} failed: {result:?}");
        result.structured_content.expect("structured content")
    }

    /// The structured content of a refused call.
    pub async fn refused(&self, tool: &str, arguments: Value) -> Value {
        let result = self.call(tool, arguments).await;
        assert_eq!(
            result.is_error,
            Some(true),
            "{tool} should have been refused: {result:?}"
        );
        result.structured_content.expect("structured error")
    }

    pub async fn stop(self) {
        let _ = self.client.cancel().await;
        let _ = self.server.await;
    }
}

/// The reference bookcase in tool JSON, with lengths as numbers the way AI clients write them.
pub fn bookcase() -> Value {
    serde_json::json!({
        "width": 800, "height": 2000, "depth": 300,
        "material": "melamine-white-18",
        "top_bottom": "between_sides",
        "back": { "style": "grooved", "material": "hdf-3" },
        "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
        "front_edge_band": "pvc-2",
        "fixed_shelves": [1000],
        "adjustable_shelves": [400, 1500]
    })
}
