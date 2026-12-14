# Phase 1D: the MCP server

> Work through the tasks in order. Each step is a checkbox; I tick it when it's done. Every task ends with a commit.

**Goal:** Any MCP client can design casework with Joinwright end to end: read the catalog, add and change carcasses, see every rejected change explained, undo, and get the cut list, hardware list and project file. It runs over stdio for desktop clients and over Streamable HTTP on localhost.

**Architecture:** A new crate, `joinwright-mcp`, with a library (the server) and a binary of the same name. The server holds one `joinwright_engine::Engine` behind `Arc<tokio::sync::Mutex<_>>`, shared by every session, so stdio and HTTP clients see one design. Tools speak the project file's own JSON, so what `export_project` returns can be edited and sent back. Tool parameter schemas come from `schemars` derives on the core types, behind an optional `schema` feature in `joinwright-core`. Rejections come back as tool errors (`is_error: true`) with a stable code, the full message and, for invalid designs, every issue.

**Tech stack:** Rust 2024 edition, `rmcp` 3.14.0 pinned exactly (official MCP SDK; MSRV 1.88, verified on this machine), `schemars` 1, `tokio`, `axum` 0.8 for HTTP, `tokio-util` for shutdown.

**Conventions used throughout:**

- Everything from earlier plans still holds. The code is the source of truth where it differs from plan text.
- `rmcp` changes quickly and its README on `main` is ahead of 3.14.0. Follow the API shown here, which was compiled and run against 3.14.0: `ContentBlock` (not `Content`), `ServerConfig` from `get_info`, `ReadResourceResult::new(..).into()` for `read_resource`, `ListResourcesResult::with_all_items(..)`. When in doubt, read the source in `~/.cargo/registry/src/*/rmcp-3.14.0`.
- Never write to stdout in the server: over stdio it is the JSON-RPC channel. Diagnostics go to stderr.
- Write files with the editor tools, not PowerShell `Set-Content` or `Out-File`, which add a byte order mark.
- Commit messages are short and in my voice. No co-author lines.

---

## File structure

```
Cargo.toml                                    add the mcp crate and its dependencies
crates/joinwright-core/
  Cargo.toml                                  optional `schema` feature
  src/units.rs                                lengths also accept JSON numbers; schema
  src/*.rs                                    JsonSchema derives behind the feature
  tests/schema.rs
crates/joinwright-engine/src/lib.rs           Rejection::code, Serialize for results
crates/joinwright-engine/src/changes.rs       Serialize for changes
crates/joinwright-output/src/{cutlist,hardware}.rs   Serialize for rows
crates/joinwright-mcp/
  Cargo.toml
  src/lib.rs                                  JoinwrightServer, tools, resources
  src/views.rs                                JSON shapes the tools return
  src/main.rs                                 stdio or HTTP, --project autosave
  tests/common/mod.rs                         in-process client harness
  tests/catalog.rs
  tests/design.rs
  tests/outputs.rs
```

---

### Task 1: Lengths and schemas in core

AI clients write `800` far more often than `"800"`, so a length also accepts a JSON number. The project file still writes strings, so nothing on disk changes. A number is turned into its shortest decimal text and parsed exactly like a string, so `18.5` means exactly 18.5 mm and `0.0005` is refused as too precise.

**Files:**
- Modify: `Cargo.toml` (add `schemars = "1"` to `[workspace.dependencies]`)
- Modify: `crates/joinwright-core/Cargo.toml`, `src/units.rs`, and the files of every type in `CarcassParams`
- Test: `crates/joinwright-core/tests/schema.rs`, plus unit tests in `units.rs`

- [ ] **Step 1: Write the failing tests**

Unit tests in `units.rs`:

```rust
#[test]
fn lengths_accept_json_numbers() {
    let parse = |json: &str| serde_json::from_str::<Length>(json);
    assert_eq!(parse("18").unwrap(), Length::mm(18));
    assert_eq!(parse("18.5").unwrap(), Length::tenth_mm(185));
    assert_eq!(parse("-3").unwrap(), Length::mm(-3));
    assert_eq!(parse("\"18.5\"").unwrap(), Length::tenth_mm(185));
    assert!(parse("0.0005").unwrap_err().to_string().contains("more precise"));
    assert!(parse("1e30").unwrap_err().to_string().contains("too large"));
    assert!(parse("true").is_err());
    // Still written as a string.
    assert_eq!(serde_json::to_string(&Length::tenth_mm(185)).unwrap(), "\"18.5\"");
}
```

