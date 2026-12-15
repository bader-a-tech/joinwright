//! The furniture design lives in the FreeCAD document: the server keeps nothing
//! between calls, FreeCAD's undo takes changes back, and each document has its own.

mod common;

use common::{DOC, add};
use joinwright_cad::CadExt;
use joinwright_core::project::Project;
use joinwright_scene::Scene;
use serde_json::json;

#[tokio::test]
async fn adding_a_carcass_stores_the_design_and_draws_it() {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;

    let stored = h
        .cad(|cad| cad.furniture_design(DOC).unwrap())
        .await
        .expect("a design in the document");
    let project = Project::from_json(&stored).unwrap();
    assert_eq!(project.pieces.len(), 1);
    assert_eq!(project.pieces[0].name, "Bookcase");

    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    let boards = objects
        .iter()
        .filter(|o| o.parent.as_deref() == Some("jw0"))
        .count();
    assert_eq!(boards, 8);
    assert!(objects.iter().any(|o| o.label == "Joinwright"));
    h.stop().await;
}

#[tokio::test]
async fn a_second_server_on_the_same_freecad_sees_the_same_design() {
    let first = common::start().await;
    first.ok("add_carcass", add("Bookcase")).await;
    let design = first.design().await;
    let cad = first.cad.clone();
    first.stop().await;

    // The first server is gone; the design is still in FreeCAD.
    let second = common::start_on(cad).await;
    assert_eq!(second.design().await, design);
    second.stop().await;

    // Another FreeCAD has no design: nothing was kept by the server.
    let elsewhere = common::start().await;
    assert_eq!(elsewhere.design().await["pieces"], json!([]));
    elsewhere.stop().await;
}

#[tokio::test]
async fn freecad_undo_restores_the_design_and_its_boards_together() {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;
    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    let mut wider = common::bookcase();
    wider["width"] = json!(900);
    h.ok(
        "update_carcass",
        json!({ "document": DOC, "piece_id": 0, "carcass": wider }),
    )
    .await;
    h.undo().await;
    assert_eq!(h.design().await["pieces"][0]["carcass"]["width"], "800");
    assert_eq!(h.cad(|cad| cad.objects(DOC).unwrap()).await, objects);

    // One more undo takes back the add, so the update was one step.
    h.undo().await;
    assert_eq!(h.design().await["pieces"], json!([]));
    assert!(h.cad(|cad| cad.objects(DOC).unwrap()).await.is_empty());
    h.stop().await;
}

#[tokio::test]
async fn refusals_and_changes_that_change_nothing_leave_no_undo_step() {
    let h = common::start().await;
    h.ok("add_carcass", add("Bookcase")).await;
    let mut crowded = common::bookcase();
    crowded["fixed_shelves"] = json!([1000, 1005]);
    h.refused(
        "update_carcass",
        json!({ "document": DOC, "piece_id": 0, "carcass": crowded }),
    )
    .await;
    h.refused("add_carcass", add("Bookcase")).await;
    let same = h
        .ok(
            "update_carcass",
            json!({ "document": DOC, "piece_id": 0, "carcass": common::bookcase() }),
        )
        .await;
    assert_eq!(same["changes"], json!([]));
    assert!(same.get("drawn").is_none(), "{same}");

    // The add is the only step: one undo leaves the document empty.
    h.undo().await;
    assert_eq!(h.design().await["pieces"], json!([]));
    let nothing = h.cad(|cad| cad.undo(DOC)).await;
    assert!(nothing.is_err());
    h.stop().await;
}

#[tokio::test]
async fn two_documents_hold_two_designs() {
    let h = common::start().await;
    let other = h.cad(|cad| cad.new_document("Garage").unwrap().name).await;
    h.ok("add_carcass", add("Bookcase")).await;
    h.ok(
        "add_carcass",
        json!({ "document": other, "name": "Shelving", "carcass": common::bookcase() }),
    )
    .await;
    h.ok(
        "rename_piece",
        json!({ "document": other, "piece_id": 0, "name": "Racking" }),
    )
    .await;

    assert_eq!(h.design().await["pieces"][0]["name"], "Bookcase");
    let garage = h.ok("get_design", json!({ "document": other })).await;
    assert_eq!(garage["document"], "Garage");
    assert_eq!(garage["pieces"][0]["name"], "Racking");
    let rows = h.ok("get_cut_list", json!({ "document": other })).await["rows"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(rows, 8);
    let exported = h.ok("export_project", json!({ "document": other })).await;
    assert_eq!(exported["project"]["pieces"][0]["name"], "Racking");
    h.stop().await;
}

#[tokio::test]
async fn a_document_that_is_not_open_is_named_in_the_error() {
    let h = common::start().await;
    for (tool, arguments) in [
        ("get_design", json!({ "document": "Nowhere" })),
        ("get_cut_list", json!({ "document": "Nowhere" })),
        ("get_hardware_list", json!({ "document": "Nowhere" })),
        ("export_project", json!({ "document": "Nowhere" })),
        (
            "add_carcass",
            json!({ "document": "Nowhere", "name": "X", "carcass": common::bookcase() }),
        ),
        (
            "remove_piece",
            json!({ "document": "Nowhere", "piece_id": 0 }),
        ),
    ] {
        let error = h.refused(tool, arguments).await;
        assert_eq!(error["code"], "NO_DOCUMENT", "{tool} {error}");
        assert!(
            error["message"].as_str().unwrap().contains("Nowhere"),
            "{tool} {error}"
        );
    }
    h.stop().await;
}

#[tokio::test]
async fn a_stored_design_that_cant_be_read_says_so_and_can_be_replaced() {
    let h = common::start().await;
    h.cad(|cad| {
        cad.transaction(DOC, "Break it", |cad| {
            cad.set_furniture(DOC, "{ not json", &Scene::default())
        })
        .unwrap()
    })
    .await;
    let error = h.refused("get_design", json!({ "document": DOC })).await;
    assert_eq!(error["code"], "INVALID_STORED_DESIGN", "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains(DOC) && message.contains("import_project"),
        "{message}"
    );
    let error = h.refused("add_carcass", add("Bookcase")).await;
    assert_eq!(error["code"], "INVALID_STORED_DESIGN", "{error}");

    // An import replaces it.
    let project = json!({ "schema_version": 1, "catalog_version": "2026.12.0", "pieces": [] });
    h.ok(
        "import_project",
        json!({ "document": DOC, "project": project }),
    )
    .await;
    assert_eq!(h.design().await["pieces"], json!([]));
    h.ok("add_carcass", add("Bookcase")).await;
    h.stop().await;
}

#[tokio::test]
async fn other_objects_in_the_document_are_never_touched() {
    let h = common::start().await;
    let mine = h
        .cad(|cad| {
            let spec = joinwright_cad::ShapeSpec::Box {
                length: 10.0,
                width: 10.0,
                height: 10.0,
            };
            cad.transaction(DOC, "Mine", |cad| {
                cad.create_shape(DOC, &spec, Some("Jig"), None)
            })
            .unwrap()
        })
        .await;
    h.ok("add_carcass", add("Bookcase")).await;
    h.ok("remove_piece", json!({ "document": DOC, "piece_id": 0 }))
        .await;
    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    assert!(objects.contains(&mine), "{objects:?}");
    h.stop().await;
}
