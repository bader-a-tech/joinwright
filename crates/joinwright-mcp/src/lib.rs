//! The Joinwright MCP server. One engine is shared by every session.

pub mod http;
mod views;

use joinwright_core::catalog::Catalog;
use joinwright_core::piece::PieceId;
use joinwright_core::project::Project;
use joinwright_core::template::{CarcassParams, Template};
use joinwright_engine::{Applied, Command, Engine, Rejection};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, Implementation, ListResourcesResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

const CATALOG_URI: &str = "joinwright://catalog";

const INSTRUCTIONS: &str = "Joinwright designs casework (cabinets, bookcases, wardrobes) exactly, in millimeters. \
Start with get_catalog to see the material, edge band and hardware ids you may use. \
Add a carcass with add_carcass, then change it with update_carcass using the piece id it returns. \
Every change is rebuilt and checked; a refused change leaves the design untouched and its error has a code and every problem, so fix those and try again. \
get_design shows every part with its label and size. undo and redo step through history. \
get_cut_list and get_hardware_list give what to cut and what fittings to buy. export_project returns the project file, and import_project loads one.";

/// The server. Clones share one engine, so every session sees one design.
#[derive(Clone)]
pub struct JoinwrightServer {
    engine: Arc<Mutex<Engine>>,
    /// The engine's catalog, which never changes, kept outside the lock so reading it
    /// never waits behind a change.
    catalog: Arc<Catalog>,
    /// Where every kept change is saved, if anywhere.
    project_file: Option<Arc<PathBuf>>,
}

impl JoinwrightServer {
    /// A server with an empty design that is never saved.
    pub fn new(catalog: Catalog) -> Self {
        Self::from_engine(Engine::new(catalog), None)
    }

    fn from_engine(engine: Engine, project_file: Option<PathBuf>) -> Self {
        JoinwrightServer {
            catalog: Arc::new(engine.catalog().clone()),
            engine: Arc::new(Mutex::new(engine)),
            project_file: project_file.map(Arc::new),
        }
    }

    /// A server that saves the design to `path` after every kept change. If `path`
    /// exists it is loaded first, and a file that can't be loaded is refused with a
    /// message naming it, so a design is never silently replaced by an empty one.
    pub fn with_project_file(catalog: Catalog, path: &Path) -> Result<Self, String> {
        let mut engine = Engine::new(catalog);
        let refused =
            |reason: String| format!("can't load the project file {}: {reason}", path.display());
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let project = Project::from_json(&text).map_err(|e| refused(e.to_string()))?;
                engine.load(project).map_err(|e| refused(e.to_string()))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(refused(error.to_string())),
        }
        Ok(Self::from_engine(engine, Some(path.to_path_buf())))
    }

    /// Runs `work` on the engine on a blocking thread, holding the lock throughout.
    /// Building, compiling and checking a large design can take a while, and this keeps
    /// it off the async workers, so other sessions' transport keeps running meanwhile.
    ///
    /// If `work` panics, or the task is cancelled, the caller gets an `INTERNAL_ERROR`
    /// tool result rather than a panic that would end the session. The lock is a tokio
    /// mutex, which has no poisoning, and the owned guard moved into the task is
    /// dropped as the task unwinds, so the next call proceeds normally.
    ///
    /// I take no snapshot to roll back to. The engine edits, builds and checks a change
    /// on a copy, which is where nearly all the work and any likely panic is, and it
    /// touches its own state only after that passes. What runs after is short
    /// bookkeeping (the history, the change list and the swap), and a panic there
    /// would be a bug that a snapshot could only hide, at the cost of cloning the
    /// whole engine on every change. The error tells the model to look at the design
    /// again rather than promising it is unchanged.
    async fn with_engine(
        &self,
        work: impl FnOnce(&mut Engine) -> CallToolResult + Send + 'static,
    ) -> CallToolResult {
        let mut engine = self.engine.clone().lock_owned().await;
        match tokio::task::spawn_blocking(move || work(&mut engine)).await {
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

    /// Runs one change on the engine and turns the outcome into a tool result. A kept
    /// change is saved while the lock is still held, so two clients' saves can't
    /// interleave and the file always holds the latest design.
    async fn change(
        &self,
        run: impl FnOnce(&mut Engine) -> Result<Applied, Rejection> + Send + 'static,
    ) -> CallToolResult {
        let project_file = self.project_file.clone();
        self.with_engine(move |engine| {
            let revision = engine.revision();
            match run(engine) {
                Ok(applied) => {
                    let saved = match &project_file {
                        Some(path) if engine.revision() != revision => {
                            Some(save(engine.project(), path))
                        }
                        _ => None,
                    };
                    views::applied(&applied, saved)
                }
                Err(rejection) => views::refused(&rejection),
            }
        })
        .await
    }
}

/// Writes the project next to `path`, flushes it to disk, then renames it over `path`,
/// so neither a crash mid-write nor a power cut just after leaves a half-written file.
///
/// One process owns a project file. Saves within this process are serialized by the
/// engine lock, but two processes started on the same file would overwrite each
/// other's designs and share one temporary file, and that is not supported.
fn save(project: &Project, path: &Path) -> Result<(), String> {
    use std::io::Write;
    // The default design folder doesn't exist until the first save.
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "couldn't save to {}: couldn't create {}: {error}",
                path.display(),
                parent.display()
            )
        })?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(project.to_json().as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|error| {
            let _ = std::fs::remove_file(&tmp);
            format!("couldn't save to {}: {error}", path.display())
        })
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