Integration test `crates/joinwright-core/tests/schema.rs`, compiled only with the feature (`#![cfg(feature = "schema")]` at the top):

```rust
#![cfg(feature = "schema")]

use joinwright_core::template::CarcassParams;
use joinwright_core::units::Length;

#[test]
fn a_length_schema_takes_strings_and_numbers() {
    let schema = serde_json::to_value(schemars::schema_for!(Length)).unwrap();
    let text = schema.to_string();
    assert!(text.contains("\"string\"") && text.contains("\"number\""), "{text}");
}

#[test]
fn the_carcass_schema_lists_required_fields_and_rejects_extras() {
    let schema = serde_json::to_value(schemars::schema_for!(CarcassParams)).unwrap();
    let required: Vec<&str> = schema["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for field in ["width", "height", "depth", "material", "top_bottom", "back", "connector"] {
        assert!(required.contains(&field), "{field} missing from {required:?}");
    }
    assert_eq!(schema["additionalProperties"], false);
    for field in ["width", "fixed_shelves", "adjustable_shelves", "front_edge_band"] {
        let description = schema["properties"][field]["description"].as_str().unwrap_or_default();
        assert!(!description.is_empty(), "{field} needs a description for AI clients");
    }
}
```

`serde_json` is already a dependency of core; add `schemars` as a dev-dependency too so the test compiles under the feature.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core --features schema`
Expected: `lengths_accept_json_numbers` fails (numbers are refused today) and `schema.rs` fails to compile (no `JsonSchema`).

- [ ] **Step 3: Accept numbers**

Replace `Length`'s `Deserialize` with a visitor that takes `visit_str`, `visit_i64`, `visit_u64` and `visit_f64`. Integers format with `to_string()`; floats must be finite and format with `format!("{value}")` (Rust prints the shortest text that round-trips, so `18.5` stays `18.5`). Every path ends in `Length::parse_mm`. The `expecting` text is "millimeters as a number or a decimal string, such as 18 or \"18.5\"".

- [ ] **Step 4: Add the schemas**

In `crates/joinwright-core/Cargo.toml`:

```toml
[features]
schema = ["dep:schemars"]

[dependencies]
schemars = { workspace = true, optional = true }
```

Derive `schemars::JsonSchema` with `#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]` on: `MaterialId`, `EdgeBandId`, `HardwareId`, `PieceId`, `TopBottomStyle`, `BackStyle`, `Connector`, `CarcassParams`, `Template`. Check each type's serde attributes (`transparent`, `tag`, `deny_unknown_fields`, `default`) are honoured by schemars 1; they are, but confirm in the generated schema.

Implement `JsonSchema` for `Length` by hand under the feature:

```rust
#[cfg(feature = "schema")]
impl schemars::JsonSchema for Length {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Length".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Millimeters, exact to 1 micrometer: a number such as 18 or 18.5, or the same as a string.",
            "oneOf": [
                { "type": "number" },
                { "type": "string", "pattern": "^-?([0-9]+\\.?[0-9]*|\\.[0-9]+)$" }
            ]
        })
    }
}
```

Give every `CarcassParams` field and every enum variant a doc comment an AI can act on, with units and what each choice means (for example "Outside width of the carcass in millimeters", "Heights of fixed shelf undersides above the floor, in millimeters", "Requested heights of adjustable shelf undersides; each snaps to the nearest pin row"). The doc comments become schema descriptions.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core --features schema`, then `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo fmt --all -- --check`.
Expected: all pass and clean.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-core/
git commit -m "Accept numeric lengths and add schemas for AI clients"
```

---

### Task 2: Results a client can read

**Files:**
- Modify: `crates/joinwright-engine/src/lib.rs`, `src/changes.rs`, `Cargo.toml` (add `serde`)
- Modify: `crates/joinwright-output/src/cutlist.rs`, `src/hardware.rs`, `Cargo.toml` (add `serde`)
- Test: unit tests in those files

- [ ] **Step 1: Write the failing tests**

In the engine, a test that every `Rejection` variant has a distinct, stable code:

