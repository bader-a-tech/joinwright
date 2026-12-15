//! Whole designs with bases and fronts pass every check.

use joinwright_core::catalog::Catalog;
use joinwright_core::template::Template;
use joinwright_engine::{Command, Engine};
use serde_json::{Value, json};

/// The box of the reference kitchen base unit, with `extra` fields added or replaced.
fn kitchen(extra: Value) -> Value {
    let mut template = json!({
        "template": "carcass",
        "width": "600", "height": "870", "depth": "560",
        "material": "melamine-white-18",
        "top_bottom": "between_sides",
        "back": { "style": "grooved", "material": "hdf-3" },
        "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
        "front_edge_band": "pvc-2",
        "base": { "type": "plinth", "height": "150" }
    });
    for (key, value) in extra.as_object().unwrap() {
        template[key] = value.clone();
    }
    template
}

/// The box of the reference chest of drawers on legs, with `extra` fields.
fn chest(extra: Value) -> Value {
    let mut template = kitchen(json!({
        "width": "800", "height": "900", "depth": "450",
        "back": { "style": "open" },
        "base": { "type": "legs", "leg": "leg-adjustable-100" }
    }));
    for (key, value) in extra.as_object().unwrap() {
        template[key] = value.clone();
    }
    template
}

fn add(engine: &mut Engine, name: &str, template: Value) {
    add_warned(engine, name, template, &[]);
}

/// Like `add`, but the design must draw exactly the warnings `expected`, by code. The
/// engine returns the warnings of the whole project, so only this piece's count.
fn add_warned(engine: &mut Engine, name: &str, template: Value, expected: &[&str]) {
    let template: Template = serde_json::from_value(template).unwrap();
    let applied = engine
        .apply(Command::AddPiece {
            name: name.to_string(),
            template,
            placement: None,
        })
        .unwrap_or_else(|e| panic!("{name} was refused: {e}"));
    let codes: Vec<Value> = applied
        .warnings
        .iter()
        .filter(|w| w.piece == name)
        .map(|w| serde_json::to_value(w.code).unwrap())
        .collect();
    assert_eq!(codes, expected.to_vec(), "{name}: {:?}", applied.warnings);
}

#[test]
fn bases_pass_every_check() {
    let mut engine = Engine::new(Catalog::builtin());
    add(&mut engine, "Kitchen box", kitchen(json!({})));
    add(
        &mut engine,
        "Kitchen box with shelves",
        kitchen(json!({ "fixed_shelves": ["450"], "adjustable_shelves": ["300", "650"] })),
    );
    add(
        &mut engine,
        "Confirmat kitchen box",
        kitchen(json!({
            "connector": { "type": "confirmat", "screw": "confirmat-7x50" },
            "back": { "style": "applied", "material": "hdf-3", "screw": "screw-3.5x16" },
            "base": { "type": "plinth", "height": "74", "setback": "30" }
        })),
    );
    add(&mut engine, "Chest", chest(json!({})));
    add(&mut engine, "Wide chest", chest(json!({ "width": "1200" })));
    add(
        &mut engine,
        "Confirmat chest",
        chest(json!({
            "connector": { "type": "confirmat", "screw": "confirmat-7x50" },
            "back": { "style": "grooved", "material": "hdf-3" }
        })),
    );
    add(
        &mut engine,
        "Chest over sides",
        chest(json!({
            "top_bottom": "over_sides",
            "back": { "style": "applied", "material": "hdf-3", "screw": "screw-3.5x16" }
        })),
    );
}

fn doors(sections: Value) -> Value {
    json!({ "sections": sections })
}

#[test]
fn doors_pass_every_check() {
    let mut engine = Engine::new(Catalog::builtin());
    let left = json!({ "type": "door", "doors": { "hinged": "left" } });
    let right = json!({ "type": "door", "doors": { "hinged": "right" } });
    let pair = json!({ "type": "door", "doors": { "hinged": "pair" } });
    add(
        &mut engine,
        "Kitchen door",
        kitchen(json!({ "fronts": doors(json!([
            { "type": "door", "doors": { "hinged": "left" }, "height": "574" }
        ])) })),
    );
    add(
        &mut engine,
        "Kitchen door with shelves",
        kitchen(json!({
            "fixed_shelves": ["450"],
            "adjustable_shelves": ["300", "600"],
            "fronts": doors(json!([right]))
        })),
    );
    add(
        &mut engine,
        "Wide kitchen pair",
        kitchen(json!({ "width": "800", "fronts": doors(json!([pair])) })),
    );
    add(
        &mut engine,
        "Tall door over a shelf",
        kitchen(json!({
            "height": "1070",
            "fixed_shelves": ["600"],
            "fronts": doors(json!([left]))
        })),
    );
    add(
        &mut engine,
        "Stacked doors",
        kitchen(json!({
            "fixed_shelves": ["450"],
            "fronts": doors(json!([
                { "type": "door", "doors": { "hinged": "left" }, "height": "300" },
                pair
            ]))
        })),
    );
    add_warned(
        &mut engine,
        "Chest with a door",
        chest(json!({
            "connector": { "type": "confirmat", "screw": "confirmat-7x50" },
            "top_bottom": "over_sides",
            "back": { "style": "applied", "material": "hdf-3", "screw": "screw-3.5x16" },
            "fronts": {
                "material": "melamine-white-18",
                "edge_band": "pvc-0.4",
                "sections": [left]
            }
        })),
        &["DOOR_TOO_WIDE"],
    );
    add(
        &mut engine,
        "Wardrobe door",
        json!({
            "template": "carcass",
            "width": "600", "height": "2400", "depth": "600",
            "material": "melamine-white-18",
            "top_bottom": "between_sides",
            "back": { "style": "grooved", "material": "hdf-3" },
            "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
            "front_edge_band": "pvc-2",
            "fixed_shelves": ["1200"],
            "adjustable_shelves": ["1700", "2000"],
            "base": { "type": "plinth", "height": "100" },
            "fronts": doors(json!([left]))
        }),
    );
}

