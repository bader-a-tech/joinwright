//! The general FreeCAD tools, on the fake FreeCAD.

mod common;

use base64::Engine as _;
use common::{DOC, Harness, add};
use joinwright_cad::fake::FakeCad;
use joinwright_cad::{Cad, CadHandle};
use joinwright_core::catalog::Catalog;
use joinwright_mcp::{JoinwrightServer, Settings};
use serde_json::{Value, json};

/// A successful call's structured content, checking it also has a short summary that
/// is not the JSON itself.
async fn done(h: &Harness, tool: &str, arguments: Value) -> Value {
    let result = h.call(tool, arguments).await;
    assert_ne!(result.is_error, Some(true), "{tool} failed: {result:?}");
    let summary = Harness::summary(&result);
    assert!(
        !summary.is_empty() && !summary.starts_with('{'),
        "{tool} needs a short summary first, not {summary:?}"
    );
    result.structured_content.expect("structured content")
}

/// A refused call's code and message.
async fn refused(h: &Harness, tool: &str, arguments: Value) -> (String, String) {
    let error = h.refused(tool, arguments).await;
    (
        error["code"].as_str().unwrap().to_string(),
        error["message"].as_str().unwrap().to_string(),
    )
}

fn temp_path(file: &str) -> String {
    std::env::temp_dir()
        .join(format!("joinwright-tools-{}-{file}", std::process::id()))
        .display()
        .to_string()
}

fn a_box() -> Value {
    json!({ "kind": "box", "length": 100, "width": 60, "height": 40 })
}

async fn make_box(h: &Harness, x: f64) -> String {
    let made = done(
        h,
        "create_shape",
        json!({
            "document": DOC, "shape": a_box(),
            "placement": { "position": { "x": x, "y": 0, "z": 0 } }
        }),
    )
    .await;
    made["name"].as_str().unwrap().to_string()
}

