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

    /// Just the names of the objects in `document`, sorted.
    async fn object_names(&self, document: &str) -> Result<Vec<String>, String> {
        Ok(self
            .names(document)
            .await?
            .iter()
            .filter_map(|object| object["name"].as_str().map(str::to_string))
            .collect())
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
/// self test. `furniture` is the boards and fittings, with their volumes, the self test
/// expects the reference kitchen unit and chest to draw as. `scratch` is an empty folder
/// for files. Returns lines to print.
pub async fn run(
    url: &str,
    expected: &serde_json::Map<String, Value>,
    furniture: &Value,
    scratch: &Path,
) -> Result<Vec<String>, String> {
    let transport = StreamableHttpClientTransport::from_uri(url.to_string());
    let client = ()
        .serve(transport)
        .await
        .map_err(|error| format!("couldn't connect to {url}: {error}"))?;
    let session = Session { client };
    let report = steps(&session, expected, furniture, scratch).await;
    let _ = session.client.cancel().await;
    report
}

async fn steps(
    s: &Session,
    expected: &serde_json::Map<String, Value>,
    furniture: &Value,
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

    // A document the user made, with undo set off. FreeCAD 26.3 keeps undo on whatever
    // is set, so this shows the agent's change in such a document undoes; on a FreeCAD
    // that honours UndoMode 0, the first change turns undo back on.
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
    report.push(
        "in a document the user made with undo set off, undo is on and the agent's change undoes"
            .to_string(),
    );
    guard_the_users_work(s, scratch, &mut report).await?;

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
    fronts_and_fittings(s, furniture, &mut report).await?;
    placement(s, &mut report).await?;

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

/// The reference kitchen base unit: a door hinged left under a 140 mm drawer, on a
/// plinth, with bar handles. The self test builds the same one.
fn kitchen_unit() -> Value {
    json!({
        "width": 600, "height": 870, "depth": 560,
        "material": "melamine-white-18",
        "top_bottom": "between_sides",
        "back": { "style": "grooved", "material": "hdf-3" },
        "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
        "front_edge_band": "pvc-2",
        "base": { "type": "plinth", "height": 150 },
        "fronts": {
            "handle": "handle-bar-128",
            "sections": [
                { "type": "door", "doors": { "hinged": "left" } },
                { "type": "drawer", "height": 140 }
            ]
        }
    })
}

/// The reference chest: four graduated drawers on legs, with bar handles.
fn chest() -> Value {
    let mut chest = kitchen_unit();
    chest["width"] = json!(800);
    chest["height"] = json!(900);
    chest["depth"] = json!(450);
    chest["back"] = json!({ "style": "open" });
    chest["base"] = json!({ "type": "legs", "leg": "leg-adjustable-100" });
    chest["fronts"]["sections"] = json!([
        { "type": "drawer" }, { "type": "drawer" }, { "type": "drawer" }, { "type": "drawer" }
    ]);
    chest
}

/// Adds the reference kitchen unit and chest through add_carcass and checks that every
/// board and fitting is drawn at the volume the self test expects: the door, the
/// drawer fronts with their boxes, the handles, the plinth and the legs.
async fn fronts_and_fittings(
    s: &Session,
    furniture: &Value,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let (Some(boards), Some(fittings)) = (
        furniture["boards"].as_object(),
        furniture["fittings"].as_object(),
    ) else {
        return Err(format!(
            "the self test gave no furniture to expect: {furniture}"
        ));
    };
    let doc = s.ok("new_document", json!({ "name": "Kitchen" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let started = Instant::now();
    for (name, carcass) in [("Base unit", kitchen_unit()), ("Chest", chest())] {
        let added = s
            .ok(
                "add_carcass",
                json!({ "document": doc, "name": name, "carcass": carcass }),
            )
            .await?;
        ensure(added["warnings"] == json!([]), || {
            format!("{name} came back with warnings: {added}")
        })?;
    }
    let both = started.elapsed();
    let objects = s.names(&doc).await?;
    let drawn: Vec<&Value> = objects
        .iter()
        .filter(|object| object["type_id"] == "Part::Feature")
        .collect();
    ensure(drawn.len() == boards.len() + fittings.len(), || {
        format!(
            "expected {} boards and {} fittings, but FreeCAD has {} solids",
            boards.len(),
            fittings.len(),
            drawn.len()
        )
    })?;
    for (key, label) in [
        ("jw0", "Base unit"),
        ("jw0_A", "Base unit: A side"),
        ("jw1_A", "Chest: A side"),
        ("jw0_F", "Base unit: F plinth"),
        ("jw0_G", "Base unit: G door"),
        ("jw0_H", "Base unit: H drawer front"),
        ("jw0_I", "Base unit: I drawer side"),
        ("jw0_M", "Base unit: M drawer bottom"),
        ("jw0_G_handle", "Base unit: G handle"),
        ("jw0_H_handle", "Base unit: H handle"),
        ("jw1_C_leg1", "Chest: C leg 1"),
        ("jw1_C_leg4", "Chest: C leg 4"),
    ] {
        let found = objects.iter().find(|object| object["name"] == key);
        ensure(found.is_some_and(|object| object["label"] == label), || {
            format!("{key} should be drawn as {label:?}, found {found:?}")
        })?;
    }
    // FreeCAD adds "001" and on to a label another object already has. Every label
    // carries its piece's name, so none should need it.
    for object in &objects {
        let label = object["label"].as_str().unwrap_or_default();
        let tail = label.len() - label.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        ensure(tail < 3, || {
            format!(
                "FreeCAD renamed {} to {label:?}: two objects had the same label",
                object["name"]
            )
        })?;
    }
    for (key, volume) in boards.iter().chain(fittings) {
        let drawn = s.volume(&doc, key).await?;
        let wanted = volume.as_f64().unwrap_or(0.0);
        ensure(close(drawn, wanted, 0.005), || {
            format!("{key} is {drawn:.0} mm3 but should be about {wanted:.0} mm3")
        })?;
    }
    report.push(format!(
        "add_carcass of the reference kitchen unit and chest: {:.0} ms for both; {} boards (plinth, door, drawer fronts and boxes) and {} fittings (handles and legs) at their expected volumes",
        millis(both),
        boards.len(),
        fittings.len()
    ));
    Ok(())
}
/// A property of `object`, as get_object shows it.
async fn property(s: &Session, document: &str, object: &str, name: &str) -> Result<Value, String> {
    let detail = s
        .ok(
            "get_object",
            json!({ "document": document, "object": object }),
        )
        .await?;
    Ok(detail["properties"][name].clone())
}

async fn visible(s: &Session, document: &str, object: &str) -> Result<bool, String> {
    let detail = s
        .ok(
            "get_object",
            json!({ "document": document, "object": object }),
        )
        .await?;
    Ok(detail["visible"] == true)
}

/// Agents must never break what the user made: no change that leaves another object
/// failing, nothing while the user is editing, no undoing the user's own steps, no old
/// file lost to a failed export, and no hidden leftovers when an object goes.
async fn guard_the_users_work(
    s: &Session,
    scratch: &Path,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let doc = s.ok("new_document", json!({ "name": "Guard" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let name = |made: Value| made["name"].as_str().unwrap_or_default().to_string();
    let block = |x: f64| {
        json!({
            "document": doc, "shape": { "kind": "box", "length": 100, "width": 60, "height": 40 },
            "placement": { "position": { "x": x, "y": 0, "z": 0 } }
        })
    };

    // A change that would break another object is refused and rolled back.
    let base = name(s.ok("create_shape", block(0.0)).await?);
    let rounded = name(
        s.ok(
            "fillet",
            json!({ "document": doc, "object": base, "radius": 2 }),
        )
        .await?,
    );
    let message = s
        .refused(
            "set_property",
            json!({
                "document": doc, "object": base, "property": "Height",
                "value": { "type": "length", "value": 1 }
            }),
            "NOT_POSSIBLE",
        )
        .await?;
    ensure(message.contains(&rounded), || {
        format!("the refusal should name {rounded}: {message}")
    })?;
    let height = property(s, &doc, &base, "Height").await?;
    ensure(height["value"] == 40.0, || {
        format!("the box's height changed anyway: {height}")
    })?;

    // Deleting what an object was made from shows it again; my helpers go with it.
    let a = name(s.ok("create_shape", block(300.0)).await?);
    let b = name(s.ok("create_shape", block(320.0)).await?);
    let c = name(s.ok("create_shape", block(340.0)).await?);
    let cut = name(
        s.ok(
            "boolean",
            json!({ "document": doc, "operation": "cut", "base": a, "tools": [b, c] }),
        )
        .await?,
    );
    let before = s.names(&doc).await?.len();
    s.ok(
        "delete_objects",
        json!({ "document": doc, "objects": [cut] }),
    )
    .await?;
    for input in [&a, &b, &c] {
        ensure(visible(s, &doc, input).await?, || {
            format!("{input} stayed hidden after the cut made from it went")
        })?;
    }
    let after = s.names(&doc).await?.len();
    ensure(after == before - 2, || {
        format!(
            "deleting the cut should also take its hidden helper: {before} objects became {after}"
        )
    })?;
    let extruded = name(
        s.ok(
            "extrude_profile",
            json!({
                "document": doc, "plane": "xy", "height": 10,
                "points": [[0, 0], [50, 0], [50, 20], [0, 20]]
            }),
        )
        .await?,
    );
    let before = s.names(&doc).await?.len();
    s.ok(
        "delete_objects",
        json!({ "document": doc, "objects": [extruded] }),
    )
    .await?;
    let after = s.names(&doc).await?.len();
    ensure(after == before - 2, || {
        format!(
            "deleting the extrusion should also take its profile: {before} objects became {after}"
        )
    })?;

    // While the user has a change of their own going, nothing is changed.
    let open = s
        .python(&format!(
            "import FreeCAD\nd = FreeCAD.getDocument('{doc}')\nd.openTransaction('Pad')\nd.addObject('Part::Box', 'Theirs')"
        ))
        .await?;
    ensure(open.is_error != Some(true), || text_of(&open))?;
    let objects = s.object_names(&doc).await?;
    for (tool, arguments) in [
        ("create_shape", block(600.0)),
        ("undo", json!({ "document": doc })),
    ] {
        let message = s.refused(tool, arguments, "USER_EDITING").await?;
        ensure(message.contains("finish or cancel"), || message.clone())?;
    }
    ensure(s.object_names(&doc).await? == objects, || {
        "a change went in while the user was editing".to_string()
    })?;
    // Their change done, it is theirs: the agent's undo leaves it.
    let done = s
        .python(&format!(
            "import FreeCAD\nFreeCAD.getDocument('{doc}').commitTransaction()"
        ))
        .await?;
    ensure(done.is_error != Some(true), || text_of(&done))?;
    let message = s
        .refused("undo", json!({ "document": doc }), "NOT_POSSIBLE")
        .await?;
    ensure(message.contains("user's own edit"), || message.clone())?;
    ensure(s.object_names(&doc).await? == objects, || {
        "the user's own change was undone".to_string()
    })?;
    // A change of the agent's on top undoes as before.
    s.ok("create_shape", block(600.0)).await?;
    s.ok("undo", json!({ "document": doc })).await?;
    let now = s.object_names(&doc).await?;
    ensure(now == objects, || {
        format!("the agent's own change didn't undo: {objects:?} became {now:?}")
    })?;

    // A failed export leaves the file that was there.
    let kept = scratch.join("kept.step");
    std::fs::write(&kept, "the old file").map_err(|e| e.to_string())?;
    let mut permissions = std::fs::metadata(&kept)
        .map_err(|e| e.to_string())?
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&kept, permissions.clone()).map_err(|e| e.to_string())?;
    let failed = s
        .call(
            "export",
            json!({ "document": doc, "format": "step", "path": kept.display().to_string(), "objects": [a] }),
        )
        .await?;
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&kept, permissions).map_err(|e| e.to_string())?;
    ensure(failed.is_error == Some(true), || {
        format!(
            "exporting over a read-only file should fail: {}",
            text_of(&failed)
        )
    })?;
    let left = std::fs::read_to_string(&kept).map_err(|e| e.to_string())?;
    ensure(left == "the old file", || {
        "a failed export changed the file that was there".to_string()
    })?;
    s.ok(
        "export",
        json!({ "document": doc, "format": "step", "path": kept.display().to_string(), "objects": [a] }),
    )
    .await?;
    let head = std::fs::read(&kept).map_err(|e| e.to_string())?;
    ensure(head.starts_with(b"ISO-10303-21"), || {
        "the export didn't replace the old file".to_string()
    })?;
    let leftovers: Vec<String> = std::fs::read_dir(scratch)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|file| file.starts_with(".joinwright-"))
        .collect();
    ensure(leftovers.is_empty(), || {
        format!("exports left files behind: {leftovers:?}")
    })?;

    // What Python prints comes back, standard error too, cut at 64 KiB.
    let printed = s
        .ok(
            "run_python",
            json!({ "code": "import sys\nprint('x' * 100000)\nprint('to stderr', file=sys.stderr)" }),
        )
        .await?;
    let output = printed["output"].as_str().unwrap_or_default();
    ensure(
        output.len() < 66 * 1024 && output.contains("cut here"),
        || format!("long output wasn't cut: {} bytes", output.len()),
    )?;
    let errors = s
        .ok(
            "run_python",
            json!({ "code": "import sys\nprint('to stderr', file=sys.stderr)" }),
        )
        .await?;
    ensure(errors["output"] == "to stderr\n", || {
        format!("standard error wasn't captured: {errors}")
    })?;

    report.push("a change that would break another object, any change while the user edits, and undoing the user's own step are refused; a failed export keeps the old file; deleting a cut or extrusion shows its inputs and removes its helpers; Python output is cut at 64 KiB with standard error".to_string());
    Ok(())
}

/// A wall unit: a 600 wide, 720 high and 330 deep carcass with one door whose handle
/// sits near the bottom.
fn wall_unit() -> Value {
    let mut unit = kitchen_unit();
    unit["height"] = json!(720);
    unit["depth"] = json!(330);
    unit["base"] = Value::Null;
    unit["fronts"]["handle_at"] = json!("bottom");
    unit["fronts"]["sections"] = json!([{ "type": "door", "doors": { "hinged": "right" } }]);
    unit
}

/// The box FreeCAD's own bounding boxes give for a piece's boards, its handles and legs
/// left out: `(min, max)` in millimeters.
async fn drawn_bounds(s: &Session, doc: &str, piece: &str) -> Result<([f64; 3], [f64; 3]), String> {
    let prefix = format!("{piece}_");
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for object in s.names(doc).await? {
        let name = object["name"].as_str().unwrap_or_default();
        let Some(label) = name.strip_prefix(&prefix) else {
            continue;
        };
        if label.contains('_') {
            continue;
        }
        for (i, axis) in ["x", "y", "z"].iter().enumerate() {
            let min = object["bounds"]["min"][axis].as_f64();
            let max = object["bounds"]["max"][axis].as_f64();
            let (Some(min), Some(max)) = (min, max) else {
                return Err(format!("{name} has no bounds: {object}"));
            };
            low[i] = low[i].min(min);
            high[i] = high[i].max(max);
        }
    }
    Ok((low, high))
}

/// Lengths as get_design writes them, in millimeters.
fn corner(value: &Value) -> [f64; 3] {
    ["x", "y", "z"].map(|axis| {
        value[axis]
            .as_str()
            .and_then(|text| text.parse().ok())
            .unwrap_or(f64::NAN)
    })
}

/// A kitchen run laid out in a room whose back wall is the line y 0 and whose left wall
/// is the line x 0: a unit turned a quarter onto the left wall, leaving the corner
/// clear as the design guide says, two units touching side by side against the back
/// wall past a 50 mm filler, and a wall unit above the first of them. Each piece must stand in FreeCAD where get_design says it
/// does, and moving one must redraw only that one.
async fn placement(s: &Session, report: &mut Vec<String>) -> Result<(), String> {
    let doc = s.ok("new_document", json!({ "name": "Room" })).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // (name, carcass, x, y, z, rotation, world bounds min and max)
    let run = [
        (
            "Left unit",
            kitchen_unit(),
            560,
            -1228,
            0,
            1,
            [0.0, -1228.0, 0.0],
            [578.0, -628.0, 870.0],
        ),
        (
            "Base unit 1",
            kitchen_unit(),
            628,
            -560,
            0,
            0,
            [628.0, -578.0, 0.0],
            [1228.0, 0.0, 870.0],
        ),
        (
            "Base unit 2",
            kitchen_unit(),
            1228,
            -560,
            0,
            0,
            [1228.0, -578.0, 0.0],
            [1828.0, 0.0, 870.0],
        ),
        (
            "Wall unit",
            wall_unit(),
            628,
            -330,
            1450,
            0,
            [628.0, -348.0, 1450.0],
            [1228.0, 0.0, 2170.0],
        ),
    ];
    for (index, (name, carcass, x, y, z, rotation, low, high)) in run.iter().enumerate() {
        let added = s
            .ok(
                "add_carcass",
                json!({
                    "document": doc, "name": name, "carcass": carcass,
                    "placement": { "x": x, "y": y, "z": z, "rotation": rotation }
                }),
            )
            .await?;
        ensure(added["warnings"] == json!([]), || {
            format!("{name} came back with warnings: {added}")
        })?;
        let design = s.ok("get_design", json!({ "document": doc })).await?;
        let bounds = &design["pieces"][index]["world_bounds"];
        let (min, max) = (corner(&bounds["min"]), corner(&bounds["max"]));
        ensure(min == *low && max == *high, || {
            format!("get_design puts {name} at {bounds}, not {low:?} to {high:?}")
        })?;
        let (drawn_low, drawn_high) = drawn_bounds(s, &doc, &format!("jw{index}")).await?;
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01);
        ensure(near(drawn_low, *low) && near(drawn_high, *high), || {
            format!(
                "FreeCAD draws {name}'s boards from {drawn_low:?} to {drawn_high:?}, not {low:?} to {high:?}"
            )
        })?;
    }
    // Moving one unit redraws it and keeps the other three as they were.
    let started = Instant::now();
    let moved = s
        .ok(
            "place_piece",
            json!({ "document": doc, "piece_id": 2, "x": 1300, "y": -560, "z": 0 }),
        )
        .await?;
    let took = started.elapsed();
    ensure(
        moved["drawn"]["pieces"] == 1 && moved["drawn"]["kept"] == 3,
        || format!("moving one unit should redraw only it: {moved}"),
    )?;
    let (low, _) = drawn_bounds(s, &doc, "jw2").await?;
    ensure((low[0] - 1300.0).abs() < 0.01, || {
        format!("Base unit 2 should now start at x 1300, not {}", low[0])
    })?;
    // Pushed 100 into its neighbour, it is kept but comes back with a warning.
    let pushed = s
        .ok(
            "place_piece",
            json!({ "document": doc, "piece_id": 2, "x": 1128, "y": -560, "z": 0 }),
        )
        .await?;
    let warnings = pushed["warnings"].as_array().cloned().unwrap_or_default();
    let message = warnings
        .first()
        .and_then(|warning| warning["message"].as_str())
        .unwrap_or_default();
    ensure(
        warnings.len() == 1
            && warnings[0]["code"] == "PIECES_OVERLAP"
            && message.starts_with(
                "Base unit 1 and Base unit 2 overlap in the room by 100 x 578 x 870 mm",
            ),
        || format!("pushing Base unit 2 into Base unit 1 should warn once: {pushed}"),
    )?;
    report.push(format!(
        "a kitchen run placed in a room (a unit turned onto the left wall clear of the corner, two units side by side, a wall unit above) is drawn where get_design says; place_piece moved one unit in {:.0} ms, redrawing it and keeping the other three; pushed 100 mm into its neighbour it came back with PIECES_OVERLAP",
        millis(took)
    ));
    Ok(())
}
