//! The Joinwright MCP server. One engine is shared by every session.

mod views;

use joinwright_core::catalog::Catalog;
use joinwright_engine::Engine;
use rmcp::model::{
    CallToolResult, Implementation, ListResourcesResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use std::sync::Arc;
use tokio::sync::Mutex;

const CATALOG_URI: &str = "joinwright://catalog";

const INSTRUCTIONS: &str = "Joinwright designs casework (cabinets, bookcases, wardrobes) exactly, in millimeters. \
Start with get_catalog to see the material, edge band and hardware ids you may use. \
Add a carcass with add_carcass, then change it with update_carcass using the piece id it returns. \
Every change is rebuilt and checked; a refused change leaves the design untouched and its error has a code and every problem, so fix those and try again. \
get_design shows every part with its label and size. undo and redo step through history. \
get_cut_list and get_hardware_list give what to cut and what fittings to buy. export_project returns the project file, and import_project loads one.";

#[derive(Clone)]
pub struct JoinwrightServer {
    engine: Arc<Mutex<Engine>>,
}

impl JoinwrightServer {
    pub fn new(catalog: Catalog) -> Self {
        JoinwrightServer {
            engine: Arc::new(Mutex::new(Engine::new(catalog))),
        }
    }
}

#[tool_router]
impl JoinwrightServer {
    #[tool(
        description = "The catalog: materials, edge bands, hardware and the design rules, with the ids other tools take."
    )]
    async fn get_catalog(&self) -> Result<CallToolResult, McpError> {
        let engine = self.engine.lock().await;
        Ok(views::structured(engine.catalog()))
    }
}

#[tool_handler]
impl ServerHandler for JoinwrightServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("joinwright", env!("CARGO_PKG_VERSION")))
        .with_instructions(INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new(CATALOG_URI, "catalog").with_mime_type("application/json"),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        if request.uri != CATALOG_URI {
            return Err(McpError::resource_not_found(
                "no such resource",
                Some(serde_json::json!({ "uri": request.uri })),
            ));
        }
        let text = serde_json::to_string_pretty(self.engine.lock().await.catalog())
            .expect("the catalog serializes");
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(text, &request.uri).with_mime_type("application/json"),
        ])
        .into())
    }
}
