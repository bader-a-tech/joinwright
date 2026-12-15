//! Kitchen units and chests through the furniture tools: bases, fronts, handles and
//! the warnings, drawn in the fake FreeCAD.

mod common;

use common::DOC;
use serde_json::{Value, json};

/// The reference kitchen base unit, the way an AI client writes it.
fn kitchen() -> Value {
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

fn counts(list: &Value) -> Vec<(String, u64)> {
    list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["hardware"].as_str().unwrap().to_string(),
                row["quantity"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_kitchen_unit_gets_its_plinth_fronts_drawer_box_and_handles() {
    let h = common::start().await;
    let added = h
        .ok(
            "add_carcass",
            json!({ "document": DOC, "name": "Base unit", "carcass": kitchen() }),
        )
        .await;
    assert_eq!(added["drawn"]["boards"], 13, "{added}");
    assert_eq!(added["drawn"]["fittings"], 2, "{added}");
    assert_eq!(added["warnings"], json!([]), "{added}");

    let design = h.design().await;
    let roles: Vec<(&str, &str)> = design["pieces"][0]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["label"].as_str().unwrap(), p["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        roles,
        vec![
            ("A", "side"),
            ("B", "side"),
            ("C", "bottom"),
            ("D", "top"),
            ("E", "back"),
            ("F", "plinth"),
            ("G", "door"),
            ("H", "drawer_front"),
            ("I", "drawer_side"),
            ("J", "drawer_side"),
            ("K", "drawer_box_front"),
            ("L", "drawer_box_back"),
            ("M", "drawer_bottom"),
        ]
    );

    let list = h.ok("get_hardware_list", json!({ "document": DOC })).await;
    let counts = counts(&list);
    for (hardware, quantity) in [
        ("hinge-110", 2),
        ("runner-ball-500", 2),
        ("handle-bar-128", 2),
    ] {
        assert!(
            counts.contains(&(hardware.to_string(), quantity)),
            "{hardware} x {quantity} in {counts:?}"
        );
    }

    // The handles are drawn beside the boards, in the piece's group.
    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    let handles: Vec<(&str, &str, &str, Option<&str>)> = objects
        .iter()
        .filter(|o| o.name.ends_with("_handle"))
        .map(|o| {
            (
                o.name.as_str(),
                o.label.as_str(),
                o.type_id.as_str(),
                o.parent.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        handles,
        vec![
            (
                "jw0_G_handle",
                "Base unit: G handle",
                "Part::Feature",
                Some("jw0")
            ),
            (
                "jw0_H_handle",
                "Base unit: H handle",
                "Part::Feature",
                Some("jw0")
            ),
        ]
    );
    let volume = h
        .cad(|cad| cad.object(DOC, "jw0_H_handle").unwrap().volume)
        .await
        .unwrap();
    // A 160 mm bar 12 mm square on two 8 mm posts 18 mm long.
    let wanted = 12.0 * 12.0 * 160.0 + 2.0 * 8.0 * 18.0 * 8.0;
    assert!((volume - wanted).abs() < 1e-6, "{volume}");
    h.stop().await;
}

#[tokio::test]
async fn a_chest_stands_on_drawn_legs_and_a_wide_unit_warns() {
    let h = common::start().await;
    let mut chest = kitchen();
    chest["width"] = json!(800);
    chest["height"] = json!(900);
    chest["depth"] = json!(450);
    chest["back"] = json!({ "style": "open" });
    chest["base"] = json!({ "type": "legs", "leg": "leg-adjustable-100" });
    chest["fronts"]["sections"] = json!([
        { "type": "drawer" }, { "type": "drawer" }, { "type": "drawer" }, { "type": "drawer" }
    ]);
    let added = h
        .ok(
            "add_carcass",
            json!({ "document": DOC, "name": "Chest", "carcass": chest }),
        )
        .await;
    assert_eq!(added["drawn"]["fittings"], 8, "{added}");
    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    let legs: Vec<&str> = objects
        .iter()
        .filter(|o| o.label.contains(" leg "))
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(
        legs,
        ["jw0_C_leg1", "jw0_C_leg2", "jw0_C_leg3", "jw0_C_leg4"]
    );
    let list = h.ok("get_hardware_list", json!({ "document": DOC })).await;
    assert!(
        counts(&list).contains(&("leg-adjustable-100".to_string(), 4)),
        "{list}"
    );

    // A single door 797 wide is kept, with a warning.
    let mut wide = kitchen();
    wide["width"] = json!(800);
    wide["fronts"]["sections"] = json!([{ "type": "door", "doors": { "hinged": "left" } }]);
    let added = h
        .ok(
            "add_carcass",
            json!({ "document": DOC, "name": "Wide", "carcass": wide }),
        )
        .await;
    assert_eq!(added["added"], 1);
    let warnings = added["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{added}");
    assert_eq!(warnings[0]["code"], "DOOR_TOO_WIDE");
    assert_eq!(warnings[0]["severity"], "warning");
    h.stop().await;
}

#[tokio::test]
async fn the_server_tells_agents_about_bases_fronts_and_warnings() {
    let h = common::start().await;
    let info = h.client.peer_info().expect("server info");
    let instructions = info.instructions.as_deref().unwrap_or_default();
    for word in ["plinth", "legs", "doors", "drawers", "handle", "warnings"] {
        assert!(instructions.contains(word), "{word}: {instructions}");
    }
    let tools = h.client.list_all_tools().await.unwrap();
    for name in ["add_carcass", "update_carcass"] {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        let description = tool.description.as_deref().unwrap();
        for word in ["base", "fronts", "handle", "warnings"] {
            assert!(description.contains(word), "{name} {word}: {description}");
        }
    }
    // An agent must not mistake the order of the sections.
    let order = "the first section is the lowest front";
    assert!(instructions.contains(order), "{instructions}");
    let add = tools.iter().find(|t| t.name == "add_carcass").unwrap();
    assert!(add.description.as_deref().unwrap().contains(order));
    let schema = serde_json::to_string(&add.input_schema).unwrap();
    assert!(schema.contains(order), "{schema}");
    h.stop().await;
}

#[tokio::test]
async fn every_board_and_fitting_is_labelled_with_its_piece() {
    let h = common::start().await;
    for name in ["Left unit", "Right unit"] {
        h.ok(
            "add_carcass",
            json!({ "document": DOC, "name": name, "carcass": kitchen() }),
        )
        .await;
    }
    let objects = h.cad(|cad| cad.objects(DOC).unwrap()).await;
    let label = |name: &str| {
        objects
            .iter()
            .find(|o| o.name == name)
            .map(|o| o.label.clone())
            .unwrap()
    };
    assert_eq!(label("jw0"), "Left unit");
    assert_eq!(label("jw0_A"), "Left unit: A side");
    assert_eq!(label("jw1_A"), "Right unit: A side");
    assert_eq!(label("jw1_G_handle"), "Right unit: G handle");
    let mut labels: Vec<&str> = objects.iter().map(|o| o.label.as_str()).collect();
    let all = labels.len();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), all, "{labels:?}");
    h.stop().await;
}
