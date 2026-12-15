//! The Joinwright MCP server. It drives FreeCAD through a [`CadHandle`]: every tool
//! call becomes work that FreeCAD's main thread runs, and the server keeps no design
//! of its own between calls. The furniture design lives in each FreeCAD document.

pub mod http;
mod tools;
mod views;

use joinwright_cad::CadHandle;
use joinwright_core::catalog::Catalog;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    CallToolResult, Implementation, ListResourcesResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool_handler};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;

const CATALOG_URI: &str = "joinwright://catalog";

const INSTRUCTIONS: &str = "Joinwright designs casework (cabinets, bookcases, wardrobes) exactly, in millimeters, as real parts in a FreeCAD document. \
Every furniture tool except get_catalog takes `document`, the name of an open FreeCAD document; the design is kept in that document and saved with it. \
Start with get_catalog to see the material, edge band and hardware ids you may use. \
Add a carcass with add_carcass, then change it with update_carcass using the piece id it returns. \
Every change is rebuilt and checked; a refused change leaves the document untouched and its error has a code and every problem, so fix those and try again. \
Each kept change is one step in FreeCAD's undo history. \
get_design shows every part with its label and size. \
get_cut_list and get_hardware_list give what to cut and what fittings to buy. export_project returns the project file, and import_project loads one.";

/// The server. Clones share one FreeCAD, so every session sees the same documents.
#[derive(Clone)]
pub struct JoinwrightServer {
    cad: CadHandle,
    /// The catalog every design is built against. It never changes.
    catalog: Arc<Catalog>,
    /// Every tool, built once.
    tools: ToolRouter<JoinwrightServer>,
}

impl JoinwrightServer {
    /// A server that works in the FreeCAD `cad` reaches, building furniture with
    /// `catalog`.
    pub fn new(catalog: Catalog, cad: CadHandle) -> Self {
        JoinwrightServer {
            cad,
            catalog: Arc::new(catalog),
            tools: Self::furniture_tools(),
        }
    }

    /// Runs `work` on a blocking thread and returns its result. Building, compiling and
    /// checking a large design can take a while, and this keeps it off the async
    /// workers, so other sessions' transport keeps running meanwhile.
    ///
    /// If `work` panics, or the task is cancelled, the caller gets an `INTERNAL_ERROR`
    /// tool result rather than a panic that would end the session.
    async fn blocking(work: impl FnOnce() -> CallToolResult + Send + 'static) -> CallToolResult {
        match tokio::task::spawn_blocking(work).await {
            Ok(result) => result,
            Err(error) if error.is_panic() => {
                let payload = error.into_panic();
                let detail = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "a panic".to_string());
                views::internal_error(&detail)
            }
            Err(error) => views::internal_error(&error.to_string()),
        }
    }
}

/// Tool arguments, or why they could not be read. rmcp turns arguments that don't
/// deserialize into a protocol error, which many clients never show the model; this
/// keeps the error so the tool can return it as a tool error the model can fix. The
/// schema is exactly that of `T`.
struct Checked<T>(Result<T, String>);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Checked<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Checked(
            serde_json::from_value(value).map_err(|error| error.to_string()),
        ))
    }
}

impl<T: schemars::JsonSchema> schemars::JsonSchema for Checked<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        T::schema_name()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        T::schema_id()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        T::json_schema(generator)
    }

    fn inline_schema() -> bool {
        T::inline_schema()
    }
}

#[tool_handler(router = self.tools)]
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
        let text = serde_json::to_string_pretty(&*self.catalog).expect("the catalog serializes");
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(text, &request.uri).with_mime_type("application/json"),
        ])
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_cad::fake::FakeCad;

    #[tokio::test]
    async fn a_panic_in_engine_work_is_an_internal_error_and_the_server_carries_on() {
        let result = JoinwrightServer::blocking(|| -> CallToolResult { panic!("boom") }).await;
        assert_eq!(result.is_error, Some(true));
        let body = result.structured_content.unwrap();
        assert_eq!(body["code"], "INTERNAL_ERROR");
        assert!(body["message"].as_str().unwrap().contains("boom"), "{body}");
        // The server still answers.
        let server = JoinwrightServer::new(Catalog::builtin(), CadHandle::inline(FakeCad::new()));
        let fine = JoinwrightServer::blocking(|| views::structured(&1)).await;
        assert_eq!(fine.is_error, Some(false));
        assert!(server.tools.has_route("get_catalog"));
    }
}