```rust
#[test]
fn rejection_codes_are_stable() {
    assert_eq!(Rejection::NothingToUndo.code(), "NOTHING_TO_UNDO");
    assert_eq!(Rejection::UnknownPiece(PieceId(3)).code(), "UNKNOWN_PIECE");
    assert_eq!(Rejection::Invalid(Report::default()).code(), "INVALID_DESIGN");
}
```

List every variant in one test and check the codes are distinct and `SCREAMING_SNAKE_CASE`. Codes: `UNKNOWN_PIECE`, `CATALOG_MISMATCH`, `DUPLICATE_PIECE_ID`, `UNSUPPORTED_SCHEMA`, `TOO_MANY_PIECES`, `PIECE_LIMIT`, `EMPTY_NAME`, `NAME_TOO_LONG`, `NAME_TAKEN`, `HISTORY_INVALID`, `TEMPLATE`, `JOINERY`, `INVALID_DESIGN`, `NOTHING_TO_UNDO`, `NOTHING_TO_REDO`. Never rename one once released.

And a JSON shape test for an applied change:

```rust
#[test]
fn applied_changes_serialize_for_clients() {
    let change = Change { piece: PieceId(0), label: "F".into(), kind: ChangeKind::Moved { by: Vec3::mm(0, 0, 64) } };
    assert_eq!(
        serde_json::to_value(&change).unwrap(),
        serde_json::json!({ "piece": 0, "label": "F", "change": "moved", "by": { "x": "0", "y": "0", "z": "64" } })
    );
}
```

Use the real field names of `Change`; match whatever the struct holds. In the output crate, a test that a cut list row and a hardware row serialize with lengths as strings and the role in snake case.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-engine -p joinwright-output`
Expected: compile errors (`no method named code`, `Serialize` not implemented).

- [ ] **Step 3: Implement**

- `Rejection::code(&self) -> &'static str` with the codes above.
- `#[derive(Serialize)]` on `Applied`, `Change` (with `#[serde(flatten)]` on its kind), `ChangeKind` (`#[serde(tag = "change", rename_all = "snake_case")]`), `Aspect` (`snake_case`).
- `#[derive(Serialize)]` on `CutListRow` and `HardwareRow`. Banding pairs serialize as `{ "edge": "L1", "band": "pvc-2" }`: change the tuple to a small struct if that reads better, updating the CSV writer and tests.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test --workspace`, clippy with `-D warnings` and fmt check.
Expected: all pass and clean.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-engine/ crates/joinwright-output/
git commit -m "Give rejections stable codes and make results serializable"
```

---

### Task 3: The server and the catalog

**Files:**
- Modify: `Cargo.toml` (members, `joinwright-mcp`, and the dependencies below)
- Create: `crates/joinwright-mcp/Cargo.toml`, `src/lib.rs`, `src/views.rs`
- Create: `crates/joinwright-mcp/tests/common/mod.rs`, `tests/catalog.rs`

- [ ] **Step 1: Add the crate**

Root `[workspace.dependencies]`:

```toml
rmcp = { version = "=3.14.0", default-features = false, features = ["server", "macros", "transport-io", "transport-streamable-http-server"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread", "io-std", "sync", "net", "signal"] }
axum = { version = "0.8", default-features = false, features = ["http1", "tokio"] }
tokio-util = "0.7"
joinwright-mcp = { path = "crates/joinwright-mcp" }
```

If `default-features = false` drops something the macros need (for example `base64`), add that feature back rather than enabling `chrono`, and say so in the report.

`crates/joinwright-mcp/Cargo.toml`:

```toml
[package]
name = "joinwright-mcp"
description = "The Joinwright MCP server: design casework from any AI client"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-core = { workspace = true, features = ["schema"] }
joinwright-engine.workspace = true
joinwright-output.workspace = true
joinwright-check.workspace = true
rmcp.workspace = true
schemars.workspace = true
serde.workspace = true
serde_json.workspace = true
tokio.workspace = true
axum.workspace = true
tokio-util.workspace = true

[dev-dependencies]
rmcp = { workspace = true, features = ["client"] }

[lints]
workspace = true
```

- [ ] **Step 2: Write the test harness and the failing tests**

`tests/common/mod.rs` runs the server and a client in one process over `tokio::io::duplex`:

```rust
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
    Harness { client, server: task }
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
        assert_eq!(result.is_error, Some(true), "{tool} should have been refused: {result:?}");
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
```

