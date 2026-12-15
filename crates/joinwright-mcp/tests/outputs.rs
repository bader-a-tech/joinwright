mod common;

use common::{DOC, add};
use joinwright_core::catalog::Catalog;
use joinwright_core::template::Template;
use joinwright_engine::{Command, Engine};
use joinwright_output::{cutlist, hardware};
use serde_json::{Value, json};

async fn with_bookcase() -> common::Harness {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;
    h
}

fn doc() -> Value {
    json!({ "document": DOC })
}

/// The reference bookcase built straight through the engine, for comparing CSV text.
fn engine_with_bookcase() -> Engine {
    let mut template = common::bookcase();
    template["template"] = json!("carcass");
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(Command::AddPiece {
            name: "Bookcase".to_string(),
            template: serde_json::from_value::<Template>(template).unwrap(),
            placement: None,
        })
        .unwrap();
    engine
}

#[tokio::test]
async fn the_hardware_list_counts_every_fitting() {
    let h = with_bookcase().await;
    let list = h.ok("get_hardware_list", doc()).await;
    let counts: Vec<(&str, u64)> = list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["hardware"].as_str().unwrap(),
                row["quantity"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        [("cam-15", 12), ("dowel-8x30", 12), ("shelf-pin-5", 8)]
    );

    let csv = list["csv"].as_str().unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "hardware,name_key,quantity");
    assert_eq!(lines.len(), 4);
    assert!(lines[1].starts_with("cam-15,") && lines[1].ends_with(",12"));
    let engine = engine_with_bookcase();
    assert_eq!(csv, hardware::to_csv(&engine.hardware_list().unwrap()));
    h.stop().await;
}

#[tokio::test]
async fn the_cut_list_gives_every_part_with_its_banding() {
    let h = with_bookcase().await;
    let list = h.ok("get_cut_list", doc()).await;
    let rows = list["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    let a = rows.iter().find(|row| row["label"] == "A").unwrap();
    assert_eq!(a["piece"], "Bookcase");
    assert_eq!(a["role"], "side");
    assert_eq!(
        (&a["length"], &a["width"], &a["thickness"]),
        (&json!("2000"), &json!("298"), &json!("18"))
    );
    // The front edge runs the full height, on the low y side: L1.
    assert_eq!(
        a["edge_banding"],
        json!([{ "edge": "L1", "band": "pvc-2" }])
    );

    let engine = engine_with_bookcase();
    assert_eq!(
        list["csv"].as_str().unwrap(),
        cutlist::to_csv(&engine.cut_list().unwrap())
    );
    h.stop().await;
}

#[tokio::test]
async fn an_exported_project_imports_into_a_fresh_freecad() {
    let old = with_bookcase().await;
    let mut wider = common::bookcase();
    wider["width"] = json!(900);
    old.ok(
        "update_carcass",
        json!({ "document": DOC, "piece_id": 0, "carcass": wider }),
    )
    .await;
    let mut exported = old.ok("export_project", doc()).await;
    assert_eq!(exported["project"]["schema_version"], 1);
    assert_eq!(exported["project"]["pieces"][0]["width"], "900");
    let before = old.design().await;
    old.stop().await;

    let new = common::start().await;
    exported["document"] = json!(DOC);
    let imported = new.ok("import_project", exported).await;
    let changes = imported["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 8);
    assert!(changes.iter().all(|c| c["change"] == "added"));
    assert_eq!(new.design().await, before);

    // An import is one step in FreeCAD's undo history like any other change.
    new.undo().await;
    assert_eq!(new.design().await["pieces"], json!([]));
    new.stop().await;
}

#[tokio::test]
async fn a_bad_project_is_refused_and_changes_nothing() {
    let h = with_bookcase().await;
    let before = h.design().await;
    let export = || async { h.ok("export_project", doc()).await };
    let import = |mut project: Value| {
        project["document"] = json!(DOC);
        project
    };

    let mut newer = export().await;
    newer["project"]["schema_version"] = json!(99);
    let error = h.refused("import_project", import(newer)).await;
    assert_eq!(error["code"], "INVALID_PROJECT");
    assert!(error["message"].as_str().unwrap().contains("99"), "{error}");

    let error = h
        .refused(
            "import_project",
            json!({ "document": DOC, "project": { "nonsense": true } }),
        )
        .await;
    assert_eq!(error["code"], "INVALID_PROJECT");

    let mut duplicated = export().await;
    let piece = duplicated["project"]["pieces"][0].clone();
    duplicated["project"]["pieces"]
        .as_array_mut()
        .unwrap()
        .push(piece);
    let error = h.refused("import_project", import(duplicated)).await;
    assert_eq!(error["code"], "INVALID_PROJECT");

    let mut other_catalog = export().await;
    other_catalog["project"]["catalog_version"] = json!("1999.1.0");
    let error = h.refused("import_project", import(other_catalog)).await;
    assert_eq!(error["code"], "CATALOG_MISMATCH");

    assert_eq!(h.design().await, before);
    h.stop().await;
}

#[tokio::test]
async fn malformed_import_arguments_are_invalid_arguments() {
    let h = common::start().await;
    for arguments in [
        json!({ "document": DOC }),
        json!({ "project": {} }),
        json!({ "document": DOC, "project": "not an object" }),
        json!({ "document": DOC, "project": {}, "extra": 1 }),
    ] {
        let error = h.refused("import_project", arguments.clone()).await;
        assert_eq!(error["code"], "INVALID_ARGUMENTS", "{arguments}");
    }
    h.stop().await;
}

#[tokio::test]
async fn outputs_of_an_empty_design_are_empty() {
    let h = common::start().await;
    for tool in ["get_cut_list", "get_hardware_list"] {
        let list = h.ok(tool, doc()).await;
        assert_eq!(list["rows"], json!([]), "{tool}");
        assert_eq!(list["csv"].as_str().unwrap().lines().count(), 1, "{tool}");
    }
    let exported = h.ok("export_project", doc()).await;
    assert_eq!(exported["project"]["pieces"], json!([]));
    h.stop().await;
}

#[tokio::test]
async fn the_output_tools_are_described() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    for name in [
        "get_cut_list",
        "get_hardware_list",
        "export_project",
        "import_project",
    ] {
        let tool = tools
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} missing"));
        assert!(
            tool.description.as_deref().is_some_and(|d| d.len() > 20),
            "{name} needs a real description"
        );
    }
    let import = tools.iter().find(|t| t.name == "import_project").unwrap();
    let schema: Value = serde_json::to_value(&import.input_schema).unwrap();
    assert_eq!(schema["properties"]["project"]["type"], "object");
    assert!(
        !schema["properties"]["project"]["description"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    h.stop().await;
}

#[tokio::test]
async fn a_project_from_the_previous_catalog_imports_and_exports_with_the_new_one() {
    let old = with_bookcase().await;
    let mut exported = old.ok("export_project", doc()).await;
    old.stop().await;
    exported["project"]["catalog_version"] = json!("2026.11.0");
    exported["document"] = json!(DOC);

    let new = common::start().await;
    new.ok("import_project", exported).await;
    let again = new.ok("export_project", doc()).await;
    assert_eq!(again["project"]["catalog_version"], "2026.12.0");
    new.stop().await;
}
