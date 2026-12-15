//! The Joinwright MCP server. It drives FreeCAD through a [`CadHandle`]: every tool
//! call becomes work that FreeCAD's main thread runs, and the server keeps no design
//! of its own between calls. The furniture design lives in each FreeCAD document.

pub mod bridge;
pub mod http;
mod tools;
mod views;

use joinwright_cad::CadHandle;
use joinwright_core::catalog::Catalog;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    CallToolResult, ContentBlock, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
    Implementation, ListPromptsResult, ListResourcesResult, PaginatedRequestParams, Prompt,
    PromptArgument, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool_handler};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;

const CATALOG_URI: &str = "joinwright://catalog";

/// Where the design guide is served.
const GUIDE_URI: &str = "joinwright://design-guide";

/// Sizes that work for each kind of furniture and how to lay pieces out in a room, for
/// agents to read before they design.
const DESIGN_GUIDE: &str = include_str!("design-guide.md");

/// The prompt that starts a design session with the guide.
const DESIGN_PROMPT: &str = "design_furniture";

const INSTRUCTIONS: &str = "Joinwright drives FreeCAD. Start with list_documents: every tool but get_catalog takes `document`, the `name` of an open document from there, or make one with new_document or open one with open_document. \
Everything is in millimeters, and angles are in degrees. \
Each change is one step in FreeCAD's undo history, so undo takes back exactly one call, and a refused call changes nothing: its error has a code and says what to fix. If a call times out, read the document (list_objects or get_design) before trying it again, because it may have been done. \
For furniture (cabinets, bookcases, wardrobes) use the furniture tools, which build exact boards with every hole and groove and check the design: call get_catalog for the material, edge band and hardware ids, then add_carcass, and change a piece with update_carcass using the piece id it returns. \
A carcass can stand on a plinth or legs (`base`) and carry `fronts`: doors on cup hinges and drawers on runners, with a catalog handle on every front if you name one. Its `sections` are listed from the bottom up: the first section is the lowest front, the last the highest. \
A kept change can come back with `warnings`, such as a shelf that sags or a door too wide; they don't stop the change, but tell the user and offer the fix the message gives. \
Before designing furniture, read the design guide, the resource joinwright://design-guide, which the design_furniture prompt starts with: it has the sizes that work and how to lay out a room. Joinwright builds each cabinet; you decide the sizes and where each piece stands. Give add_carcass a `placement`, or move a piece later with place_piece: `x`, `y` and `z` of its front left bottom corner in millimeters (+x along the front, +y toward the back, +z up) and `rotation` in quarter turns counterclockwise seen from above. Units side by side should touch; a PIECES_OVERLAP warning means two pieces share space. \
The design is kept in the document and saved with it; get_design shows every part, get_cut_list and get_hardware_list say what to cut and buy, and export_project and import_project move a design between documents. \
Change furniture only with the furniture tools, never by editing its boards. \
For anything else use the general tools: create_shape and extrude_profile make solids, boolean, fillet and chamfer shape them, set_placement and set_property change them, and list_objects, get_object and measure read them. \
export writes STEP, IGES, STL, OBJ or BREP files, save_document saves the document, and view_image shows a picture of the model while FreeCAD has its window open.";

/// What the user allowed when the server started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    /// Offer `run_python`, which runs any Python in FreeCAD. Off unless the user set
    /// `JOINWRIGHT_ALLOW_PYTHON=1`.
    pub allow_python: bool,
}

impl Settings {
    /// The settings the environment asks for: `JOINWRIGHT_ALLOW_PYTHON=1` allows Python,
    /// and any other value or none leaves it off.
    pub fn from_env() -> Self {
        Settings {
            allow_python: std::env::var("JOINWRIGHT_ALLOW_PYTHON").is_ok_and(|value| value == "1"),
        }
    }
}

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
    /// `catalog`, with the default settings: no Python.
    pub fn new(catalog: Catalog, cad: CadHandle) -> Self {
        Self::with_settings(catalog, cad, Settings::default())
    }

    /// A server with `settings`. `run_python` is listed only when they allow it.
    pub fn with_settings(catalog: Catalog, cad: CadHandle, settings: Settings) -> Self {
        JoinwrightServer {
            cad,
            catalog: Arc::new(catalog),
            tools: Self::router(settings),
        }
    }

    /// Every tool a server with `settings` offers, as clients see them listed. The
    /// bridge lists these while FreeCAD isn't running.
    pub fn tools(settings: Settings) -> Vec<Tool> {
        Self::router(settings).list_all()
    }

    fn router(settings: Settings) -> ToolRouter<JoinwrightServer> {
        let mut tools = Self::furniture_tools() + Self::freecad_tools();
        if !settings.allow_python {
            tools.remove_route("run_python");
        }
        tools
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
/// schema is exactly that of `T`. The error names the field that didn't fit, such as
/// `shape` or `points[2]`.
struct Checked<T>(Result<T, String>);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Checked<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Checked(serde_path_to_error::deserialize(value).map_err(
            |error: serde_path_to_error::Error<serde_json::Error>| {
                let path = error.path().to_string();
                if path == "." {
                    error.into_inner().to_string()
                } else {
                    format!("`{path}`: {}", error.into_inner())
                }
            },
        )))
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

