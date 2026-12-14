mod common;

use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_mcp::JoinwrightServer;
use serde_json::json;
use std::path::PathBuf;

#[tokio::test]
async fn an_ai_designs_a_bookcase_end_to_end() {
    let h = common::start().await;
    let added = h
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(added["added"], 0);
    assert_eq!(added["changes"].as_array().unwrap().len(), 8);

    let mut wider = common::bookcase();
    wider["width"] = json!(900);
    let changed = h
        .ok("update_carcass", json!({ "piece_id": 0, "carcass": wider }))
        .await;
    let b = changed["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["label"] == "B")
        .unwrap();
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
async fn the_design_view_shows_every_part() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({ "name": "Bookcase", "carcass": common::bookcase() }),
    )
    .await;
    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["revision"], 1);
    assert_eq!(design["catalog_version"], "2026.11.0");
    let piece = &design["pieces"][0];
    assert_eq!(piece["id"], 0);
    assert_eq!(piece["name"], "Bookcase");
    assert_eq!(piece["template"], "carcass");
    assert_eq!(
        piece["carcass"]["adjustable_shelves"],
        json!(["400", "1500"])
    );
    assert!(piece["carcass"].get("template").is_none(), "{piece}");

    let a = piece["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["label"] == "A")
        .unwrap();
    assert_eq!(
        a,
        &json!({
            "label": "A", "role": "side", "material": "melamine-white-18",
            "size": { "x": "18", "y": "300", "z": "2000" },
            "position": { "x": "0", "y": "0", "z": "0" },
            "edge_banding": ["neg_y"]
        })
    );
    h.stop().await;
}

#[tokio::test]
async fn a_refused_change_explains_itself_and_changes_nothing() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({ "name": "Bookcase", "carcass": common::bookcase() }),
    )
    .await;

    let mut crowded = common::bookcase();
    crowded["fixed_shelves"] = json!([1000, 1005]);
    let error = h
        .refused(
            "update_carcass",
            json!({ "piece_id": 0, "carcass": crowded }),
        )
        .await;
    assert_eq!(error["code"], "TEMPLATE");
    assert!(error["message"].as_str().unwrap().contains("too close"));
    assert!(error.get("issues").is_none(), "{error}");

    let error = h.refused("remove_piece", json!({ "piece_id": 7 })).await;
    assert_eq!(error["code"], "UNKNOWN_PIECE");

    let error = h.refused("redo", json!({})).await;
    assert_eq!(error["code"], "NOTHING_TO_REDO");

    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["revision"], 1);
    assert_eq!(
        design["pieces"][0]["carcass"]["fixed_shelves"],
        json!(["1000"])
    );
    h.stop().await;
}

#[tokio::test]
async fn a_refusal_reads_as_text_too() {
    let h = common::start().await;
    let result = h.call("undo", json!({})).await;
    assert_eq!(result.is_error, Some(true));
    let text = serde_json::to_value(&result.content).unwrap().to_string();
    assert!(text.contains("there is nothing to undo"), "{text}");
    assert_eq!(
        result.structured_content.unwrap()["code"],
        "NOTHING_TO_UNDO"
    );
    h.stop().await;
}

#[tokio::test]
async fn bad_arguments_are_tool_errors_not_crashes() {
    let h = common::start().await;
    let mut bad = common::bookcase();
    bad["colour"] = json!("red");
    let result = h
        .call("add_carcass", json!({ "name": "X", "carcass": bad }))
        .await;
    assert_eq!(result.is_error, Some(true));
    let result = h
        .call(
            "add_carcass",
            json!({ "name": "X", "carcass": { "width": "wide" } }),
        )
        .await;
    assert_eq!(result.is_error, Some(true));
    let result = h.call("remove_piece", json!({})).await;
    assert_eq!(result.is_error, Some(true));
    let error = result.structured_content.expect("structured error");
    assert_eq!(error["code"], "INVALID_ARGUMENTS");
    assert!(
        error["message"].as_str().unwrap().contains("piece_id"),
        "{error}"
    );
    h.stop().await;
}

#[tokio::test]
async fn every_tool_has_a_schema_and_a_description() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    for name in [
        "get_catalog",
        "add_carcass",
        "update_carcass",
        "rename_piece",
        "remove_piece",
        "undo",
        "redo",
        "get_design",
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
    let add = tools.iter().find(|t| t.name == "add_carcass").unwrap();
    let schema = serde_json::to_string(&add.input_schema).unwrap();
    assert!(schema.contains("adjustable_shelves") && schema.contains("Millimeters"));

    let rename = tools.iter().find(|t| t.name == "rename_piece").unwrap();
    let schema = serde_json::to_value(&rename.input_schema).unwrap();
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["additionalProperties"], false);
    for field in ["piece_id", "name"] {
        let description = schema["properties"][field]["description"]
            .as_str()
            .unwrap_or_default();
        assert!(
            !description.is_empty(),
            "rename_piece {field} needs a description"
        );
    }
    h.stop().await;
}