/// Arguments of `add_carcass`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCarcassArgs {
    /// A name for the new piece, unique in the design, such as "Bookcase" or "Hall
    /// cabinet". At most 200 characters, and not blank.
    name: String,
    /// The carcass to build. Lengths are millimeters, as numbers or decimal strings.
    /// Material, edge band and hardware ids come from get_catalog.
    carcass: CarcassParams,
}

/// Arguments of `update_carcass`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateCarcassArgs {
    /// The id of the piece to change: the `added` value add_carcass returned, or a
    /// piece `id` from get_design. Not a part label.
    piece_id: u32,
    /// The complete new parameters, which replace the old ones entirely. Send every
    /// field you want to keep, not only the ones that change: start from the
    /// `carcass` object get_design shows for this piece.
    carcass: CarcassParams,
}

/// Arguments of `rename_piece`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenamePieceArgs {
    /// The id of the piece to rename, as get_design shows it.
    piece_id: u32,
    /// The new name: unique in the design, not blank, at most 200 characters.
    name: String,
}

/// Arguments of `remove_piece`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePieceArgs {
    /// The id of the piece to remove, as get_design shows it. Ids are never reused.
    piece_id: u32,
}

/// Arguments of `import_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportProjectArgs {
    /// The project file as one JSON object: the `project` object export_project
    /// returns, or the contents of a saved project file. It needs
    /// `schema_version`, `catalog_version` (matching get_catalog's `version`) and
    /// `pieces`, each with `id`, `name`, `template` and that template's parameters.
    project: serde_json::Map<String, serde_json::Value>,
}

