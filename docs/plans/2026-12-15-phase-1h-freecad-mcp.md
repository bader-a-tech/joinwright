# Joinwright as FreeCAD's MCP server (plan 1H) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Any AI agent drives FreeCAD through Joinwright's MCP server: general FreeCAD tools on any document, and the furniture tools on top, creating real FreeCAD objects in the open document.

**Architecture:** See [docs/design/2026-12-15-freecad-mcp.md](../design/2026-12-15-freecad-mcp.md). The MCP server runs on a background thread inside FreeCAD's Rust add-on; each tool call is a job run on FreeCAD's main thread. Tools are written once against a `Cad` trait, implemented for real with PyO3 and as a fake for `cargo test`. `joinwright-mcp.exe` becomes a stdio bridge.

**Tech Stack:** Rust 2024, rmcp 3.14 (server and client), tokio, axum, PyO3 0.30 abi3-py311, FreeCAD 26.3 at `D:\FreeCAD`.

---

## Ground rules

- Test first, watch it fail, then implement. Gates before every commit: fmt, clippy `-D warnings`, `cargo test --workspace --all-features`, and `cargo xtask freecad-check --freecad D:\FreeCAD` from Task 4 on.
- Never start the FreeCAD GUI; I do the GUI check. Stop only processes you start.
- Rust only. The add-on keeps its two-line `InitGui.py`; no other Python files in the repo. Python sent to FreeCAD from Rust (PyO3 `call_method`, or short expressions where the API has no other way in) is fine.
- Commits use the plan's messages, no Co-Authored-By or Claude trailer. Prose in my voice, no em or en dashes.
- Keep the furniture engine, joinery, checks, outputs and the golden test untouched, except where a task says.

## File structure

- `crates/joinwright-cad/` (new): `src/lib.rs` the `Cad` trait and its types, `src/fake.rs` the in-memory `FakeCad`, `src/jobs.rs` the job queue (`CadHandle`, `JobQueue`).
- `crates/joinwright-mcp/src/lib.rs`: the server holds a `CadHandle`; `src/tools/freecad.rs` general tools; `src/tools/furniture.rs` furniture tools; `src/bridge.rs` the stdio bridge; `src/main.rs` the bridge binary.
- `crates/joinwright-freecad/src/`: `cad.rs` (`FreeCad`, the real `Cad`), `server.rs` (server thread, Qt timer drain, `serve()`), `draw.rs` reused for furniture.
- `crates/joinwright-scene/`: keeps `scene.rs`; `watch.rs` is removed.
- `xtask/src/main.rs`: `freecad-check` runs a scripted MCP session against headless FreeCAD.

---

### Task 1: The `Cad` trait, the fake and the job queue

**Files:** `crates/joinwright-cad/` (new crate in the workspace).