#[tokio::test]
async fn pieces_can_be_renamed_but_names_stay_unique() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({ "name": "Bookcase", "carcass": common::bookcase() }),
    )
    .await;
    let second = h
        .ok(
            "add_carcass",
            json!({ "name": "Hall", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(second["added"], 1);

    let renamed = h
        .ok("rename_piece", json!({ "piece_id": 0, "name": "Study" }))
        .await;
    assert_eq!(renamed["revision"], 3);

    let error = h
        .refused("rename_piece", json!({ "piece_id": 1, "name": "Study" }))
        .await;
    assert_eq!(error["code"], "NAME_TAKEN");
    assert!(error["message"].as_str().unwrap().contains("Study"));

    let error = h
        .refused(
            "add_carcass",
            json!({ "name": " ", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(error["code"], "EMPTY_NAME");

    let design = h.ok("get_design", json!({})).await;
    let names: Vec<&str> = design["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Study", "Hall"]);
    h.stop().await;
}

#[tokio::test]
async fn a_removed_piece_is_gone_and_comes_back_on_undo() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({ "name": "Bookcase", "carcass": common::bookcase() }),
    )
    .await;
    let removed = h.ok("remove_piece", json!({ "piece_id": 0 })).await;
    let changes = removed["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 8);
    assert!(changes.iter().all(|c| c["change"] == "removed"));
    assert_eq!(h.ok("get_design", json!({})).await["pieces"], json!([]));

    h.ok("undo", json!({})).await;
    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["pieces"][0]["name"], "Bookcase");

    let redone = h.ok("redo", json!({})).await;
    assert_eq!(redone["revision"], 4);
    assert_eq!(h.ok("get_design", json!({})).await["pieces"], json!([]));
    h.stop().await;
}

#[tokio::test]
async fn two_clients_share_one_design() {
    let server = JoinwrightServer::new(Catalog::builtin());
    let first = common::start_with(server.clone()).await;
    let second = common::start_with(server).await;

    first
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    let seen = second.ok("get_design", json!({})).await;
    assert_eq!(seen["revision"], 1);
    assert_eq!(seen["pieces"][0]["name"], "Bookcase");

    second
        .ok("rename_piece", json!({ "piece_id": 0, "name": "Study" }))
        .await;
    let seen = first.ok("get_design", json!({})).await;
    assert_eq!(seen["pieces"][0]["name"], "Study");

    first.stop().await;
    second.stop().await;
}

/// A fresh project file path for one test, removed when dropped.
struct TempProject(PathBuf);

impl TempProject {
    fn new(test: &str) -> TempProject {
        let path =
            std::env::temp_dir().join(format!("joinwright-mcp-{}-{test}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        TempProject(path)
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let mut tmp = self.0.clone().into_os_string();
        tmp.push(".tmp");
        let _ = std::fs::remove_file(tmp);
    }
}

#[tokio::test]
async fn every_kept_change_is_saved_to_the_project_file() {
    let file = TempProject::new("autosave");
    let server = JoinwrightServer::with_project_file(Catalog::builtin(), &file.0).unwrap();
    let h = common::start_with(server).await;

    let added = h
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(added["saved"], true, "{added}");
    let saved = Project::from_json(&std::fs::read_to_string(&file.0).unwrap()).unwrap();
    assert_eq!(saved.pieces.len(), 1);
    assert_eq!(saved.pieces[0].name, "Bookcase");

    let before = std::fs::read(&file.0).unwrap();
    let mut crowded = common::bookcase();
    crowded["fixed_shelves"] = json!([1000, 1005]);
    h.refused(
        "update_carcass",
        json!({ "piece_id": 0, "carcass": crowded }),
    )
    .await;
    assert_eq!(std::fs::read(&file.0).unwrap(), before);

    let renamed = h
        .ok("rename_piece", json!({ "piece_id": 0, "name": "Study" }))
        .await;
    assert_eq!(renamed["saved"], true);
    let design = h.ok("get_design", json!({})).await;
    h.stop().await;

    let again = JoinwrightServer::with_project_file(Catalog::builtin(), &file.0).unwrap();
    let h = common::start_with(again).await;
    let mut reopened = h.ok("get_design", json!({})).await;
    let mut design = design;
    reopened.as_object_mut().unwrap().remove("revision");
    design.as_object_mut().unwrap().remove("revision");
    assert_eq!(reopened, design);
    h.stop().await;
}

#[tokio::test]
async fn without_a_project_file_nothing_says_saved() {
    let h = common::start().await;
    let added = h
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    assert!(added.get("saved").is_none(), "{added}");
    h.stop().await;
}

#[tokio::test]
async fn a_failed_save_keeps_the_change_and_says_why() {
    let dir = TempProject::new("missing-dir");
    let path = dir.0.join("project.json");
    let server = JoinwrightServer::with_project_file(Catalog::builtin(), &path).unwrap();
    let h = common::start_with(server).await;

    let added = h
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(added["saved"], false, "{added}");
    assert!(
        added["save_error"]
            .as_str()
            .unwrap()
            .contains("project.json"),
        "{added}"
    );
    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["pieces"][0]["name"], "Bookcase");
    h.stop().await;
}

#[test]
fn a_corrupt_project_file_refuses_to_start() {
    let file = TempProject::new("corrupt");
    std::fs::write(&file.0, "{ not json").unwrap();
    let error = JoinwrightServer::with_project_file(Catalog::builtin(), &file.0)
        .err()
        .expect("refused");
    assert!(error.contains(&file.0.display().to_string()), "{error}");

    std::fs::write(
        &file.0,
        r#"{ "schema_version": 1, "catalog_version": "1999.1.0", "pieces": [] }"#,
    )
    .unwrap();
    let error = JoinwrightServer::with_project_file(Catalog::builtin(), &file.0)
        .err()
        .expect("refused");
    assert!(error.contains("1999.1.0"), "{error}");
}