/// What the server says about itself when a client connects. The bridge says the same,
/// so a client can't tell it from the server.
pub fn server_info() -> ServerConfig {
    ServerConfig::new(
        ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build(),
    )
    .with_server_info(Implementation::new("joinwright", env!("CARGO_PKG_VERSION")))
    .with_instructions(INSTRUCTIONS)
}

/// The resources the server offers: the catalog and the design guide.
fn resources() -> ListResourcesResult {
    ListResourcesResult::with_all_items(vec![
        Resource::new(CATALOG_URI, "catalog").with_mime_type("application/json"),
        Resource::new(GUIDE_URI, "design-guide")
            .with_description("Read before designing furniture: the sizes that work for kitchens, wardrobes, bookcases and desks, and how to stand pieces in a room with place_piece.")
            .with_mime_type("text/markdown"),
    ])
}

/// Reads the resource at `uri`: the catalog, from `catalog`, or the design guide.
fn read_resource(catalog: &Catalog, uri: &str) -> Result<ReadResourceResult, McpError> {
    let contents = match uri {
        CATALOG_URI => {
            let text = serde_json::to_string_pretty(catalog).expect("the catalog serializes");
            ResourceContents::text(text, uri).with_mime_type("application/json")
        }
        GUIDE_URI => ResourceContents::text(DESIGN_GUIDE, uri).with_mime_type("text/markdown"),
        _ => {
            return Err(McpError::resource_not_found(
                "no such resource",
                Some(serde_json::json!({ "uri": uri })),
            ));
        }
    };
    Ok(ReadResourceResult::new(vec![contents]))
}

/// The prompts the server offers: one that starts a design with the guide.
fn prompts() -> ListPromptsResult {
    ListPromptsResult::with_all_items(vec![Prompt::new(
        DESIGN_PROMPT,
        Some("Design furniture with Joinwright: starts with the design guide, its sizes and how to lay pieces out in a room."),
        Some(vec![
            PromptArgument::new("request")
                .with_description("What to design, such as \"a kitchen along a 3 m wall\". Leave it out to be asked.")
                .with_required(false),
        ]),
    )])
}

/// The prompt called `name`, with its `request` filled in if given.
fn prompt(request: &GetPromptRequestParams) -> Result<GetPromptResult, McpError> {
    if request.name != DESIGN_PROMPT {
        return Err(McpError::invalid_params(
            format!(
                "there is no prompt {:?}; the one prompt is {DESIGN_PROMPT}",
                request.name
            ),
            None,
        ));
    }
    let wanted = request
        .arguments
        .as_ref()
        .and_then(|arguments| arguments.get("request"))
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let opening = match wanted {
        Some(text) => format!("I want to design this with Joinwright: {text}."),
        None => "I want to design furniture with Joinwright.".to_string(),
    };
    let text = format!(
        "{opening} Before you design, read the design guide below (it is also the resource {GUIDE_URI}): it has the sizes that work and how to stand each piece in the room. Joinwright builds the cabinets; you decide the sizes and the layout. Ask me what you need to know about the room first."
    );
    Ok(GetPromptResult::new(vec![
        PromptMessage::new_text(Role::User, text),
        PromptMessage::new(
            Role::User,
            ContentBlock::resource(
                ResourceContents::text(DESIGN_GUIDE, GUIDE_URI).with_mime_type("text/markdown"),
            ),
        ),
    ])
    .with_description("Design furniture with Joinwright, starting from the design guide"))
}

#[tool_handler(router = self.tools)]
impl ServerHandler for JoinwrightServer {
    fn get_info(&self) -> ServerConfig {
        server_info()
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        Ok(resources())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        read_resource(&self.catalog, &request.uri).map(Into::into)
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        Ok(prompts())
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        prompt(&request).map(Into::into)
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
