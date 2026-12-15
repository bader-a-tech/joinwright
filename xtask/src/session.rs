//! The scripted MCP session `cargo xtask freecad-check` runs against headless FreeCAD:
//! an agent's work done through the real tools, each result checked against FreeCAD's
//! own geometry.

use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// How close a measured volume must be to the one worked out by hand.
const VOLUME_TOLERANCE: f64 = 0.001;
/// How many carcasses the timing run adds to one document.
const MANY: usize = 20;

struct Session {
    client: RunningService<RoleClient, ()>,
}

fn text_of(result: &CallToolResult) -> String {
    serde_json::to_value(&result.content)
        .ok()
        .and_then(|content| content[0]["text"].as_str().map(str::to_string))
        .unwrap_or_default()
}

impl Session {
    async fn call(&self, tool: &str, arguments: Value) -> Result<CallToolResult, String> {
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        self.client
            .call_tool(CallToolRequestParams::new(tool.to_string()).with_arguments(arguments))
            .await
            .map_err(|error| format!("{tool}: the call itself failed: {error}"))
    }

    /// A call that must work, and its structured content.
    async fn ok(&self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = self.call(tool, arguments.clone()).await?;
        if result.is_error == Some(true) {
            return Err(format!("{tool} {arguments} failed: {}", text_of(&result)));
        }
        Ok(result.structured_content.unwrap_or(Value::Null))
    }

    /// A call that must be refused with `code`, and its message.
    async fn refused(&self, tool: &str, arguments: Value, code: &str) -> Result<String, String> {
        let result = self.call(tool, arguments.clone()).await?;
        let body = result.structured_content.clone().unwrap_or(Value::Null);
        if result.is_error != Some(true) || body["code"] != code {
            return Err(format!(
                "{tool} {arguments} should have been refused with {code}, got {}",
                text_of(&result)
            ));
        }
        Ok(body["message"].as_str().unwrap_or_default().to_string())
    }

    async fn volume(&self, document: &str, object: &str) -> Result<f64, String> {
        let detail = self
            .ok(
                "get_object",
                json!({ "document": document, "object": object }),
            )
            .await?;
        detail["volume"]
            .as_f64()
            .ok_or_else(|| format!("{object} has no volume: {detail}"))
    }

    async fn names(&self, document: &str) -> Result<Vec<Value>, String> {
        let listed = self
            .ok("list_objects", json!({ "document": document }))
            .await?;
        let mut objects = listed["objects"].as_array().cloned().unwrap_or_default();
        // Undo can put objects back in another order; the order means nothing.
        objects.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(objects)
    }

    /// Runs Python in FreeCAD; the check turns it on.
    async fn python(&self, code: &str) -> Result<CallToolResult, String> {
        self.call("run_python", json!({ "code": code })).await
    }
}

fn close(actual: f64, expected: f64, tolerance: f64) -> bool {
    expected != 0.0 && ((actual - expected) / expected).abs() <= tolerance
}

fn ensure(condition: bool, what: impl FnOnce() -> String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(what()) }
}