Check the exact names (`CallToolRequestParams::new`, `with_arguments`, `RunningService`) against rmcp 3.14.0 and adapt if they differ.

`tests/catalog.rs`:

```rust
mod common;

use rmcp::model::ReadResourceRequestParams;

#[tokio::test]
async fn the_server_introduces_itself() {
    let h = common::start().await;
    let info = h.client.peer_info().expect("server info");
    let server = info.server_info.as_ref().expect("named");
    assert_eq!(server.name, "joinwright");
    assert!(info.instructions.as_deref().unwrap_or_default().contains("get_catalog"));
    h.stop().await;
}

#[tokio::test]
async fn the_catalog_is_a_tool_and_a_resource() {
    let h = common::start().await;
    let catalog = h.ok("get_catalog", serde_json::json!({})).await;
    assert_eq!(catalog["version"], "2026.11.0");
    assert!(catalog["materials"].as_array().unwrap().iter().any(|m| m["id"] == "melamine-white-18"));

    let read = h.client.read_resource(ReadResourceRequestParams::new("joinwright://catalog")).await.unwrap();
    let text = serde_json::to_string(&read).unwrap();
    assert!(text.contains("melamine-white-18"));
    h.stop().await;
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p joinwright-mcp`
Expected: compile errors (`JoinwrightServer` doesn't exist).

- [ ] **Step 4: Write the server**

`src/lib.rs` (shape verified against 3.14.0; adapt names only where the compiler insists):

```rust
//! The Joinwright MCP server. One engine is shared by every session.

mod views;

use joinwright_core::catalog::Catalog;
use joinwright_engine::Engine;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, Implementation, ListResourcesResult, PaginatedRequestParams, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ServerCapabilities, ServerConfig,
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
        JoinwrightServer { engine: Arc::new(Mutex::new(Engine::new(catalog))) }
    }
}

#[tool_router]
impl JoinwrightServer {
    #[tool(description = "The catalog: materials, edge bands, hardware and the design rules, with the ids other tools take.")]
    async fn get_catalog(&self) -> Result<CallToolResult, McpError> {
        let engine = self.engine.lock().await;
        Ok(views::structured(engine.catalog()))
    }
}

#[tool_handler]
impl ServerHandler for JoinwrightServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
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
            return Err(McpError::resource_not_found("no such resource", Some(serde_json::json!({ "uri": request.uri }))));
        }
        let text = serde_json::to_string_pretty(self.engine.lock().await.catalog()).expect("the catalog serializes");
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(text, &request.uri).with_mime_type("application/json"),
        ])
        .into())
    }
}
```

`src/views.rs` starts with the success helper; later tasks add more:

```rust
//! The JSON shapes tools return.

use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;

/// A successful result: structured content plus the same JSON as text for clients that
/// only read text.
pub(crate) fn structured(value: &impl Serialize) -> CallToolResult {
    let json = serde_json::to_value(value).expect("tool results always serialize");
    let mut result = CallToolResult::structured(json.clone());
    result.content = vec![ContentBlock::text(serde_json::to_string_pretty(&json).expect("json prints"))];
    result
}
```

If `CallToolResult::structured` already fills the text content, drop the manual line. `Parameters` is unused until Task 4; leave the import out until then if clippy complains.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p joinwright-mcp`, then the workspace gates.
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-mcp/
git commit -m "Add the MCP server with the catalog"
```

---

### Task 4: Design tools

**Files:**
- Modify: `crates/joinwright-mcp/src/lib.rs`, `src/views.rs`
- Test: `crates/joinwright-mcp/tests/design.rs`

Tools, each taking a parameter struct deriving `Deserialize` and `schemars::JsonSchema` with `#[serde(deny_unknown_fields)]` and a doc comment per field:

| Tool | Parameters | Result |
|---|---|---|
| `add_carcass` | `name: String`, `carcass: CarcassParams` | applied change |
| `update_carcass` | `piece_id: u32`, `carcass: CarcassParams` | applied change |
| `rename_piece` | `piece_id: u32`, `name: String` | applied change |
| `remove_piece` | `piece_id: u32` | applied change |
| `undo` | none | applied change |
| `redo` | none | applied change |
| `get_design` | none | the design view |

An applied change is the engine's `Applied` serialized: `revision`, `added` (piece id or null), `changes`, `warnings`. The design view is:

```json
{
  "revision": 1,
  "catalog_version": "2026.11.0",
  "pieces": [{
    "id": 0, "name": "Bookcase", "template": "carcass",
    "carcass": { "...": "the parameters exactly as stored" },
    "parts": [{
      "label": "A", "role": "side", "material": "melamine-white-18",
      "size": { "x": "18", "y": "300", "z": "2000" },
      "position": { "x": "0", "y": "0", "z": "0" },
      "edge_banding": ["pos_y"]
    }]
  }]
}
```

A refusal is a tool error built with `CallToolResult::structured_error`, holding `{ "code": rejection.code(), "message": rejection.to_string(), "issues": [...] }`, where `issues` is the report's issues for `INVALID_DESIGN` and absent otherwise. Its text content is the message, so text-only clients still see everything. Put this in `views::refused(&Rejection)`.

- [ ] **Step 1: Write the failing tests**

`tests/design.rs`, at least:

```rust
mod common;

use serde_json::json;

#[tokio::test]
async fn an_ai_designs_a_bookcase_end_to_end() {
    let h = common::start().await;
    let added = h.ok("add_carcass", json!({ "name": "Bookcase", "carcass": common::bookcase() })).await;
    assert_eq!(added["added"], 0);
    assert_eq!(added["changes"].as_array().unwrap().len(), 8);

    let mut wider = common::bookcase();
    wider["width"] = json!(900);
    let changed = h.ok("update_carcass", json!({ "piece_id": 0, "carcass": wider })).await;
    let b = changed["changes"].as_array().unwrap().iter().find(|c| c["label"] == "B").unwrap();
    assert_eq!(b["change"], "moved");
    assert_eq!(b["by"]["x"], "100");

    let design = h.ok("get_design", json!({})).await;
    let parts = design["pieces"][0]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 8);
    assert_eq!(design["pieces"][0]["carcass"]["width"], "900");

    let undone = h.ok("undo", json!({})).await;
    assert_eq!(undone["revision"], 3);
    h.stop().await;
}

#[tokio::test]
async fn a_refused_change_explains_itself_and_changes_nothing() {
    let h = common::start().await;
    h.ok("add_carcass", json!({ "name": "Bookcase", "carcass": common::bookcase() })).await;

    let mut crowded = common::bookcase();
    crowded["fixed_shelves"] = json!([1000, 1005]);
    let error = h.refused("update_carcass", json!({ "piece_id": 0, "carcass": crowded })).await;
    assert_eq!(error["code"], "TEMPLATE");
    assert!(error["message"].as_str().unwrap().contains("too close"));

    let error = h.refused("remove_piece", json!({ "piece_id": 7 })).await;
    assert_eq!(error["code"], "UNKNOWN_PIECE");

    let error = h.refused("redo", json!({})).await;
    assert_eq!(error["code"], "NOTHING_TO_REDO");

    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["revision"], 1);
    assert_eq!(design["pieces"][0]["carcass"]["fixed_shelves"], json!(["1000"]));
    h.stop().await;
}

#[tokio::test]
async fn bad_arguments_are_tool_errors_not_crashes() {
    let h = common::start().await;
    let mut bad = common::bookcase();
    bad["colour"] = json!("red");
    let result = h.call("add_carcass", json!({ "name": "X", "carcass": bad })).await;
    assert_eq!(result.is_error, Some(true));
    let result = h.call("add_carcass", json!({ "name": "X", "carcass": { "width": "wide" } })).await;
    assert_eq!(result.is_error, Some(true));
    h.stop().await;
}

#[tokio::test]
async fn every_tool_has_a_schema_and_a_description() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    for name in ["get_catalog", "add_carcass", "update_carcass", "rename_piece", "remove_piece", "undo", "redo", "get_design"] {
        let tool = tools.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} missing"));
        assert!(tool.description.as_deref().is_some_and(|d| d.len() > 20), "{name} needs a real description");
    }
    let add = tools.iter().find(|t| t.name == "add_carcass").unwrap();
    let schema = serde_json::to_string(&add.input_schema).unwrap();
    assert!(schema.contains("adjustable_shelves") && schema.contains("Millimeters"));
    h.stop().await;
}
```

Also test rename (and a taken name refused with `NAME_TAKEN`), removal, and that two clients of one server see the same design (start one `JoinwrightServer`, clone it, serve both clones, change through one, read through the other).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-mcp --test design`
Expected: the tools are missing, so calls fail with "tool not found".

- [ ] **Step 3: Implement the tools and views**

Each tool locks the engine, runs one engine call, and returns `views::structured(&applied)` or `views::refused(&rejection)`. Never hold the lock across an await other than the lock itself. Tool descriptions say what the tool does and when to use it, in one or two sentences.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-mcp`, then the workspace gates.

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-mcp/
git commit -m "Add the design tools"
```

---

### Task 5: Outputs and project files

**Files:**
- Modify: `crates/joinwright-mcp/src/lib.rs`, `src/views.rs`
- Test: `crates/joinwright-mcp/tests/outputs.rs`

| Tool | Parameters | Result |
|---|---|---|
| `get_cut_list` | none | `{ "rows": [...], "csv": "..." }` |
| `get_hardware_list` | none | `{ "rows": [...], "csv": "..." }` |
| `export_project` | none | `{ "project": <the project JSON object> }` |
| `import_project` | `project: serde_json::Value` (the object `export_project` returns) | applied change |

`import_project` parses the value with `Project::from_json` on its text, so the schema version check and duplicate id check run, and a parse failure is a tool error with code `INVALID_PROJECT` and the parser's message. Then `Engine::load`.

- [ ] **Step 1: Write the failing tests**

`tests/outputs.rs`:

- The reference bookcase's hardware rows are exactly 12 `cam-15`, 12 `dowel-8x30` and 8 `shelf-pin-5`, and the CSV has a header and those rows.
- The cut list has 8 rows; side A is 2000 x 298 x 18 with its banding, and the CSV text matches `joinwright_output::cutlist::to_csv` of the same rows.
- Export, start a fresh server, import: the new server's `get_design` equals the old one's, apart from `revision`.
- Importing `{"schema_version": 99, ...}` gives `UNSUPPORTED_SCHEMA` or `INVALID_PROJECT` (whichever path catches it; assert the one the code takes), and `{"nonsense": true}` gives `INVALID_PROJECT`; the design is untouched after both.
- Outputs of an empty design are empty lists, not errors.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-mcp --test outputs`
Expected: tools not found.

- [ ] **Step 3: Implement**

Use the engine's `cut_list` and `hardware_list`; an error from either (which a valid design never gives) becomes a tool error with code `OUTPUT_FAILED`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-mcp`, then the workspace gates.

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-mcp/
git commit -m "Add cut list, hardware list and project file tools"
```

---

### Task 6: The binary: stdio, HTTP and autosave

**Files:**
- Create: `crates/joinwright-mcp/src/main.rs`
- Modify: `crates/joinwright-mcp/src/lib.rs` (project file support)
- Test: unit tests in `main.rs` and `lib.rs`, `tests/design.rs`

Usage:

```
joinwright-mcp [--project PATH] [--http [ADDRESS]]
```

- With no `--http`, serve over stdio.
- `--http` serves Streamable HTTP at `/mcp`, on `127.0.0.1:8765` by default. `ADDRESS` must be a loopback address (`127.0.0.1`, `::1` or `localhost` with a port); anything else is refused with a clear message, because the server has no authentication.
- `--project PATH` loads the project at `PATH` if it exists (refusing to start, with the reason on stderr, if it can't be loaded), and after every kept change (add, update, rename, remove, undo, redo, import) writes the project back atomically: write `PATH.tmp`, then rename over `PATH`. If saving fails, the change stays in memory and the tool result says so in a `saved: false` field with the reason; never fail silently.
- `--help` prints usage to stderr. Unknown arguments print usage and exit with code 2.

`JoinwrightServer` gains `with_project_file(catalog, path) -> Result<Self, String>` and saves under the same lock that applied the change, so two clients can't interleave writes.

HTTP, as verified against 3.14.0:

```rust
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

let shutdown = tokio_util::sync::CancellationToken::new();
let config = StreamableHttpServerConfig::default().with_cancellation_token(shutdown.child_token());
let service = StreamableHttpService::new(
    move || Ok(server.clone()),
    LocalSessionManager::default().into(),
    config,
);
let router = axum::Router::new().route_service("/mcp", service);
let listener = tokio::net::TcpListener::bind(address).await?;
eprintln!("Joinwright MCP server listening on http://{address}/mcp");
axum::serve(listener, router)
    .with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown.cancel();
    })
    .await?;