- [x] **Step 1: Types.** In millimeters and degrees as `f64` (FreeCAD's own units; the furniture engine keeps `Length`):
  - `Vector { x, y, z }`, `Rotation { axis: Vector, angle }`, `Placement { position, rotation }`, `BoundBox { min, max }`.
  - `ObjectInfo { name, label, type_id, parent: Option<String>, visible: bool, bounds: Option<BoundBox> }` and `ObjectDetail { info, placement: Option<Placement>, volume: Option<f64>, area: Option<f64>, properties: BTreeMap<String, PropertyValue> }`.
  - `PropertyValue` (tagged): `Number(f64)`, `Length(f64)`, `Angle(f64)`, `Integer(i64)`, `Text(String)`, `Bool(bool)`, `Vector(Vector)`, `Color([f64; 3])`, `Placement(Placement)`, `Other(String)` (read only, FreeCAD's text form).
  - `ShapeSpec` (tagged `kind`): `Box { length, width, height }`, `Cylinder { radius, height }`, `Sphere { radius }`, `Cone { radius1, radius2, height }`, `Torus { radius1, radius2 }`. `BooleanOp { Cut, Fuse, Common }`. `ExportFormat { Step, Iges, Stl, Obj, Brep }`. `ViewDirection { Isometric, Front, Back, Top, Bottom, Left, Right }`.
  - Every type derives `Serialize`, `Deserialize`, `JsonSchema`, with doc comments written for an AI reader.
  - `CadError { kind: CadErrorKind, message }` with kinds `NoDocument`, `NoObject`, `InvalidArgument`, `NotPossible`, `NoGui`, `Disabled`, `Failed`.
- [x] **Step 2: The trait.** Synchronous, called on FreeCAD's main thread:
  ```rust
  pub trait Cad {
      fn documents(&mut self) -> Result<Vec<DocumentInfo>, CadError>; // name, label, file, modified, objects
      fn new_document(&mut self, name: &str) -> Result<DocumentInfo, CadError>;
      fn open_document(&mut self, path: &str) -> Result<DocumentInfo, CadError>;
      fn save_document(&mut self, doc: &str, path: Option<&str>) -> Result<DocumentInfo, CadError>;
      fn close_document(&mut self, doc: &str) -> Result<(), CadError>;
      fn objects(&mut self, doc: &str) -> Result<Vec<ObjectInfo>, CadError>;
      fn object(&mut self, doc: &str, name: &str) -> Result<ObjectDetail, CadError>;
      fn transaction<T>(&mut self, doc: &str, title: &str, f: impl FnOnce(&mut Self) -> Result<T, CadError>) -> Result<T, CadError> where Self: Sized;
      fn create_shape(&mut self, doc: &str, spec: &ShapeSpec, label: Option<&str>, placement: Option<&Placement>) -> Result<ObjectInfo, CadError>;
      fn extrude_profile(&mut self, doc: &str, points: &[[f64; 2]], plane: Plane, height: f64, label: Option<&str>) -> Result<ObjectInfo, CadError>;
      fn boolean(&mut self, doc: &str, op: BooleanOp, base: &str, tools: &[String], label: Option<&str>) -> Result<ObjectInfo, CadError>;
      fn fillet(&mut self, doc: &str, object: &str, edges: Option<&[u32]>, radius: f64, chamfer: bool) -> Result<ObjectInfo, CadError>;
      fn set_placement(&mut self, doc: &str, object: &str, placement: &Placement) -> Result<ObjectInfo, CadError>;
      fn set_property(&mut self, doc: &str, object: &str, property: &str, value: &PropertyValue) -> Result<ObjectDetail, CadError>;
      fn delete_objects(&mut self, doc: &str, names: &[String]) -> Result<(), CadError>;
      fn measure(&mut self, doc: &str, a: &str, b: Option<&str>) -> Result<Measurement, CadError>;
      fn export(&mut self, doc: &str, objects: Option<&[String]>, format: ExportFormat, path: &str) -> Result<ExportInfo, CadError>;
      fn view_image(&mut self, doc: &str, direction: ViewDirection, width: u32, height: u32) -> Result<Vec<u8>, CadError>; // PNG
      fn undo(&mut self, doc: &str) -> Result<(), CadError>;
      fn redo(&mut self, doc: &str) -> Result<(), CadError>;
      fn recompute(&mut self, doc: &str) -> Result<(), CadError>;
      fn run_python(&mut self, code: &str) -> Result<String, CadError>;
      // Furniture
      fn furniture_design(&mut self, doc: &str) -> Result<Option<String>, CadError>; // project JSON stored in the document
      fn set_furniture(&mut self, doc: &str, project_json: &str, scene: &joinwright_scene::Scene) -> Result<DrawReport, CadError>;
  }
  ```
  `Plane { Xy, Xz, Yz }`. `transaction` may be shaped differently if the borrow checker asks; keep one transaction per changing tool call.
- [x] **Step 3: `FakeCad`.** In memory: documents, objects with bounds from their specs and placements, booleans combining bounds (cut keeps the base's bounds), undo and redo as snapshots per transaction, `view_image` returning a tiny fixed PNG, `run_python` returning `Disabled`, and the furniture design stored per document with the scene's solids as objects. Tests cover each method's happy path and its main error.
- [x] **Step 4: Jobs.** `CadHandle` (cheap to clone, `Send + Sync`) with `async fn run<T: Send + 'static>(&self, job: impl FnOnce(&mut dyn CadRun) -> T + Send + 'static) -> Result<T, CadError>`, a bounded channel to a `JobQueue` owned by the main thread with `fn drain(&self, cad: &mut impl Cad, budget: Duration)` and `fn wait_and_drain(...)` for the headless loop. A job not picked up within 60 s fails with `Failed("FreeCAD is busy")`. `CadHandle::inline(FakeCad)` runs jobs at once for tests. If generics fight `dyn`, use an object safe sub trait for jobs; describe the shape you chose in the report.
- [x] **Step 5:** Gates, commit "Describe what an agent can do in FreeCAD".

### Task 2: Furniture tools on a document

**Files:** `crates/joinwright-mcp/src/{lib.rs,tools/furniture.rs,views.rs}`, its tests.

- [x] **Step 1: Tests first** (port the existing integration tests to a server built on `CadHandle::inline(FakeCad)`): every furniture tool takes `document` (the FreeCAD document name; `new_document` first). `add_carcass` stores the project JSON in the document and draws it; a second server built on the same fake sees the same design (the document is the source of truth); `undo` (Task 3's FreeCAD undo) restores the previous design; refusals leave the document unchanged; `get_cut_list`, `get_hardware_list`, `export_project`, `import_project` work per document. Two documents hold two independent designs.
- [x] **Step 2: Implement.** The server keeps no engine between calls: each furniture call reads the design from the document, builds an `Engine` from it (`Engine::load`), applies the command, and on success writes the new project JSON and the redrawn scene in one transaction. Remove the engine's own undo and redo tools from MCP (FreeCAD's undo replaces them) and the `--project` autosave. Keep `INVALID_ARGUMENTS`, the error codes and the change list in results.
- [x] **Step 3:** Gates, commit "Keep the furniture design in the FreeCAD document".

### Task 3: General FreeCAD tools

**Files:** `crates/joinwright-mcp/src/tools/freecad.rs`, tests.

- [ ] **Step 1: Tests first** with the fake: each tool in the design's table maps its arguments to the trait call, returns structured JSON plus a short text summary, and maps `CadError` kinds to tool errors with codes `NO_DOCUMENT`, `NO_OBJECT`, `INVALID_ARGUMENTS`, `NOT_POSSIBLE`, `NO_GUI`, `DISABLED`, `FREECAD_FAILED`. `view_image` returns MCP image content (`image/png`, base64). `run_python` is only listed when `JOINWRIGHT_ALLOW_PYTHON=1` was set when the server started (pass it in as a setting so tests don't touch the environment). Argument bounds: lengths finite, positive where they must be, at most 100 m; images 64 to 4096 pixels; profiles 3 to 10000 points; paths absolute.
- [ ] **Step 2: Implement** the tools with `#[tool]` descriptions written for an agent: say what the tool does, what it returns, which tool usually comes before it, and the units (millimeters, degrees).
- [ ] **Step 3: Instructions.** Rewrite `INSTRUCTIONS`: Joinwright drives FreeCAD; start with `list_documents`; for furniture use the furniture tools, which build exact parts with every hole; everything is millimeters; each change is one undo step.
- [ ] **Step 4:** Gates, commit "Give agents the FreeCAD tools".

### Task 4: The real `Cad` inside FreeCAD

**Files:** `crates/joinwright-freecad/src/{cad.rs,server.rs,lib.rs,draw.rs}`, remove `crates/joinwright-scene/src/watch.rs` and its tests, `xtask/src/main.rs`.

- [ ] **Step 1: `FreeCad`** implements `Cad` with PyO3 on the main thread: `App.newDocument`, `openDocument`, `saveAs`/`save`, `closeDocument`; objects from `doc.Objects` (`Name`, `Label`, `TypeId`, `getParentGroup`, `Visibility`, `Shape.BoundBox`); shapes as parametric `Part::Box`, `Part::Cylinder`, `Part::Sphere`, `Part::Cone`, `Part::Torus`; profiles as a `Part::Feature` holding `Part.makePolygon` closed and faced, then a `Part::Extrusion`; booleans as `Part::Cut`, `Part::MultiFuse`, `Part::MultiCommon`; fillets as `Part::Fillet` / `Part::Chamfer`; placement with `App.Placement(App.Vector, App.Rotation(axis, angle))`; properties read with `PropertiesList` and `getTypeIdOfProperty`, written by type; `measure` with `Shape.distToShape`; export through `Import.export` (STEP, IGES), `Mesh.export` (STL, OBJ) and `Shape.exportBrep`; `view_image` through the active view's `saveImage` to a temp file (refused with `NoGui` headless); undo and redo with `doc.undo()`/`doc.redo()`; transactions with `openTransaction`/`commitTransaction`/`abortTransaction`. The furniture design is a string property `JoinwrightProject` on a `App::DocumentObjectGroup` labelled "Joinwright", and pieces are drawn under it with the existing `draw.rs` (now inside the transaction).
- [ ] **Step 2: Server.** `install()` (called by `InitGui.py`) starts the tokio runtime and the HTTP server on `127.0.0.1:{JOINWRIGHT_PORT or 47652}` on a background thread and a Qt timer (30 ms) that drains jobs with a 20 ms budget; it writes "Joinwright: agents can connect at http://127.0.0.1:47652/mcp" to the Report view, or a clear warning if the port is taken. `serve()` does the same headless and drains in a loop until the process ends. Panics in a job become `Failed` errors, never unwinding into Qt.
- [ ] **Step 3: Check in headless FreeCAD.** `cargo xtask freecad-check` installs the add-on, starts `FreeCADCmd -c "import joinwright_freecad; joinwright_freecad.serve()"` with a free port, connects an rmcp client and runs a scripted session: new document; a 100 x 60 x 40 box and a cylinder r 10 h 40 through it; `boolean cut` and check the volume is 240000 − π·100·40 within 0.1%; `fillet` all edges of a box at 2 mm and check the volume drops; `set_placement` and check the bounds moved; `export` STEP to a temp folder and check the file starts with `ISO-10303-21`; `undo` the last change and check it is gone; then `add_carcass` with the reference bookcase and check 8 boards in the document with the existing volume and cut checks; `save_document` to a temp `.FCStd`, `close_document`, `open_document` and `get_design` returns the same bookcase. It stops the FreeCAD process it started.
- [ ] **Step 4:** Gates (all, including the new check), commit "Run the MCP server inside FreeCAD".

### Task 5: The stdio bridge

**Files:** `crates/joinwright-mcp/src/{bridge.rs,main.rs}`, tests.

- [ ] **Step 1: Tests first.** A bridge pointed at a test HTTP server (built on the fake) lists the same tools as the server and forwards a call and its result unchanged; pointed at a closed port it still lists the tools, and a call returns a tool error with code `FREECAD_NOT_RUNNING` whose message tells the agent to ask the user to start FreeCAD with the Joinwright add-on; when the server comes up later, the next call works without restarting the bridge.
- [ ] **Step 2: Implement.** `joinwright-mcp` with no arguments runs the bridge to `http://127.0.0.1:47652/mcp`; `--url URL` points elsewhere (loopback only); `--help` explains. The tool list comes from the same router the server uses. The old standalone mode goes away.
- [ ] **Step 3:** Gates, commit "Bridge stdio clients to FreeCAD".

### Task 6: Docs

- [ ] README: what Joinwright is now (an MCP server for FreeCAD, with furniture tools), install, connecting over HTTP (Claude Code: `claude mcp add --transport http joinwright http://127.0.0.1:47652/mcp`) and over stdio through the bridge (Claude Desktop config), the tool table, a sample session. Roadmap: plan 1H done, 1G continues on top, notes for later (Sketcher and PartDesign tools, TechDraw, hand edits back into the furniture design, Mac and Linux, Addon Manager). Commit "Document Joinwright as FreeCAD's MCP server".

## After the tasks

I start FreeCAD with the add-on, connect an MCP client over HTTP, run a real session (a bracket from shapes, then a kitchen unit from the furniture tools in the same document), take screenshots through `view_image`, and merge. Then plan 1G continues with drawers and handles.
