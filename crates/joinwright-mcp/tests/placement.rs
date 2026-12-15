//! Standing pieces in the room with `place_piece` and `add_carcass`, and reading back
//! where they stand from `get_design`.

mod common;

use common::DOC;
use serde_json::{Value, json};

/// A kitchen base unit 600 wide, 870 high and 560 deep on a plinth, with an 18 mm door
/// in front of its front edge.
fn base_unit() -> Value {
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
            "sections": [{ "type": "door", "doors": { "hinged": "left" } }]
        }
    })
}

fn bounds(min: [&str; 3], max: [&str; 3]) -> Value {
    json!({
        "min": { "x": min[0], "y": min[1], "z": min[2] },
        "max": { "x": max[0], "y": max[1], "z": max[2] }
    })
}

#[tokio::test]
async fn a_piece_stands_where_it_is_placed_and_get_design_says_where() {
    let h = common::start().await;
    h.ok(
        "add_carcass",
        json!({
            "document": DOC, "name": "Base unit 1", "carcass": base_unit(),
            "placement": { "x": 0, "y": 0, "z": 0 }
        }),
    )
    .await;
    h.ok(
        "add_carcass",
        json!({ "document": DOC, "name": "Base unit 2", "carcass": base_unit() }),
    )
    .await;
    let design = h.design().await;
    let first = &design["pieces"][0];
    assert_eq!(
        first["placement"],
        json!({ "x": "0", "y": "0", "z": "0", "rotation": 0 })
    );
    // The door stands 18 in front of the carcass's front edge.
    assert_eq!(
        first["world_bounds"],
        bounds(["0", "-18", "0"], ["600", "560", "870"])
    );
    // The unplaced unit stands in the row, 300 past the placed one.
    let second = &design["pieces"][1];
    assert_eq!(second["placement"], Value::Null);
    assert_eq!(
        second["world_bounds"],
        bounds(["900", "-18", "0"], ["1500", "560", "870"])
    );

    let cut_list = h.ok("get_cut_list", json!({ "document": DOC })).await;
    let hardware = h.ok("get_hardware_list", json!({ "document": DOC })).await;
    let placed = h
        .ok(
            "place_piece",
            json!({ "document": DOC, "piece_id": 1, "x": 600, "y": 0, "z": 0 }),
        )
        .await;
    assert_eq!(placed["changes"], json!([]), "{placed}");
    assert_eq!(placed["warnings"], json!([]), "{placed}");
    assert_eq!(placed["drawn"]["pieces"], 2, "{placed}");
    let design = h.design().await;
    assert_eq!(
        design["pieces"][1]["world_bounds"],
        bounds(["600", "-18", "0"], ["1200", "560", "870"])
    );
    // Moving a piece changes no part, so nothing to cut or buy changes.
    assert_eq!(
        h.ok("get_cut_list", json!({ "document": DOC })).await,
        cut_list
    );
    assert_eq!(
        h.ok("get_hardware_list", json!({ "document": DOC })).await,
        hardware
    );

    // A quarter turn about its front left corner, then 560 along x: its back is on the
    // wall at x 0, and its door, 18 thick, faces +x.
    h.ok(
        "place_piece",
        json!({ "document": DOC, "piece_id": 0, "x": 560, "y": 0, "z": 0, "rotation": 1 }),
    )
    .await;
    let design = h.design().await;
    assert_eq!(
        design["pieces"][0]["world_bounds"],
        bounds(["0", "0", "0"], ["578", "600", "870"])
    );
    // One undo step takes the turn back.
    h.undo().await;
    let design = h.design().await;
    assert_eq!(
        design["pieces"][0]["placement"],
        json!({ "x": "0", "y": "0", "z": "0", "rotation": 0 })
    );

    // Leaving out every coordinate takes the placement away.
    h.ok("place_piece", json!({ "document": DOC, "piece_id": 0 }))
        .await;
    let design = h.design().await;
    assert_eq!(design["pieces"][0]["placement"], Value::Null);
    assert_eq!(
        design["pieces"][0]["world_bounds"],
        bounds(["1500", "-18", "0"], ["2100", "560", "870"])
    );
    h.stop().await;
}

#[tokio::test]
async fn a_bad_placement_is_refused_with_what_to_fix() {
    let h = common::start().await;
    h.ok("add_carcass", common::add("Bookcase")).await;
    let refused = h
        .refused(
            "place_piece",
            json!({ "document": DOC, "piece_id": 4, "x": 0, "y": 0, "z": 0 }),
        )
        .await;
    assert_eq!(refused["code"], "UNKNOWN_PIECE", "{refused}");
    let refused = h
        .refused(
            "place_piece",
            json!({ "document": DOC, "piece_id": 0, "x": 0, "y": 250000, "z": 0 }),
        )
        .await;
    assert_eq!(refused["code"], "BAD_PLACEMENT", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("y is 250000 mm"),
        "{refused}"
    );
    let refused = h
        .refused(
            "place_piece",
            json!({ "document": DOC, "piece_id": 0, "x": 0, "y": 0, "z": 0, "rotation": 5 }),
        )
        .await;
    assert_eq!(refused["code"], "BAD_PLACEMENT", "{refused}");
    let refused = h
        .refused(
            "place_piece",
            json!({ "document": DOC, "piece_id": 0, "x": 100 }),
        )
        .await;
    assert_eq!(refused["code"], "INVALID_ARGUMENTS", "{refused}");
    assert!(
        refused["message"].as_str().unwrap().contains("y, z"),
        "{refused}"
    );
    assert_eq!(h.design().await["pieces"][0]["placement"], Value::Null);
    h.stop().await;
}

#[tokio::test]
async fn the_tools_explain_the_room_s_axes() {
    let h = common::start().await;
    let tools = h.client.list_all_tools().await.unwrap();
    let place = tools.iter().find(|t| t.name == "place_piece").unwrap();
    let description = place.description.as_deref().unwrap();
    for words in [
        "front left bottom corner",
        "+y from the front toward the back",
        "counterclockwise seen from above",
        "one undo step",
    ] {
        assert!(description.contains(words), "{words}: {description}");
    }
    let add = tools.iter().find(|t| t.name == "add_carcass").unwrap();
    let schema = serde_json::to_string(&add.input_schema).unwrap();
    assert!(schema.contains("place_piece"), "{schema}");
    h.stop().await;
}

#[tokio::test]
async fn units_that_overlap_come_back_with_a_warning() {
    let h = common::start().await;
    for (name, x) in [("Base unit 1", 0), ("Base unit 2", 600)] {
        let added = h
            .ok(
                "add_carcass",
                json!({
                    "document": DOC, "name": name, "carcass": base_unit(),
                    "placement": { "x": x, "y": 0, "z": 0 }
                }),
            )
            .await;
        assert_eq!(added["warnings"], json!([]), "touching is fine: {added}");
    }
    let moved = h
        .ok(
            "place_piece",
            json!({ "document": DOC, "piece_id": 1, "x": 550, "y": 0, "z": 0 }),
        )
        .await;
    let warnings = moved["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{moved}");
    assert_eq!(warnings[0]["code"], "PIECES_OVERLAP");
    assert_eq!(warnings[0]["severity"], "warning");
    let message = warnings[0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("Base unit 1 and Base unit 2 overlap in the room by 50 x 578 x 870 mm"),
        "{message}"
    );
    h.stop().await;
}