```

The factory clones the server, and every clone shares one engine, so HTTP sessions (and stateless requests from newer clients) all see one design. rmcp's default allowed hosts are the loopback names, so a request with a foreign `Host` header gets 403; keep that default.

stdio:

```rust
let running = server.serve(rmcp::transport::stdio()).await?;
running.waiting().await?;
```

- [ ] **Step 1: Write the failing tests**

- Argument parsing as a pure function `parse_args(&[String]) -> Result<Options, String>`: defaults, `--http`, `--http 127.0.0.1:9000`, `--http [::1]:9000`, `--http 0.0.0.0:9000` refused, `--project p.json`, an unknown flag refused.
- Autosave (in `tests/design.rs`, using a fresh path under `std::env::temp_dir()` with the process id in its name, removed at the end): add a carcass through a server made with `with_project_file`, then `Project::from_json` of the file holds that carcass; a refused change leaves the file as it was; a new server made from the same path starts with the same design.
- Loading a corrupt project file refuses to start with a message naming the file.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-mcp`
Expected: compile errors for the missing functions.

- [ ] **Step 3: Implement**

`main` uses `#[tokio::main]`, returns `std::process::ExitCode`, and prints every startup error to stderr.

- [ ] **Step 4: Run the tests, then try it for real**

Run: `cargo test -p joinwright-mcp`, then the workspace gates.