async fn object_names(h: &Harness) -> Vec<String> {
    let listed = done(h, "list_objects", json!({ "document": DOC })).await;
    listed["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn documents_are_made_saved_closed_and_opened() {
    let h = common::start().await;
    let listed = done(&h, "list_documents", json!({})).await;
    assert_eq!(listed["documents"][0]["name"], DOC);

    let made = done(&h, "new_document", json!({ "name": "Kitchen unit" })).await;
    assert_eq!(made["name"], "Kitchen_unit");
    assert_eq!(made["label"], "Kitchen unit");

    // Never saved, so FreeCAD needs a path.
    let (code, _) = refused(&h, "save_document", json!({ "document": "Kitchen_unit" })).await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    let (code, message) = refused(
        &h,
        "save_document",
        json!({ "document": "Kitchen_unit", "path": "kitchen.FCStd" }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("`path`"), "{message}");

    let path = temp_path("kitchen.FCStd");
    let saved = done(
        &h,
        "save_document",
        json!({ "document": "Kitchen_unit", "path": path }),
    )
    .await;
    assert_eq!(saved["file"], path);
    assert_eq!(saved["modified"], false);

    let closed = done(&h, "close_document", json!({ "document": "Kitchen_unit" })).await;
    assert_eq!(closed["closed"], "Kitchen_unit");
    let listed = done(&h, "list_documents", json!({})).await;
    assert_eq!(listed["documents"].as_array().unwrap().len(), 1);

    let opened = done(&h, "open_document", json!({ "path": path })).await;
    assert_eq!(opened["label"], "Kitchen unit");
    h.stop().await;
}

#[tokio::test]
async fn a_shape_is_made_placed_and_is_one_undo_step() {
    let h = common::start().await;
    let made = done(
        &h,
        "create_shape",
        json!({
            "document": DOC, "shape": a_box(), "label": "Top",
            "placement": { "position": { "x": 10, "y": 0, "z": 5 } }
        }),
    )
    .await;
    assert_eq!(made["name"], "Box");
    assert_eq!(made["label"], "Top");
    assert_eq!(made["type_id"], "Part::Box");
    assert_eq!(
        made["bounds"]["max"],
        json!({ "x": 110.0, "y": 60.0, "z": 45.0 })
    );

    let detail = done(
        &h,
        "get_object",
        json!({ "document": DOC, "object": "Box" }),
    )
    .await;
    assert_eq!(detail["volume"], 240_000.0);
    assert_eq!(
        detail["properties"]["Length"],
        json!({ "type": "length", "value": 100.0 })
    );

    let undone = done(&h, "undo", json!({ "document": DOC })).await;
    assert_eq!(undone["objects"], 0);
    assert!(object_names(&h).await.is_empty());
    let redone = done(&h, "redo", json!({ "document": DOC })).await;
    assert_eq!(redone["objects"], 1);
    done(&h, "recompute", json!({ "document": DOC })).await;
    h.stop().await;
}

#[tokio::test]
async fn a_bracket_from_a_profile_and_a_hole() {
    let h = common::start().await;
    let profile = done(
        &h,
        "extrude_profile",
        json!({
            "document": DOC, "plane": "xz", "height": 20, "label": "Bracket",
            "points": [[0, 0], [50, 0], [50, 10], [10, 10], [10, 30], [0, 30]]
        }),
    )
    .await;
    assert_eq!(
        profile["bounds"]["max"],
        json!({ "x": 50.0, "y": 20.0, "z": 30.0 })
    );
    let base = profile["name"].as_str().unwrap().to_string();
    let hole = done(
        &h,
        "create_shape",
        json!({
            "document": DOC, "shape": { "kind": "cylinder", "radius": 3, "height": 10 },
            "placement": { "position": { "x": 30, "y": 10, "z": 0 } }
        }),
    )
    .await;
    let cut = done(
        &h,
        "boolean",
        json!({
            "document": DOC, "operation": "cut", "base": base,
            "tools": [hole["name"]], "label": "Bracket with hole"
        }),
    )
    .await;
    assert_eq!(cut["type_id"], "Part::Cut");
    let listed = done(&h, "list_objects", json!({ "document": DOC })).await;
    let visible: Vec<&str> = listed["objects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["visible"] == true)
        .map(|o| o["label"].as_str().unwrap())
        .collect();
    assert_eq!(visible, ["Bracket with hole"]);

    let (code, _) = refused(
        &h,
        "boolean",
        json!({ "document": DOC, "operation": "fuse", "base": base, "tools": ["Missing"] }),
    )
    .await;
    assert_eq!(code, "NO_OBJECT");
    h.stop().await;
}

#[tokio::test]
async fn edges_are_rounded_and_bevelled() {
    let h = common::start().await;
    let a = make_box(&h, 0.0).await;
    let fillet = done(
        &h,
        "fillet",
        json!({ "document": DOC, "object": a, "radius": 2 }),
    )
    .await;
    assert_eq!(fillet["type_id"], "Part::Fillet");
    let b = make_box(&h, 200.0).await;
    let chamfer = done(
        &h,
        "chamfer",
        json!({ "document": DOC, "object": b, "size": 1, "edges": [1, 2] }),
    )
    .await;
    assert_eq!(chamfer["type_id"], "Part::Chamfer");
    let (code, _) = refused(
        &h,
        "fillet",
        json!({ "document": DOC, "object": b, "radius": 30 }),
    )
    .await;
    assert_eq!(code, "NOT_POSSIBLE");
    h.stop().await;
}

#[tokio::test]
async fn objects_are_moved_changed_and_deleted() {
    let h = common::start().await;
    let a = make_box(&h, 0.0).await;
    let moved = done(
        &h,
        "set_placement",
        json!({
            "document": DOC, "object": a,
            "placement": {
                "position": { "x": 0, "y": 0, "z": 100 },
                "rotation": { "axis": { "x": 0, "y": 0, "z": 1 }, "angle": 90 }
            }
        }),
    )
    .await;
    assert_eq!(moved["bounds"]["min"]["z"], 100.0);
    assert_eq!(moved["bounds"]["min"]["x"], -60.0);

    let changed = done(
        &h,
        "set_property",
        json!({
            "document": DOC, "object": a, "property": "Height",
            "value": { "type": "length", "value": 80 }
        }),
    )
    .await;
    assert_eq!(changed["properties"]["Height"]["value"], 80.0);

    let (code, message) = refused(
        &h,
        "set_property",
        json!({
            "document": DOC, "object": a, "property": "Height",
            "value": { "type": "other", "value": "80 mm" }
        }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("`value`"), "{message}");

    let b = make_box(&h, 300.0).await;
    let deleted = done(
        &h,
        "delete_objects",
        json!({ "document": DOC, "objects": [a] }),
    )
    .await;
    assert_eq!(deleted["deleted"], json!([a]));
    assert_eq!(object_names(&h).await, std::slice::from_ref(&b));
    let (code, _) = refused(
        &h,
        "delete_objects",
        json!({ "document": DOC, "objects": [b, "Missing"] }),
    )
    .await;
    assert_eq!(code, "NO_OBJECT");
    assert_eq!(object_names(&h).await.len(), 1);
    h.stop().await;
}

#[tokio::test]
async fn sizes_and_distances_are_measured() {
    let h = common::start().await;
    let a = make_box(&h, 0.0).await;
    let b = make_box(&h, 130.0).await;
    let size = done(&h, "measure", json!({ "document": DOC, "object": a })).await;
    assert_eq!(size["kind"], "size");
    assert_eq!(size["size"], json!({ "x": 100.0, "y": 60.0, "z": 40.0 }));
    let apart = done(
        &h,
        "measure",
        json!({ "document": DOC, "object": a, "to": b }),
    )
    .await;
    assert_eq!(apart["kind"], "distance");
    assert_eq!(apart["distance"], 30.0);
    h.stop().await;
}

#[tokio::test]
async fn exports_go_to_an_absolute_path() {
    let h = common::start().await;
    let a = make_box(&h, 0.0).await;
    let path = temp_path("part.step");
    let written = done(
        &h,
        "export",
        json!({ "document": DOC, "format": "step", "path": path }),
    )
    .await;
    assert_eq!(written["path"], path);
    assert_eq!(written["objects"], json!([a]));
    let (code, message) = refused(
        &h,
        "export",
        json!({ "document": DOC, "format": "stl", "path": "part.stl" }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("`path`"), "{message}");
    // The extension must fit the format, so a file is never written in a format its
    // name hides.
    let (code, message) = refused(
        &h,
        "export",
        json!({ "document": DOC, "format": "step", "path": temp_path("part.stl") }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(
        message.contains("`path`") && message.contains(".step"),
        "{message}"
    );
    for (format, file) in [
        ("step", "a.STP"),
        ("iges", "a.igs"),
        ("stl", "a.stl"),
        ("obj", "a.obj"),
        ("brep", "a.brp"),
    ] {
        done(
            &h,
            "export",
            json!({ "document": DOC, "format": format, "path": temp_path(file) }),
        )
        .await;
    }
    h.stop().await;
}

#[tokio::test]
async fn the_view_comes_back_as_a_picture() {
    let h = common::start().await;
    let result = h
        .call(
            "view_image",
            json!({ "document": DOC, "direction": "front", "width": 800, "height": 600 }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let content = serde_json::to_value(&result.content).unwrap();
    let image = content
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .expect("an image block");
    assert_eq!(image["mimeType"], "image/png");
    let png = base64::engine::general_purpose::STANDARD
        .decode(image["data"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert!(!Harness::summary(&result).is_empty());

    let (code, message) = refused(
        &h,
        "view_image",
        json!({ "document": DOC, "width": 63, "height": 600 }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("`width`"), "{message}");
    h.stop().await;

    let headless = CadHandle::inline(FakeCad::new().without_gui());
    headless
        .run(|cad| cad.new_document(DOC).unwrap())
        .await
        .unwrap();
    let h = common::start_on(headless).await;
    let (code, _) = refused(&h, "view_image", json!({ "document": DOC })).await;
    assert_eq!(code, "NO_GUI");
    h.stop().await;
}

#[tokio::test]
async fn freecad_errors_have_codes() {
    let h = common::start().await;
    let (code, message) = refused(&h, "list_objects", json!({ "document": "Nowhere" })).await;
    assert_eq!(code, "NO_DOCUMENT");
    assert!(message.contains("list_documents"), "{message}");
    let (code, _) = refused(
        &h,
        "get_object",
        json!({ "document": DOC, "object": "Missing" }),
    )
    .await;
    assert_eq!(code, "NO_OBJECT");
    let (code, _) = refused(&h, "undo", json!({ "document": DOC })).await;
    assert_eq!(code, "NOT_POSSIBLE");
    let (code, _) = refused(&h, "redo", json!({ "document": DOC })).await;
    assert_eq!(code, "NOT_POSSIBLE");
    h.stop().await;
}

#[tokio::test]
async fn undo_takes_back_a_furniture_change_too() {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;
    done(&h, "undo", json!({ "document": DOC })).await;
    assert_eq!(h.design().await["pieces"], json!([]));
    done(&h, "redo", json!({ "document": DOC })).await;
    assert_eq!(h.design().await["pieces"][0]["name"], "Bookcase");
    h.stop().await;
}

#[tokio::test]
async fn python_is_only_offered_when_the_user_turned_it_on() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    assert!(!tools.iter().any(|t| t.name == "run_python"));
    h.stop().await;

    let cad = common::fake().await;
    let server = JoinwrightServer::with_settings(
        Catalog::builtin(),
        cad.clone(),
        Settings { allow_python: true },
    );
    let h = common::serve(server, cad).await;
    let tools = h.client.list_all_tools().await.unwrap();
    let python = tools.iter().find(|t| t.name == "run_python").unwrap();
    assert!(python.description.as_deref().unwrap().contains("Python"));
    // The fake never runs Python, so it answers the way FreeCAD with Python off does.
    let (code, _) = refused(&h, "run_python", json!({ "code": "print(1)" })).await;
    assert_eq!(code, "DISABLED");
    let (code, message) = refused(&h, "run_python", json!({ "code": "" })).await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("`code`"), "{message}");
    h.stop().await;
}

#[tokio::test]
async fn arguments_out_of_bounds_name_the_field_and_change_nothing() {
    let h = common::start().await;
    let a = make_box(&h, 0.0).await;
    let points = |n: usize| -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let t = i as f64 / n as f64 * std::f64::consts::TAU;
                [t.cos() * 10.0, t.sin() * 10.0]
            })
            .collect()
    };
    let cases = [
        (
            "create_shape",
            json!({ "document": DOC, "shape": { "kind": "box", "length": 0, "width": 1, "height": 1 } }),
            "shape.length",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": { "kind": "box", "length": 100001, "width": 1, "height": 1 } }),
            "shape.length",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": { "kind": "sphere", "radius": -1 } }),
            "shape.radius",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": { "kind": "cone", "radius1": 0, "radius2": 0, "height": 5 } }),
            "shape.radius1",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": a_box(), "placement": { "position": { "x": 1e9, "y": 0, "z": 0 } } }),
            "placement.position.x",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": a_box(), "placement": { "position": { "x": 0, "y": 0, "z": 0 }, "rotation": { "axis": { "x": 0, "y": 0, "z": 0 }, "angle": 5 } } }),
            "placement.rotation.axis",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": a_box(), "label": "x".repeat(201) }),
            "label",
        ),
        (
            "create_shape",
            json!({ "document": DOC, "shape": { "kind": "box", "length": "long", "width": 1, "height": 1 } }),
            "shape",
        ),
        (
            "extrude_profile",
            json!({ "document": DOC, "plane": "xy", "height": 5, "points": [[0, 0], [1, 1]] }),
            "points",
        ),
        (
            "extrude_profile",
            json!({ "document": DOC, "plane": "xy", "height": 5, "points": points(10_001) }),
            "points",
        ),
        (
            "extrude_profile",
            json!({ "document": DOC, "plane": "xy", "height": 5, "points": [[0, 0], [1, 0], [0, 200000]] }),
            "points[2]",
        ),
        (
            "extrude_profile",
            json!({ "document": DOC, "plane": "xy", "height": 0, "points": points(4) }),
            "height",
        ),
        (
            "boolean",
            json!({ "document": DOC, "operation": "cut", "base": a, "tools": [] }),
            "tools",
        ),
        (
            "fillet",
            json!({ "document": DOC, "object": a, "radius": 0 }),
            "radius",
        ),
        (
            "fillet",
            json!({ "document": DOC, "object": a, "radius": 1, "edges": [] }),
            "edges",
        ),
        (
            "chamfer",
            json!({ "document": DOC, "object": a, "size": 1, "edges": [0] }),
            "edges[0]",
        ),
        (
            "set_property",
            json!({ "document": DOC, "object": a, "property": "Length", "value": { "type": "length", "value": -3 } }),
            "value",
        ),
        (
            "set_property",
            json!({ "document": DOC, "object": a, "property": "ShapeColor", "value": { "type": "color", "value": [2, 0, 0] } }),
            "value",
        ),
        (
            "set_property",
            json!({ "document": DOC, "object": a, "property": "", "value": { "type": "bool", "value": true } }),
            "property",
        ),
        (
            "delete_objects",
            json!({ "document": DOC, "objects": [] }),
            "objects",
        ),
        (
            "view_image",
            json!({ "document": DOC, "width": 4097, "height": 600 }),
            "width",
        ),
        (
            "view_image",
            json!({ "document": DOC, "width": 640, "height": 10 }),
            "height",
        ),
        ("open_document", json!({ "path": "relative.FCStd" }), "path"),
        ("new_document", json!({ "name": " " }), "name"),
        ("list_objects", json!({ "document": "" }), "document"),
        (
            "export",
            json!({ "document": DOC, "format": "step", "path": temp_path("x.step"), "objects": [] }),
            "objects",
        ),
        (
            "measure",
            json!({ "document": DOC, "object": a, "to": "" }),
            "to",
        ),
    ];
    for (tool, arguments, field) in cases {
        let (code, message) = refused(&h, tool, arguments.clone()).await;
        assert_eq!(code, "INVALID_ARGUMENTS", "{tool} {arguments}");
        assert!(
            message.contains(&format!("`{field}`")),
            "{tool} should name `{field}`: {message}"
        );
    }
    assert_eq!(object_names(&h).await, [a]);
    h.stop().await;
}

#[tokio::test]
async fn every_freecad_tool_is_described_for_an_agent() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    let all = [
        "list_documents",
        "new_document",
        "open_document",
        "save_document",
        "close_document",
        "list_objects",
        "get_object",
        "create_shape",
        "extrude_profile",
        "boolean",
        "fillet",
        "chamfer",
        "set_placement",
        "set_property",
        "delete_objects",
        "measure",
        "export",
        "view_image",
        "undo",
        "redo",
        "recompute",
    ];
    for name in all {
        let tool = tools
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} missing"));
        let description = tool.description.as_deref().unwrap_or_default();
        assert!(description.len() > 80, "{name}: {description}");
        assert!(
            description.contains("Returns"),
            "{name} must say what it returns"
        );
        assert!(tool.annotations.is_some(), "{name} needs annotations");
        let schema = serde_json::to_value(&tool.input_schema).unwrap();
        assert_eq!(schema["additionalProperties"], false, "{name}");
        if let Some(properties) = schema["properties"].as_object() {
            for (field, property) in properties {
                assert!(
                    property.get("description").is_some() || property.get("$ref").is_some(),
                    "{name} {field} needs a description: {property}"
                );
            }
        }
    }
    // Tools that take or give lengths say they are millimeters; turns say degrees.
    for name in [
        "create_shape",
        "extrude_profile",
        "fillet",
        "chamfer",
        "set_placement",
        "set_property",
        "measure",
        "get_object",
        "list_objects",
    ] {
        let description = tools
            .iter()
            .find(|t| t.name == name)
            .unwrap()
            .description
            .clone()
            .unwrap();
        assert!(description.contains("millimeters"), "{name}: {description}");
    }
    let placement = tools.iter().find(|t| t.name == "set_placement").unwrap();
    assert!(
        placement
            .description
            .as_deref()
            .unwrap()
            .contains("degrees")
    );
    let read_only = |name: &str| {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        serde_json::to_value(tool.annotations.as_ref().unwrap()).unwrap()["readOnlyHint"] == true
    };
    for name in [
        "list_documents",
        "list_objects",
        "get_object",
        "measure",
        "view_image",
    ] {
        assert!(read_only(name), "{name}");
    }
    for name in [
        "create_shape",
        "delete_objects",
        "undo",
        "export",
        "save_document",
    ] {
        assert!(!read_only(name), "{name}");
    }
    h.stop().await;
}

#[tokio::test]
async fn a_change_freecad_fails_to_keep_is_rolled_back_and_says_so() {
    let mut fake = FakeCad::new();
    fake.new_document(DOC).unwrap();
    fake.fail_commits(true);
    let h = common::start_on(CadHandle::inline(fake)).await;
    let (code, message) = refused(
        &h,
        "create_shape",
        json!({ "document": DOC, "shape": a_box() }),
    )
    .await;
    assert_eq!(code, "FREECAD_FAILED");
    assert!(message.contains("rolled back"), "{message}");
    assert!(object_names(&h).await.is_empty());
    h.stop().await;
}

#[tokio::test]
async fn nothing_is_changed_while_the_user_is_editing() {
    let mut fake = FakeCad::new();
    fake.new_document(DOC).unwrap();
    fake.user_editing(DOC, true).unwrap();
    let h = common::start_on(CadHandle::inline(fake)).await;
    for (tool, arguments) in [
        ("create_shape", json!({ "document": DOC, "shape": a_box() })),
        ("add_carcass", add("Bookcase")),
        ("undo", json!({ "document": DOC })),
    ] {
        let (code, message) = refused(&h, tool, arguments).await;
        assert_eq!(code, "USER_EDITING", "{tool}");
        assert!(message.contains("finish or cancel"), "{tool}: {message}");
    }
    assert!(object_names(&h).await.is_empty());
    h.stop().await;
}

#[tokio::test]
async fn an_agent_never_undoes_the_users_own_edit() {
    let mut fake = FakeCad::new();
    fake.new_document(DOC).unwrap();
    fake.user_change(DOC, "Move", "Mine").unwrap();
    let h = common::start_on(CadHandle::inline(fake)).await;
    let (code, message) = refused(&h, "undo", json!({ "document": DOC })).await;
    assert_eq!(code, "NOT_POSSIBLE");
    assert!(message.contains("user's own edit"), "{message}");
    assert_eq!(object_names(&h).await, ["Mine"]);
    // The agent's own change on top of it undoes as usual.
    make_box(&h, 0.0).await;
    done(&h, "undo", json!({ "document": DOC })).await;
    assert_eq!(object_names(&h).await, ["Mine"]);
    h.stop().await;
}

#[tokio::test]
async fn network_paths_are_refused() {
    let h = common::start().await;
    make_box(&h, 0.0).await;
    for path in [
        r"\\server\share\part.step",
        r"\\?\C:\part.step",
        r"\\.\C:\part.step",
        "//server/share/part.step",
    ] {
        let (code, message) = refused(
            &h,
            "export",
            json!({ "document": DOC, "format": "step", "path": path }),
        )
        .await;
        assert_eq!(code, "INVALID_ARGUMENTS", "{path}");
        assert!(message.contains("`path`"), "{path}: {message}");
    }
    let (code, _) = refused(
        &h,
        "save_document",
        json!({ "document": DOC, "path": r"\\server\share\shop.FCStd" }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    let (code, _) = refused(
        &h,
        "open_document",
        json!({ "path": r"\\server\share\shop.FCStd" }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    h.stop().await;
}

#[tokio::test]
async fn the_furniture_design_is_changed_only_by_the_furniture_tools() {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;
    let root = done(&h, "list_objects", json!({ "document": DOC })).await["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["label"] == "Joinwright")
        .map(|o| o["name"].as_str().unwrap().to_string())
        .expect("the Joinwright group");
    let (code, message) = refused(
        &h,
        "set_property",
        json!({
            "document": DOC, "object": root, "property": "JoinwrightProject",
            "value": { "type": "text", "value": "{}" }
        }),
    )
    .await;
    assert_eq!(code, "INVALID_ARGUMENTS");
    assert!(message.contains("furniture tools"), "{message}");
    assert_eq!(h.design().await["pieces"][0]["name"], "Bookcase");
    h.stop().await;
}

#[tokio::test]
async fn a_saved_document_is_not_modified_and_closes_without_discarding() {
    let h = common::start().await;
    make_box(&h, 0.0).await;
    let path = temp_path("saved.FCStd");
    let saved = done(
        &h,
        "save_document",
        json!({ "document": DOC, "path": path }),
    )
    .await;
    assert_eq!(saved["modified"], false, "{saved}");
    done(&h, "close_document", json!({ "document": DOC })).await;
    h.stop().await;
}
