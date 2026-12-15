//! The furniture tools. The design lives in the FreeCAD document the agent names: each
//! call reads it, builds an engine from it, and a change writes the new design and its
//! redrawn boards back in one FreeCAD transaction, so FreeCAD's undo takes both back
//! together. Nothing is kept between calls, so the engine can never disagree with the
//! document.

use crate::{Checked, JoinwrightServer, views};
use joinwright_cad::{Cad, CadExt};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{PieceId, Placement};
use joinwright_core::project::Project;
use joinwright_core::template::{CarcassParams, Template};
use joinwright_core::units::Length;
use joinwright_engine::{Applied, Command, Engine, Rejection};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;

/// The `document` every furniture tool takes.
const DOCUMENT: &str = "The name of the open FreeCAD document to work in: the `name` list_documents or new_document returned, not its label.";

/// Arguments of the tools that only read a document's design.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocumentArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
}

/// Arguments of `add_carcass`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCarcassArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// A name for the new piece, unique in the design, such as "Bookcase" or "Hall
    /// cabinet". At most 200 characters, and not blank.
    name: String,
    /// The carcass to build. Lengths are millimeters, as numbers or decimal strings.
    /// Material, edge band and hardware ids come from get_catalog.
    carcass: CarcassParams,
    /// Where the carcass stands in the room: `x`, `y` and `z` of its front left bottom
    /// corner in millimeters and `rotation` in quarter turns, exactly as place_piece
    /// takes them. Leave it out to have it stand in a row beside the placed pieces.
    #[serde(default)]
    placement: Option<Placement>,
}

/// Arguments of `place_piece`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlacePieceArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The id of the piece to place, as get_design shows it.
    piece_id: u32,
    /// Where the piece's front left bottom corner stands along the room's x axis, in
    /// millimeters, within 100000 of 0. Leave out x, y and z together to take the
    /// placement away.
    x: Option<Length>,
    /// Where that corner stands along the room's y axis, which runs from the front
    /// toward the back, in millimeters, within 100000 of 0.
    y: Option<Length>,
    /// The height of that corner above the floor in millimeters: 0 for a piece standing
    /// on the floor, the height of its underside for a wall unit.
    z: Option<Length>,
    /// Quarter turns counterclockwise seen from above, about that corner, from 0 to 3.
    /// 0, the default, leaves the fronts facing -y; 1 turns them to face +x, 2 to
    /// face +y and 3 to face -x.
    rotation: Option<u8>,
}

/// Arguments of `update_carcass`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateCarcassArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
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
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The id of the piece to rename, as get_design shows it.
    piece_id: u32,
    /// The new name: unique in the design, not blank, at most 200 characters.
    name: String,
}

/// Arguments of `remove_piece`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePieceArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The id of the piece to remove, as get_design shows it.
    piece_id: u32,
}

/// Arguments of `import_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportProjectArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The project file as one JSON object: the `project` object export_project
    /// returns, or the contents of a saved project file. It needs
    /// `schema_version`, `catalog_version` (matching get_catalog's `version`) and
    /// `pieces`, each with `id`, `name`, `template` and that template's parameters.
    project: serde_json::Map<String, serde_json::Value>,
}

/// Where a change starts from: the document's design, or for an import that replaces
/// it anyway, an empty design when the stored one can't be used.
#[derive(Clone, Copy)]
enum Start {
    Stored,
    StoredOrEmpty,
}

/// An engine holding the design stored in `document` (empty if it has none), or the
/// tool result explaining why it can't be read.
fn engine_from(
    document: &str,
    stored: Option<&str>,
    catalog: &Catalog,
) -> Result<Engine, CallToolResult> {
    let mut engine = Engine::new(catalog.clone());
    let Some(text) = stored else {
        return Ok(engine);
    };
    let project =
        Project::from_json(text).map_err(|error| views::invalid_stored_design(document, &error))?;
    engine
        .load(project)
        .map_err(|rejection| views::invalid_stored_design(document, &rejection))?;
    Ok(engine)
}

/// One furniture change, run on FreeCAD's main thread: read the design, apply
/// `command`, and if anything changed, write the design and redraw the boards in one
/// transaction called `title`. A refused command writes nothing, and neither does one
/// that leaves the design as it was, so neither leaves an undo step.
fn change(
    cad: &mut dyn Cad,
    document: &str,
    title: &str,
    catalog: &Catalog,
    start: Start,
    command: impl FnOnce(&mut Engine) -> Result<Applied, Rejection>,
) -> CallToolResult {
    let stored = match cad.furniture_design(document) {
        Ok(stored) => stored,
        Err(error) => return views::cad_error(&error),
    };
    // `broken` is a stored design that can't be used, which an import replaces even
    // with an empty design.
    let (mut engine, broken) = match (engine_from(document, stored.as_deref(), catalog), start) {
        (Ok(engine), _) => (engine, false),
        (Err(_), Start::StoredOrEmpty) => (Engine::new(catalog.clone()), true),
        (Err(result), Start::Stored) => return result,
    };
    let before = engine.project().clone();
    let applied = match command(&mut engine) {
        Ok(applied) => applied,
        Err(rejection) => return views::refused(&rejection),
    };
    if !broken && *engine.project() == before {
        return views::applied(&applied, None);
    }
    let scene = joinwright_scene::build(engine.pieces(), engine.catalog());
    let json = engine.project().to_json();
    match cad.transaction(document, title, |cad| {
        cad.set_furniture(document, &json, &scene)
    }) {
        Ok(drawn) => views::applied(&applied, Some(&drawn)),
        Err(error) => views::cad_error(&error),
    }
}