Then check both transports by hand and paste the output in the report:

- stdio: `cargo build -p joinwright-mcp`, then pipe an `initialize` request, an `initialized` notification and a `tools/list` request (one JSON object per line) into `target/debug/joinwright-mcp.exe` and confirm the reply names `joinwright` and lists the tools.
- HTTP: start `target/debug/joinwright-mcp.exe --http` in the background, POST an `initialize` request to `http://127.0.0.1:8765/mcp` with `Accept: application/json, text/event-stream` (PowerShell `Invoke-WebRequest` works), confirm the reply, confirm a request with `Host: evil.example` gets 403, then stop the server by its process id.

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-mcp/
git commit -m "Add the joinwright-mcp binary with stdio, HTTP and autosave"
```

---

### Task 7: Docs

**Files:**
- Modify: `README.md`, `docs/plans/2026-11-29-phase-1-roadmap.md`, this plan

- [ ] **Step 1: Update the docs**

- README: a "Use it with an AI" section in my voice, with:
  - Build: `cargo build --release -p joinwright-mcp`.
  - A stdio client config, for example:

    ```json
    {
      "mcpServers": {
        "joinwright": {
          "command": "C:/path/to/joinwright/target/release/joinwright-mcp.exe",
          "args": ["--project", "C:/path/to/my-kitchen.json"]
        }
      }
    }
    ```

  - Claude Code: `claude mcp add joinwright -- C:/path/to/joinwright-mcp.exe --project my-kitchen.json`.
  - HTTP: `joinwright-mcp --http` and the URL `http://127.0.0.1:8765/mcp`, local only.
  - The tool list in one short table, and a sample prompt ("Design an 800 mm wide, 2 m tall bookcase in white melamine with a fixed shelf at 1 m and two adjustable shelves, then give me the cut list").
  - Update the status paragraph: plan 1D done; next come drawings, the assembly planner and booklets.
- Roadmap: progress line "plans 1A, 1B1, 1B2 and 1D are done"; remove the 1D notes that this plan handled (stable codes, serializable rows, the `Length` schema) and move the rest to "Later" or the plan that needs them.
- Tick every checkbox in this plan.

No em or en dashes anywhere.

- [ ] **Step 2: Run everything**

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo fmt --all -- --check`.

- [ ] **Step 3: Commit**

```bash
git add README.md docs/
git commit -m "Update the docs for plan 1D"
```

---

## What this plan leaves for later

- **Authentication for HTTP.** The server only listens on loopback. Remote use needs tokens or OAuth first.
- **Drawings and booklets as tools.** Plans 1C, 1E and 1F add tools for pictures, build order and the PDF booklet on top of this server.
- **Label stability.** Labels still follow part order, so adding a fixed shelf renames later parts. The change list reports that honestly as removals and additions; a stable naming scheme comes with the assembly planner.
- **Prompts and AI evaluation.** MCP prompts (for example a guided "design a kitchen run") and a scripted evaluation against real models belong to plan 1G.