fn bookcase(width: u32) -> Value {
    json!({
        "width": width, "height": 2000, "depth": 300,
        "material": "melamine-white-18",
        "top_bottom": "between_sides",
        "back": { "style": "grooved", "material": "hdf-3" },
        "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
        "front_edge_band": "pvc-2",
        "fixed_shelves": [1000],
        "adjustable_shelves": [400, 1500]
    })
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Runs the session against the server at `url`. `expected` holds each board of the
/// reference bookcase by name with the volume its block and cuts add up to, from the
/// self test. `scratch` is an empty folder for files. Returns lines to print.
pub async fn run(
    url: &str,
    expected: &serde_json::Map<String, Value>,
    scratch: &Path,
) -> Result<Vec<String>, String> {
    let transport = StreamableHttpClientTransport::from_uri(url.to_string());
    let client = ()
        .serve(transport)
        .await
        .map_err(|error| format!("couldn't connect to {url}: {error}"))?;
    let session = Session { client };
    let report = steps(&session, expected, scratch).await;
    let _ = session.client.cancel().await;
    report
}

async fn steps(
    s: &Session,
    expected: &serde_json::Map<String, Value>,
    scratch: &Path,
) -> Result<Vec<String>, String> {
    let mut report = Vec::new();
    let tools = s
        .client
        .list_all_tools()
        .await
        .map_err(|error| format!("couldn't list the tools: {error}"))?;
    for name in ["create_shape", "add_carcass", "view_image", "run_python"] {
        ensure(tools.iter().any(|tool| tool.name == name), || {
            format!("the server doesn't offer {name}")
        })?;
    }

    // Shapes, a boolean, a fillet, a move, an export and an undo.
    let doc = s.ok("new_document", json!({ "name": "Check" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let block = s
        .ok(
            "create_shape",
            json!({ "document": doc, "shape": { "kind": "box", "length": 100, "width": 60, "height": 40 } }),
        )
        .await?;
    let hole = s
        .ok(
            "create_shape",
            json!({
                "document": doc, "shape": { "kind": "cylinder", "radius": 10, "height": 40 },
                "placement": { "position": { "x": 50, "y": 30, "z": 0 } }
            }),
        )
        .await?;
    let cut = s
        .ok(
            "boolean",
            json!({ "document": doc, "operation": "cut", "base": block["name"], "tools": [hole["name"]] }),
        )
        .await?;
    let cut_name = cut["name"].as_str().unwrap_or_default().to_string();
    let volume = s.volume(&doc, &cut_name).await?;
    let wanted = 240_000.0 - std::f64::consts::PI * 100.0 * 40.0;
    ensure(close(volume, wanted, VOLUME_TOLERANCE), || {
        format!("the box with a hole is {volume:.1} mm3, not {wanted:.1}")
    })?;

    let other = s
        .ok(
            "create_shape",
            json!({
                "document": doc, "shape": { "kind": "box", "length": 100, "width": 60, "height": 40 },
                "placement": { "position": { "x": 300, "y": 0, "z": 0 } }
            }),
        )
        .await?;
    let other_name = other["name"].as_str().unwrap_or_default().to_string();
    let before = s.names(&doc).await?.len();
    s.refused(
        "fillet",
        json!({ "document": doc, "object": other_name, "radius": 30 }),
        "NOT_POSSIBLE",
    )
    .await?;
    let after = s.names(&doc).await?.len();
    ensure(before == after, || {
        format!("a refused fillet left objects behind: {before} became {after}")
    })?;
    let fillet = s
        .ok(
            "fillet",
            json!({ "document": doc, "object": other_name, "radius": 2 }),
        )
        .await?;
    let rounded = s
        .volume(&doc, fillet["name"].as_str().unwrap_or_default())
        .await?;
    ensure(rounded < 240_000.0 && rounded > 235_000.0, || {
        format!("a box rounded at 2 mm is {rounded:.1} mm3")
    })?;

    let moved = s
        .ok(
            "set_placement",
            json!({ "document": doc, "object": cut_name, "placement": { "position": { "x": 0, "y": 0, "z": 100 } } }),
        )
        .await?;
    ensure(
        (moved["bounds"]["min"]["z"].as_f64().unwrap_or(0.0) - 100.0).abs() < 1e-6,
        || format!("the moved box isn't at z 100: {moved}"),
    )?;

    let step = scratch.join("check.step").display().to_string();
    s.ok(
        "export",
        json!({ "document": doc, "format": "step", "path": step, "objects": [cut_name] }),
    )
    .await?;
    let head = std::fs::read(&step).map_err(|error| format!("{step}: {error}"))?;
    ensure(head.starts_with(b"ISO-10303-21"), || {
        format!("{step} isn't a STEP file")
    })?;
    let stl = scratch.join("check.stl").display().to_string();
    s.ok(
        "export",
        json!({ "document": doc, "format": "stl", "path": stl }),
    )
    .await?;
    s.refused(
        "export",
        json!({ "document": doc, "format": "step", "path": scratch.join("check.stl").display().to_string() }),
        "INVALID_ARGUMENTS",
    )
    .await?;

    s.ok("undo", json!({ "document": doc })).await?;
    let back = s
        .ok("get_object", json!({ "document": doc, "object": cut_name }))
        .await?;
    ensure(back["bounds"]["min"]["z"].as_f64() == Some(0.0), || {
        format!("undo didn't take the move back: {back}")
    })?;
    s.refused("view_image", json!({ "document": doc }), "NO_GUI")
        .await?;
    report.push("shapes, boolean, fillet, placement, STEP and STL export and undo: as FreeCAD measures them".to_string());

    // Nothing but serve() may run the requests, not even code run from a request.
    let nested = s
        .python("import joinwright_freecad\njoinwright_freecad.serve()")
        .await?;
    ensure(
        nested.is_error == Some(true) && text_of(&nested).contains("already serves"),
        || {
            format!(
                "serve() inside a request should be refused: {}",
                text_of(&nested)
            )
        },
    )?;
    let window = s
        .python("import joinwright_freecad\njoinwright_freecad.install()")
        .await?;
    ensure(
        window.is_error == Some(true) && text_of(&window).contains("FreeCAD's window"),
        || format!("install() headless should be refused: {}", text_of(&window)),
    )?;
    report.push(
        "serve() is the only thing running requests; a second serve() or install() is refused"
            .to_string(),
    );

    // A document the user made with undo off gets it on when the agent first touches it.
    let user = s
        .python("import FreeCAD\nd = FreeCAD.newDocument('UserDoc')\nd.UndoMode = 0\nprint(d.Name, end='')")
        .await?;
    ensure(user.is_error != Some(true), || text_of(&user))?;
    let user_name = user
        .structured_content
        .as_ref()
        .and_then(|v| v["output"].as_str().map(str::to_string))
        .unwrap_or_default();
    s.ok(
        "create_shape",
        json!({ "document": user_name, "shape": { "kind": "sphere", "radius": 5 } }),
    )
    .await?;
    let mode = s
        .ok("run_python", json!({ "code": format!("import FreeCAD\nprint(FreeCAD.getDocument('{user_name}').UndoMode, end='')") }))
        .await?;
    ensure(mode["output"] == "1", || {
        format!("undo is still off: {mode}")
    })?;
    s.ok("undo", json!({ "document": user_name })).await?;
    ensure(s.names(&user_name).await?.is_empty(), || {
        "undo in the user's document didn't take the sphere back".to_string()
    })?;
    report.push("a user's document with undo off gets undo on and its changes undo".to_string());

    // The reference bookcase, through the furniture tools.
    let shop = s.ok("new_document", json!({ "name": "Shop" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let started = Instant::now();
    let added = s
        .ok(
            "add_carcass",
            json!({ "document": shop, "name": "Bookcase", "carcass": bookcase(800) }),
        )
        .await?;
    let round_trip = started.elapsed();
    let piece = added["added"].as_u64().unwrap_or(0);
    let boards = s
        .names(&shop)
        .await?
        .into_iter()
        .filter(|object| object["type_id"] == "Part::Feature")
        .count();
    ensure(boards == 8 && expected.len() == 8, || {
        format!("the bookcase should be 8 boards, got {boards}")
    })?;
    for (key, volume) in expected {
        let drawn = s.volume(&shop, key).await?;
        let wanted = volume["expected"].as_f64().unwrap_or(0.0);
        ensure(close(drawn, wanted, 0.005), || {
            format!("board {key} is {drawn:.0} mm3 but should be about {wanted:.0} mm3")
        })?;
    }
    report.push(format!(
        "add_carcass of the reference bookcase: {:.0} ms for the round trip, 8 boards at their expected volumes",
        millis(round_trip)
    ));

    // A redraw that fails part way leaves the document exactly as it was.
    let design = s.ok("get_design", json!({ "document": shop })).await?;
    let objects = s.names(&shop).await?;
    let armed = s
        .python("import joinwright_freecad\njoinwright_freecad._fail_next_draw(3)")
        .await?;
    ensure(armed.is_error != Some(true), || text_of(&armed))?;
    let message = s
        .refused(
            "update_carcass",
            json!({ "document": shop, "piece_id": piece, "carcass": bookcase(900) }),
            "FREECAD_FAILED",
        )
        .await?;
    ensure(message.contains("on purpose"), || {
        format!("the failure wasn't the one asked for: {message}")
    })?;
    ensure(s.names(&shop).await? == objects, || {
        "a failed redraw changed the document's objects".to_string()
    })?;
    ensure(
        s.ok("get_design", json!({ "document": shop })).await? == design,
        || "a failed redraw changed the design".to_string(),
    )?;
    let started = Instant::now();
    s.ok(
        "update_carcass",
        json!({ "document": shop, "piece_id": piece, "carcass": bookcase(900) }),
    )
    .await?;
    let update = started.elapsed();
    s.ok("undo", json!({ "document": shop })).await?;
    ensure(
        s.ok("get_design", json!({ "document": shop })).await? == design,
        || "undo didn't bring the 800 mm bookcase back".to_string(),
    )?;
    ensure(s.names(&shop).await? == objects, || {
        "undo didn't bring the 800 mm bookcase's boards back".to_string()
    })?;
    report.push(format!(
        "a redraw failing after 3 boards left the document and design unchanged; update_carcass then took {:.0} ms and undo brought the bookcase back",
        millis(update)
    ));

    // Saved, closed and opened again, the design comes back with the file.
    let file = scratch.join("shop.FCStd").display().to_string();
    s.ok("save_document", json!({ "document": shop, "path": file }))
        .await?;
    s.ok("close_document", json!({ "document": shop })).await?;
    let opened = s.ok("open_document", json!({ "path": file })).await?;
    let reopened = opened["name"].as_str().unwrap_or_default().to_string();
    let again = s.ok("get_design", json!({ "document": reopened })).await?;
    ensure(again["pieces"] == design["pieces"], || {
        format!("the design didn't come back from the file: {again}")
    })?;
    report.push("saved, closed and opened again, get_design returns the same bookcase".to_string());

    // How long carcasses take as a design grows.
    let many = s.ok("new_document", json!({ "name": "Many" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut times = Vec::new();
    let all = Instant::now();
    for index in 0..MANY {
        let started = Instant::now();
        s.ok(
            "add_carcass",
            json!({ "document": many, "name": format!("Case {}", index + 1), "carcass": bookcase(600) }),
        )
        .await?;
        times.push(millis(started.elapsed()));
    }
    let total = all.elapsed();
    let started = Instant::now();
    s.ok("get_cut_list", json!({ "document": many })).await?;
    let cut_list = started.elapsed();
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    report.push(format!(
        "{MANY} carcasses in one document: {:.1} s in all; each add_carcass took {:.0} ms first, {:.0} ms median, {:.0} ms slowest, {:.0} ms last; get_cut_list of all {} boards {:.0} ms",
        total.as_secs_f64(),
        times[0],
        sorted[MANY / 2],
        sorted[MANY - 1],
        times[MANY - 1],
        MANY * 8,
        millis(cut_list)
    ));
    Ok(report)
}