#[test]
fn drawers_pass_every_check() {
    let mut engine = Engine::new(Catalog::builtin());
    let left = json!({ "type": "door", "doors": { "hinged": "left" } });
    let drawer = json!({ "type": "drawer" });
    add(
        &mut engine,
        "Reference kitchen box",
        kitchen(json!({ "fronts": doors(json!([
            left,
            { "type": "drawer", "height": "140" }
        ])) })),
    );
    add(
        &mut engine,
        "Kitchen drawers",
        kitchen(json!({ "width": "800", "fronts": doors(json!([drawer, drawer, drawer])) })),
    );
    add(
        &mut engine,
        "Door under drawers with a shelf",
        kitchen(json!({
            "fixed_shelves": ["350"],
            "fronts": doors(json!([
                { "type": "door", "doors": { "hinged": "pair" }, "height": "400" },
                drawer,
                drawer
            ]))
        })),
    );
    add(
        &mut engine,
        "Reference chest",
        chest(json!({ "fronts": doors(json!([drawer, drawer, drawer, drawer])) })),
    );
    add(
        &mut engine,
        "Even confirmat chest",
        chest(json!({
            "connector": { "type": "confirmat", "screw": "confirmat-7x50" },
            "top_bottom": "over_sides",
            "back": { "style": "applied", "material": "hdf-3", "screw": "screw-3.5x16" },
            "fronts": {
                "split": "even",
                "sections": [drawer, drawer, drawer, { "type": "drawer", "runner": "runner-ball-300" }]
            }
        })),
    );
    add_warned(
        &mut engine,
        "Wide chest",
        chest(json!({ "width": "1200", "fronts": doors(json!([drawer, drawer])) })),
        &["DRAWER_TOO_WIDE", "DRAWER_TOO_WIDE"],
    );
}

#[test]
fn handles_pass_every_check() {
    let mut engine = Engine::new(Catalog::builtin());
    let left = json!({ "type": "door", "doors": { "hinged": "left" } });
    let pair = json!({ "type": "door", "doors": { "hinged": "pair" } });
    let drawer = json!({ "type": "drawer" });
    add(
        &mut engine,
        "Reference kitchen unit",
        kitchen(json!({ "fronts": {
            "handle": "handle-bar-128",
            "sections": [left, { "type": "drawer", "height": "140" }]
        } })),
    );
    add(
        &mut engine,
        "Wall unit",
        kitchen(json!({
            "height": "720", "depth": "330", "base": null,
            "fronts": { "handle": "handle-bar-96", "handle_at": "bottom", "sections": [pair] }
        })),
    );
    add(
        &mut engine,
        "Tall unit",
        kitchen(json!({
            "height": "2100",
            "fronts": { "handle": "handle-bar-160", "sections": [left, drawer, drawer] }
        })),
    );
    add(
        &mut engine,
        "Wide drawers",
        kitchen(json!({
            "width": "900",
            "fronts": {
                "handle": "handle-bar-96",
                "sections": [{ "type": "drawer", "height": "400" }, drawer, drawer]
            }
        })),
    );
    add(
        &mut engine,
        "Chest with handles",
        chest(json!({ "fronts": {
            "handle": "handle-bar-160",
            "sections": [drawer, drawer, drawer, drawer]
        } })),
    );
}

#[test]
fn proportion_warnings_keep_the_design() {
    let mut engine = Engine::new(Catalog::builtin());
    let template: Template = serde_json::from_value(kitchen(json!({
        "width": "1000",
        "fixed_shelves": ["450"],
        "fronts": { "sections": [{ "type": "door", "doors": { "hinged": "left" } }] }
    })))
    .unwrap();
    let applied = engine
        .apply(Command::AddPiece {
            name: "Wide unit".to_string(),
            template,
            placement: None,
        })
        .expect("warnings don't refuse a design");
    let codes: Vec<String> = applied
        .warnings
        .iter()
        .map(|w| {
            serde_json::to_value(w.code)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(codes, vec!["SHELF_SAG", "DOOR_TOO_WIDE"]);
    assert!(applied.added.is_some());
}