impl JoinwrightServer {
    /// Runs one furniture change in `document` on FreeCAD's main thread.
    async fn change(
        &self,
        document: String,
        title: String,
        start: Start,
        command: impl FnOnce(&mut Engine) -> Result<Applied, Rejection> + Send + 'static,
    ) -> CallToolResult {
        let catalog = self.catalog.clone();
        self.cad
            .run(move |cad| change(cad, &document, &title, &catalog, start, command))
            .await
            .unwrap_or_else(|error| views::cad_error(&error))
    }

    /// Reads `document`'s design on FreeCAD's main thread, then builds the engine and
    /// the result with `view` on a blocking thread, so FreeCAD isn't held up by it.
    async fn read(
        &self,
        document: String,
        view: impl FnOnce(&str, &Engine) -> CallToolResult + Send + 'static,
    ) -> CallToolResult {
        let name = document.clone();
        let stored = match self.cad.run(move |cad| cad.furniture_design(&name)).await {
            Ok(Ok(stored)) => stored,
            Ok(Err(error)) | Err(error) => return views::cad_error(&error),
        };
        let catalog = self.catalog.clone();
        Self::blocking(
            move || match engine_from(&document, stored.as_deref(), &catalog) {
                Ok(engine) => view(&document, &engine),
                Err(result) => result,
            },
        )
        .await
    }
}

