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
    assert_eq!(renamed["revision"], 2);
    let saved_name = || {
        let project = Project::from_json(&std::fs::read_to_string(&file.0).unwrap()).unwrap();
        project
            .pieces
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(saved_name(), ["Study"]);

    // Undo and redo are kept changes too: each moves the revision on and is saved.
    let undone = h.ok("undo", json!({})).await;
    assert_eq!(
        (undone["revision"].clone(), undone["saved"].clone()),
        (json!(3), json!(true))
    );
    assert_eq!(saved_name(), ["Bookcase"]);
    let redone = h.ok("redo", json!({})).await;
    assert_eq!(
        (redone["revision"].clone(), redone["saved"].clone()),
        (json!(4), json!(true))
    );
    assert_eq!(saved_name(), ["Study"]);

    // So is an import, which replaces the file with the imported design.
    let mut exported = h.ok("export_project", json!({})).await;
    exported["project"]["pieces"][0]["name"] = json!("Imported");
    let imported = h.ok("import_project", exported).await;
    assert_eq!(
        (imported["revision"].clone(), imported["saved"].clone()),
        (json!(5), json!(true))
    );
    assert_eq!(saved_name(), ["Imported"]);
    assert!(!std::path::Path::new(&format!("{}.tmp", file.0.display())).exists());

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

/// A fresh folder path for one test, removed with everything in it when dropped.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new(test: &str) -> TempFolder {
        let path =
            std::env::temp_dir().join(format!("joinwright-mcp-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        TempFolder(path)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn autosave_creates_the_folder_for_the_project_file() {
    let dir = TempFolder::new("new-folder");
    let path = dir.0.join("not-yet").join("design.json");
    let server = JoinwrightServer::with_project_file(Catalog::builtin(), &path).unwrap();
    let h = common::start_with(server).await;
    let added = h
        .ok(
            "add_carcass",
            json!({ "name": "Bookcase", "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(added["saved"], true, "{added}");
    assert!(path.exists());
    h.stop().await;
}

#[tokio::test]
async fn a_failed_save_keeps_the_change_and_says_why() {
    // The project's folder would have to be where a file already is, so saving fails.
    let blocker = TempProject::new("blocked-folder");
    std::fs::write(&blocker.0, "").unwrap();
    let path = blocker.0.join("project.json");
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

#[tokio::test]
async fn a_huge_carcass_is_refused_fast() {
    let h = common::start().await;
    for depth in [100_000_000_i64, 10_000_000_000] {
        let mut huge = common::bookcase();
        huge["depth"] = json!(depth);
        let started = std::time::Instant::now();
        let error = h
            .refused("add_carcass", json!({ "name": "Huge", "carcass": huge }))
            .await;
        let elapsed = started.elapsed();
        assert!(elapsed.as_millis() < 1000, "took {elapsed:?}");
        assert_eq!(error["code"], "TEMPLATE");
        assert!(
            error["message"].as_str().unwrap().contains("at most 10000"),
            "{error}"
        );
    }
    assert_eq!(h.ok("get_design", json!({})).await["pieces"], json!([]));
    h.stop().await;
}

#[tokio::test]
async fn an_invalid_design_lists_every_issue() {
    let h = common::start().await;
    // Too tall and too wide for a 2800 x 2070 sheet, with a dozen shelves that are too.
    let mut tall = common::bookcase();
    tall["width"] = json!(3000);
    tall["height"] = json!(3000);
    tall["fixed_shelves"] = json!((0..12).map(|i| 200 + 192 * i).collect::<Vec<_>>());
    tall["adjustable_shelves"] = json!([]);
    let error = h
        .refused("add_carcass", json!({ "name": "Tall", "carcass": tall }))
        .await;
    assert_eq!(error["code"], "INVALID_DESIGN");
    let issues = error["issues"].as_array().unwrap();
    assert!(issues.len() > 10, "{error}");
    for issue in issues {
        assert_eq!(issue["code"], "PANEL_EXCEEDS_SHEET", "{issue}");
        assert_eq!(issue["severity"], "error", "{issue}");
        assert_eq!(issue["piece"], "Tall", "{issue}");
        assert_eq!(issue["parts"].as_array().unwrap().len(), 1, "{issue}");
        assert!(issue["message"].as_str().unwrap().contains("sheet"));
    }
    // The message shows the first ten and counts the rest; the array has them all.
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains(&format!("and {} more", issues.len() - 10)),
        "{message}"
    );
    assert_eq!(h.ok("get_design", json!({})).await["revision"], 0);
    h.stop().await;
}

#[tokio::test]
async fn malformed_arguments_to_every_tool_are_invalid_arguments() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({ "name": "Bookcase", "carcass": common::bookcase() }),
    )
    .await;
    let cases = [
        ("update_carcass", json!({ "carcass": common::bookcase() })),
        ("update_carcass", json!({ "piece_id": 0 })),
        (
            "update_carcass",
            json!({ "piece_id": -1, "carcass": common::bookcase() }),
        ),
        (
            "update_carcass",
            json!({ "piece_id": "0", "carcass": common::bookcase() }),
        ),
        (
            "update_carcass",
            json!({ "piece_id": 0, "carcass": common::bookcase(), "extra": true }),
        ),
        ("rename_piece", json!({ "piece_id": 0 })),
        ("rename_piece", json!({ "name": "Study" })),
        ("rename_piece", json!({ "piece_id": -1, "name": "Study" })),
        ("rename_piece", json!({ "piece_id": 0, "name": 5 })),
        ("remove_piece", json!({})),
        ("remove_piece", json!({ "piece_id": -1 })),
        ("remove_piece", json!({ "piece_id": 4_294_967_296_u64 })),
        ("remove_piece", json!({ "piece_id": 0.5 })),
        ("remove_piece", json!({ "piece_id": 0, "force": true })),
    ];
    for (tool, arguments) in cases {
        let error = h.refused(tool, arguments.clone()).await;
        assert_eq!(error["code"], "INVALID_ARGUMENTS", "{tool} {arguments}");
    }
    // None of them touched the design.
    let design = h.ok("get_design", json!({})).await;
    assert_eq!(design["revision"], 1);
    assert_eq!(design["pieces"][0]["name"], "Bookcase");
    h.stop().await;
}

#[tokio::test]
async fn names_and_piece_counts_have_limits() {
    let h = common::start().await;
    let long = "x".repeat(201);
    let error = h
        .refused(
            "add_carcass",
            json!({ "name": long, "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(error["code"], "NAME_TOO_LONG");

    // 201 pieces, more than a project may hold, arrive in one project file.
    let mut piece = common::bookcase();
    piece["template"] = json!("carcass");
    let pieces: Vec<_> = (0..201)
        .map(|i| {
            let mut piece = piece.clone();
            piece["id"] = json!(i);
            piece["name"] = json!(format!("Case {i}"));
            piece
        })
        .collect();
    let project = json!({ "schema_version": 1, "catalog_version": "2026.11.0", "pieces": pieces });
    let error = h
        .refused("import_project", json!({ "project": project }))
        .await;
    assert_eq!(error["code"], "PIECE_LIMIT");
    assert_eq!(h.ok("get_design", json!({})).await["revision"], 0);
    h.stop().await;
}

#[tokio::test]
async fn concurrent_changes_are_all_kept() {
    let server = JoinwrightServer::new(Catalog::builtin());
    let first = common::start_with(server.clone()).await;
    let second = common::start_with(server).await;
    let add = |name: &str| json!({ "name": name, "carcass": common::bookcase() });
    let (a, b, c, d) = tokio::join!(
        first.ok("add_carcass", add("A")),
        second.ok("add_carcass", add("B")),
        first.ok("add_carcass", add("C")),
        second.ok("add_carcass", add("D")),
    );
    let mut ids: Vec<u64> = [a, b, c, d]
        .iter()
        .map(|added| added["added"].as_u64().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, [0, 1, 2, 3]);
    let design = first.ok("get_design", json!({})).await;
    assert_eq!(design["revision"], 4);
    assert_eq!(design["pieces"].as_array().unwrap().len(), 4);
    first.stop().await;
    second.stop().await;
}

#[tokio::test]
async fn tools_say_whether_they_change_the_design() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    let annotations = |name: &str| {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        serde_json::to_value(tool.annotations.as_ref().expect("annotated")).unwrap()
    };
    for name in [
        "get_catalog",
        "get_design",
        "get_cut_list",
        "get_hardware_list",
        "export_project",
    ] {
        let a = annotations(name);
        assert_eq!(a["readOnlyHint"], true, "{name} {a}");
        assert_eq!(a["idempotentHint"], true, "{name} {a}");
    }
    for name in ["import_project", "remove_piece"] {
        let a = annotations(name);
        assert_eq!(a["readOnlyHint"], false, "{name} {a}");
        assert_eq!(a["destructiveHint"], true, "{name} {a}");
    }
    assert_eq!(annotations("add_carcass")["destructiveHint"], false);
    let import = tools.iter().find(|t| t.name == "import_project").unwrap();
    let description = import.description.as_deref().unwrap();
    assert!(
        description.contains("export_project first"),
        "{description}"
    );
    assert!(description.contains("no undo"), "{description}");
    h.stop().await;
}