#[tool_router]
impl JoinwrightServer {
    #[tool(
        description = "The catalog: materials, edge bands, hardware and the design rules, with the ids other tools take.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_catalog(&self) -> Result<CallToolResult, McpError> {
        Ok(views::structured(&*self.catalog))
    }

    #[tool(
        description = "Add a new carcass (a box of two sides, top, bottom, optional back and shelves) to the design. Returns the new piece's id in `added`, which update_carcass, rename_piece and remove_piece take, and every part it created by label. A refused carcass leaves the design unchanged; read the error's code and message, fix the parameters and call again.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_carcass(
        &self,
        Parameters(Checked(args)): Parameters<Checked<AddCarcassArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.change(move |engine| {
            engine.apply(Command::AddPiece {
                name: args.name,
                template: Template::Carcass(args.carcass),
            })
        })
        .await
    }

    #[tool(
        description = "Replace the parameters of an existing carcass, for example to change its size, shelves or back. The whole carcass is rebuilt and checked; the result lists every part that was added, removed, moved, resized or modified. A refused change leaves the design unchanged, and undo steps back from a kept one.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn update_carcass(
        &self,
        Parameters(Checked(args)): Parameters<Checked<UpdateCarcassArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.change(move |engine| {
            engine.apply(Command::UpdatePiece {
                piece: PieceId(args.piece_id),
                template: Template::Carcass(args.carcass),
            })
        })
        .await
    }

    #[tool(
        description = "Give a piece a new name. Names are unique in the design, so a name another piece already has is refused with NAME_TAKEN. The parts and their labels do not change.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn rename_piece(
        &self,
        Parameters(Checked(args)): Parameters<Checked<RenamePieceArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.change(move |engine| {
            engine.apply(Command::RenamePiece {
                piece: PieceId(args.piece_id),
                name: args.name,
            })
        })
        .await
    }

    #[tool(
        description = "Remove a piece and all its parts from the design. Use undo to bring it back. Its id is never given to another piece.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn remove_piece(
        &self,
        Parameters(Checked(args)): Parameters<Checked<RemovePieceArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.change(move |engine| {
            engine.apply(Command::RemovePiece {
                piece: PieceId(args.piece_id),
            })
        })
        .await
    }

    #[tool(
        description = "Step back to the design before the last kept change (add, update, rename or remove), and list the parts that changed. Refused with NOTHING_TO_UNDO when there is no history.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(&self) -> CallToolResult {
        self.change(Engine::undo).await
    }

    #[tool(
        description = "Step forward again after undo, and list the parts that changed. Refused with NOTHING_TO_REDO when nothing was undone, or after a new change since the undo.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn redo(&self) -> CallToolResult {
        self.change(Engine::redo).await
    }

    #[tool(
        description = "The whole current design: its revision, and every piece with its id, name, template parameters exactly as stored, and every part with its label, role, material, size and position in millimeters, and its banded edges. Read this before update_carcass to get the parameters to change, and after changes to see the result.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_design(&self) -> CallToolResult {
        self.with_engine(|engine| views::structured(&views::design(engine)))
            .await
    }

    #[tool(
        description = "The cut list of the current design: one row per part to cut, with its piece, role, material, finished length, width and thickness in millimeters, quantity, grain and banded edges (L1 and L2 are the long edges, W1 and W2 the short ones). `rows` is for reading and `csv` is the same list ready for a spreadsheet or panel saw optimizer.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_cut_list(&self) -> CallToolResult {
        self.with_engine(|engine| match engine.cut_list() {
            Ok(rows) => views::structured(&views::Output {
                csv: joinwright_output::cutlist::to_csv(&rows),
                rows: &rows,
            }),
            Err(error) => views::output_failed(&error),
        })
        .await
    }

    #[tool(
        description = "The hardware list of the current design: every fitting to buy (cam locks, dowels, shelf pins, screws) by catalog id, with how many. `rows` is for reading and `csv` is the same list for a spreadsheet.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_hardware_list(&self) -> CallToolResult {
        self.with_engine(|engine| match engine.hardware_list() {
            Ok(rows) => views::structured(&views::Output {
                csv: joinwright_output::hardware::to_csv(&rows),
                rows: &rows,
            }),
            Err(error) => views::output_failed(&error),
        })
        .await
    }

    #[tool(
        description = "The current design as a project file: `project` is the whole design (decisions only; parts are rebuilt from it) as one JSON object. Save it to keep the design, or pass it unchanged to import_project to load it again, here or on another server. It also shows the exact shape import_project expects.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn export_project(&self) -> CallToolResult {
        self.with_engine(|engine| {
            views::structured(&views::Export {
                project: engine.project(),
            })
        })
        .await
    }

    #[tool(
        description = "Replace the whole design with a project file, such as one export_project returned (call export_project to see the expected shape). The current design is discarded and the undo history cleared, so there is no undo past an import: if the current design matters, call export_project first and keep its result. Every piece is rebuilt and checked before anything changes; a project that can't be read is refused with INVALID_PROJECT, and one that fails its checks with the engine's code, and either way the design is unchanged.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn import_project(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ImportProjectArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        let text = serde_json::Value::Object(args.project).to_string();
        // `from_json` checks the schema version, so an unsupported one is refused here
        // as INVALID_PROJECT and the engine's UNSUPPORTED_SCHEMA is never reached.
        let project = match Project::from_json(&text) {
            Ok(project) => project,
            Err(error) => return views::invalid_project(&error),
        };
        self.change(move |engine| engine.load(project)).await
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

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temporary() {
        let path =
            std::env::temp_dir().join(format!("joinwright-save-{}.json", std::process::id()));
        let mut tmp = path.clone().into_os_string();
        tmp.push(".tmp");
        std::fs::write(&path, "old").unwrap();

        let project = Project::new(&Catalog::builtin());
        save(&project, &path).unwrap();
        assert_eq!(
            Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            project
        );
        assert!(!PathBuf::from(&tmp).exists());
        std::fs::remove_file(&path).unwrap();
    }

    #[tokio::test]
    async fn a_panic_in_engine_work_is_an_internal_error_and_the_server_carries_on() {
        let server = JoinwrightServer::new(Catalog::builtin());
        let result = server
            .with_engine(|_| -> CallToolResult { panic!("boom") })
            .await;
        assert_eq!(result.is_error, Some(true));
        let body = result.structured_content.unwrap();
        assert_eq!(body["code"], "INTERNAL_ERROR");
        assert!(body["message"].as_str().unwrap().contains("boom"), "{body}");
        // The lock was released and the engine still answers.
        let design = server
            .with_engine(|engine| views::structured(&views::design(engine)))
            .await;
        assert_eq!(design.structured_content.unwrap()["revision"], 0);
    }

    #[test]
    fn a_failed_save_names_the_file() {
        // A file stands where the project's folder would go, so the save can't happen.
        let blocker =
            std::env::temp_dir().join(format!("joinwright-blocker-{}", std::process::id()));
        std::fs::write(&blocker, "").unwrap();
        let path = blocker.join("project.json");
        let error = save(&Project::new(&Catalog::builtin()), &path).unwrap_err();
        let _ = std::fs::remove_file(&blocker);
        assert!(error.contains(&path.display().to_string()), "{error}");
    }
}