#[tool_router(router = furniture_tools, vis = "pub(crate)")]
impl JoinwrightServer {
    #[tool(
        description = "The catalog: materials, edge bands, hardware and the design rules, with the ids the furniture tools take. Call it before add_carcass.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_catalog(&self) -> Result<CallToolResult, McpError> {
        Ok(views::structured(&*self.catalog))
    }

    #[tool(
        description = "Add a new carcass (a box of two sides, top, bottom, optional back and shelves) to the furniture design in a FreeCAD document, and draw its boards there with every hole and groove. A `base` stands it on a plinth or legs, and `fronts` gives it doors on cup hinges and drawers with their boxes and runners, with a catalog `handle` on every front if you name one. Its `sections` are listed from the bottom up: the first section is the lowest front, the last the highest. Returns the new piece's id in `added`, which update_carcass, rename_piece and remove_piece take, every part it created by label, in `drawn` how many boards and fittings (handles and legs) were drawn, and any `warnings`, such as a sagging shelf or a door too wide, which keep the carcass but are worth telling the user. A refused carcass leaves the document unchanged; read the error's code and message, fix the parameters and call again. Lengths are millimeters. If the call times out, call get_design before trying again, because the change may have been made.",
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
        let title = format!("Add {}", args.name);
        self.change(args.document, title, Start::Stored, move |engine| {
            engine.apply(Command::AddPiece {
                name: args.name,
                template: Template::Carcass(args.carcass),
                placement: args.placement,
            })
        })
        .await
    }

    #[tool(
        description = "Replace the parameters of an existing carcass, for example to change its size, shelves, back, base, fronts or handle. The whole carcass is rebuilt, checked and redrawn; the result lists every part that was added, removed, moved, resized or modified, and any warnings for the design. Call get_design first to get the current parameters. A refused change leaves the document unchanged, and FreeCAD's undo takes back a kept one. Lengths are millimeters. If the call times out, call get_design before trying again, because the change may have been made.",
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
        let title = format!("Change piece {}", args.piece_id);
        self.change(args.document, title, Start::Stored, move |engine| {
            engine.apply(Command::UpdatePiece {
                piece: PieceId(args.piece_id),
                template: Template::Carcass(args.carcass),
            })
        })
        .await
    }

    #[tool(
        description = "Give a piece a new name, which is also the name of its group in FreeCAD's tree. Names are unique in the design, so a name another piece already has is refused with NAME_TAKEN. The parts and their labels do not change. If the call times out, call get_design before trying again, because the change may have been made.",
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
        let title = format!("Rename piece {}", args.piece_id);
        self.change(args.document, title, Start::Stored, move |engine| {
            engine.apply(Command::RenamePiece {
                piece: PieceId(args.piece_id),
                name: args.name,
            })
        })
        .await
    }

    #[tool(
        description = "Remove a piece and all its boards from the design and the FreeCAD document. FreeCAD's undo brings it back. Objects in the document that are not Joinwright's are never touched. If the call times out, call get_design before trying again, because the change may have been made.",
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
        let title = format!("Remove piece {}", args.piece_id);
        self.change(args.document, title, Start::Stored, move |engine| {
            engine.apply(Command::RemovePiece {
                piece: PieceId(args.piece_id),
            })
        })
        .await
    }

    #[tool(
        description = "Stand a piece where it goes in the room, so FreeCAD shows it there. `x`, `y` and `z` are where its origin stands, in millimeters: the origin is the front left bottom corner of the carcass, on the floor under the front edge of its left side, with doors and drawer fronts standing in front of it. The room's axes are +x to the right along the front, +y from the front toward the back, and +z up. `rotation` turns the piece about that corner in quarter turns counterclockwise seen from above, before it moves: 0 leaves its fronts facing -y, 1 turns them to face +x, 2 to face +y and 3 to face -x. A piece placed nowhere stands in a row to the right of the placed ones. Leave out x, y, z and rotation to take a placement away. Moving a piece changes none of its parts, so the cut list and hardware list stay the same, and other pieces never move with it. Pieces whose boards overlap get a PIECES_OVERLAP warning; units side by side should touch, not overlap. get_design shows each piece's placement and `world_bounds`, the box its boards fill in the room. Each call is one undo step. If the call times out, call get_design before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn place_piece(
        &self,
        Parameters(Checked(args)): Parameters<Checked<PlacePieceArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        let placement = match (args.x, args.y, args.z, args.rotation) {
            (Some(x), Some(y), Some(z), rotation) => Some(Placement {
                x,
                y,
                z,
                rotation: rotation.unwrap_or(0),
            }),
            (None, None, None, None) => None,
            _ => {
                return views::invalid_arguments(
                    "give all of x, y, z (and rotation if the piece turns) to place the piece, or none of x, y, z and rotation to take its placement away",
                );
            }
        };
        let title = match placement {
            Some(_) => format!("Place piece {}", args.piece_id),
            None => format!("Unplace piece {}", args.piece_id),
        };
        self.change(args.document, title, Start::Stored, move |engine| {
            engine.apply(Command::PlacePiece {
                piece: PieceId(args.piece_id),
                placement,
            })
        })
        .await
    }

    #[tool(
        description = "The whole furniture design in a FreeCAD document: every piece with its id, name, template parameters exactly as stored, its `placement` in the room (null for a piece standing in the row of unplaced pieces) and `world_bounds`, the box its boards fill in the room, and every part with its label, role, material, size and position in millimeters in the piece's own frame, and its banded edges. Read this before update_carcass to get the parameters to change, and after changes to see the result. A document with no furniture has no pieces.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_design(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.read(args.document, |document, engine| {
            views::structured(&views::design(document, engine))
        })
        .await
    }

    #[tool(
        description = "The cut list of the furniture in a FreeCAD document: one row per part to cut, with its piece, role, material, finished length, width and thickness in millimeters, quantity, grain and banded edges (L1 and L2 are the long edges, W1 and W2 the short ones). `rows` is for reading and `csv` is the same list ready for a spreadsheet or panel saw optimizer.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_cut_list(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.read(args.document, |_, engine| match engine.cut_list() {
            Ok(rows) => views::structured(&views::Output {
                csv: joinwright_output::cutlist::to_csv(&rows),
                rows: &rows,
            }),
            Err(error) => views::output_failed(&error),
        })
        .await
    }

    #[tool(
        description = "The hardware list of the furniture in a FreeCAD document: every fitting to buy (cam locks, dowels, shelf pins, screws, hinges) by catalog id, with how many. `rows` is for reading and `csv` is the same list for a spreadsheet.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_hardware_list(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.read(args.document, |_, engine| match engine.hardware_list() {
            Ok(rows) => views::structured(&views::Output {
                csv: joinwright_output::hardware::to_csv(&rows),
                rows: &rows,
            }),
            Err(error) => views::output_failed(&error),
        })
        .await
    }

    #[tool(
        description = "The furniture design in a FreeCAD document as a project file: `project` is the whole design (decisions only; parts are rebuilt from it) as one JSON object. Pass it unchanged to import_project to load it into another document. It also shows the exact shape import_project expects. Saving the FreeCAD document saves the design too, so this is for moving a design, not for keeping it.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn export_project(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = match args {
            Ok(args) => args,
            Err(error) => return views::invalid_arguments(&error),
        };
        self.read(args.document, |_, engine| {
            views::structured(&views::Export {
                project: engine.project(),
            })
        })
        .await
    }

    #[tool(
        description = "Replace the whole furniture design in a FreeCAD document with a project file, such as one export_project returned (call export_project to see the expected shape), and redraw every board. The design that was there is replaced, as one step FreeCAD's undo can take back. Every piece is rebuilt and checked before anything changes; a project that can't be read is refused with INVALID_PROJECT, and one that fails its checks with the engine's code, and either way the document is unchanged. It also replaces a stored design that can no longer be read. If the call times out, call get_design before trying again, because the change may have been made.",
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
        let title = "Import project".to_string();
        self.change(args.document, title, Start::StoredOrEmpty, move |engine| {
            engine.load(project)
        })
        .await
    }
}
