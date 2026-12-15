#![allow(dead_code)]

use joinwright_cad::fake::FakeCad;
use joinwright_cad::{Cad, CadHandle};
use joinwright_core::catalog::Catalog;
use joinwright_mcp::JoinwrightServer;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

/// The document every harness starts with.
pub const DOC: &str = "Shop";

pub struct Harness {
    pub client: RunningService<RoleClient, ()>,
    /// The fake FreeCAD behind the server.
    pub cad: CadHandle,
    server: tokio::task::JoinHandle<()>,
}

/// A fake FreeCAD with the document `DOC` open.
pub async fn fake() -> CadHandle {
    let cad = CadHandle::inline(FakeCad::new());
    let made = cad
        .run(|cad| cad.new_document(DOC).map(|doc| doc.name))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(made, DOC);
    cad
}

pub fn server(cad: CadHandle) -> JoinwrightServer {
    JoinwrightServer::new(Catalog::builtin(), cad)
}

/// A server on a fresh fake FreeCAD with `DOC` open, and a client connected to it.
pub async fn start() -> Harness {
    start_on(fake().await).await
}

/// A server on `cad`, and a client connected to it.
pub async fn start_on(cad: CadHandle) -> Harness {
    serve(server(cad.clone()), cad).await
}

/// `server`, which works in `cad`, and a client connected to it.
pub async fn serve(server: JoinwrightServer, cad: CadHandle) -> Harness {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    let task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server starts");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connects");
    Harness {
        client,
        cad,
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

    /// Runs `job` on the fake FreeCAD directly, as the user or another tool would.
    pub async fn cad<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut dyn Cad) -> T + Send + 'static,
    ) -> T {
        self.cad.run(job).await.expect("the fake answers")
    }

    /// FreeCAD's undo on `DOC`, as Ctrl+Z.
    pub async fn undo(&self) {
        self.cad(|cad| cad.undo(DOC))
            .await
            .expect("something to undo");
    }

    /// FreeCAD's redo on `DOC`.
    pub async fn redo(&self) {
        self.cad(|cad| cad.redo(DOC))
            .await
            .expect("something to redo");
    }

    /// The first text block of a result: the short summary for an agent to read.
    pub fn summary(result: &CallToolResult) -> String {
        serde_json::to_value(&result.content).unwrap()[0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The design `get_design` shows for `DOC`.
    pub async fn design(&self) -> Value {
        self.ok("get_design", json!({ "document": DOC })).await
    }

    pub async fn stop(self) {
        let _ = self.client.cancel().await;
        let _ = self.server.await;
    }
}

/// The reference bookcase in tool JSON, with lengths as numbers the way AI clients write them.
pub fn bookcase() -> Value {
    json!({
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

/// `add_carcass` arguments for the reference bookcase called `name`, in `DOC`.
pub fn add(name: &str) -> Value {
    json!({ "document": DOC, "name": name, "carcass": bookcase() })
}
