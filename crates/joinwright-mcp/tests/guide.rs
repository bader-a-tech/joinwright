//! The design guide resource and the prompt that starts a design session with it.

mod common;

use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
use serde_json::json;

const GUIDE: &str = "joinwright://design-guide";

#[tokio::test]
async fn the_design_guide_is_a_resource_with_the_sizes_and_the_room() {
    let h = common::start().await;
    let resources = h.client.list_all_resources().await.unwrap();
    let guide = resources
        .iter()
        .find(|resource| resource.uri == GUIDE)
        .expect("the guide is listed");
    assert_eq!(guide.mime_type.as_deref(), Some("text/markdown"));
    assert!(resources.iter().any(|r| r.uri == "joinwright://catalog"));

    let read = h
        .client
        .read_resource(ReadResourceRequestParams::new(GUIDE))
        .await
        .unwrap();
    let body = serde_json::to_value(&read).unwrap();
    let text = body["contents"][0]["text"].as_str().unwrap();
    for words in [
        "560 to 580",
        "100 to 150 mm plinth",
        "38 mm",
        "20 to 30 mm",
        "300 to 350 deep",
        "500 to 600 mm above the worktop",
        "580 to 650",
        "1700 to 1800",
        "280 to 350",
        "250 to 350 mm between shelves",
        "720 to 760",
        "600 to 800 deep",
        "no wider than 600",
        "graduated",
        "place_piece",
        "rotation",
        "front left bottom corner",
        "counterclockwise seen from above",
        "create_shape",
        "PIECES_OVERLAP",
        "world_bounds",
        "You decide",
    ] {
        assert!(text.contains(words), "the guide should say {words:?}");
    }
    // Written plainly: no long dashes anywhere.
    assert!(
        !text.contains('\u{2013}') && !text.contains('\u{2014}'),
        "the guide has a long dash"
    );
    h.stop().await;
}

#[tokio::test]
async fn the_design_furniture_prompt_starts_with_the_guide() {
    let h = common::start().await;
    let prompts = h.client.list_all_prompts().await.unwrap();
    let prompt = prompts
        .iter()
        .find(|prompt| prompt.name == "design_furniture")
        .expect("the prompt is listed");
    assert!(
        prompt
            .description
            .as_deref()
            .unwrap_or_default()
            .contains("design guide")
    );
    let arguments = json!({ "request": "a kitchen along a 3 m wall" });
    let got = h
        .client
        .get_prompt(
            GetPromptRequestParams::new("design_furniture")
                .with_arguments(arguments.as_object().unwrap().clone()),
        )
        .await
        .unwrap();
    let body = serde_json::to_string(&got).unwrap();
    assert!(body.contains("a kitchen along a 3 m wall"), "{body}");
    assert!(body.contains(GUIDE), "{body}");
    assert!(
        body.contains("560 to 580"),
        "the guide comes with it: {body}"
    );
    // The request is optional.
    h.client
        .get_prompt(GetPromptRequestParams::new("design_furniture"))
        .await
        .unwrap();
    // An unknown prompt is an error, not an empty one.
    assert!(
        h.client
            .get_prompt(GetPromptRequestParams::new("design_spaceship"))
            .await
            .is_err()
    );
    h.stop().await;
}

#[tokio::test]
async fn the_instructions_point_at_the_guide_and_place_piece() {
    let h = common::start().await;
    let info = h.client.peer_info().expect("server info");
    let instructions = info.instructions.as_deref().unwrap_or_default();
    for words in [GUIDE, "design_furniture", "place_piece", "PIECES_OVERLAP"] {
        assert!(instructions.contains(words), "{words}: {instructions}");
    }
    h.stop().await;
}

mod l_kitchen {
    //! The guide's L kitchen, built through the engine: it must stand exactly where the
    //! guide says, overlap nothing, and leave every door room to open.

    use joinwright_check::Issue;
    use joinwright_core::catalog::Catalog;
    use joinwright_core::geometry::{Aabb, Axis, Vec3};
    use joinwright_core::part::Role;
    use joinwright_core::piece::{Piece, Placement};
    use joinwright_core::template::Template;
    use joinwright_core::units::Length;
    use joinwright_engine::{Command, Engine};
    use serde_json::{Value, json};

    const GUIDE: &str = include_str!("../src/design-guide.md");

    fn base_unit(width: i64, sections: Value) -> Template {
        serde_json::from_value(json!({
            "template": "carcass",
            "width": width, "height": 870, "depth": 560,
            "material": "melamine-white-18",
            "top_bottom": "between_sides",
            "back": { "style": "grooved", "material": "hdf-3" },
            "connector": { "type": "cam_dowel", "cam": "cam-15", "dowel": "dowel-8x30" },
            "front_edge_band": "pvc-2",
            "base": { "type": "plinth", "height": 150 },
            "fronts": { "handle": "handle-bar-128", "sections": sections }
        }))
        .unwrap()
    }

    fn at(x: i64, y: i64, rotation: u8) -> Option<Placement> {
        Some(Placement {
            x: Length::mm(x),
            y: Length::mm(y),
            z: Length::ZERO,
            rotation,
        })
    }

    fn mm(x: i64, y: i64, z: i64) -> Vec3 {
        Vec3::mm(x, y, z)
    }

    /// The kitchen with its left unit at `left`, and the design's warnings.
    fn build(left: Option<Placement>) -> (Engine, Vec<Issue>) {
        let mut engine = Engine::new(Catalog::builtin());
        let pieces = [
            (
                "Left unit",
                base_unit(
                    600,
                    json!([
                        { "type": "door", "doors": { "hinged": "left" } },
                        { "type": "drawer", "height": 140 }
                    ]),
                ),
                left,
            ),
            (
                "Sink unit",
                base_unit(
                    800,
                    json!([{ "type": "door", "doors": { "hinged": "pair" } }]),
                ),
                at(628, -560, 0),
            ),
            (
                "Drawer unit",
                base_unit(
                    600,
                    json!([{ "type": "drawer" }, { "type": "drawer" }, { "type": "drawer" }]),
                ),
                at(1428, -560, 0),
            ),
        ];
        let mut warnings = Vec::new();
        for (name, template, placement) in pieces {
            warnings = engine
                .apply(Command::AddPiece {
                    name: name.to_string(),
                    template,
                    placement,
                })
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .warnings;
        }
        (engine, warnings)
    }

    /// Doors and drawer fronts whose swing, the box in front of them as deep as they are
    /// wide, runs into another piece's boards, as (front's piece, front, other piece).
    fn blocked(pieces: &[Piece]) -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        for piece in pieces {
            let place = piece.placement.unwrap_or_default();
            for front in piece
                .parts
                .iter()
                .filter(|part| matches!(part.role, Role::Door | Role::DrawerFront))
            {
                let b = front.bounds;
                let reach = b.extent(Axis::X);
                let swing = place.aabb(&Aabb::from_corners(
                    b.min.with(Axis::Y, b.min.y - reach),
                    b.max.with(Axis::Y, b.min.y),
                ));
                for other in pieces.iter().filter(|other| other.id != piece.id) {
                    let there = other.placement.unwrap_or_default();
                    if other
                        .parts
                        .iter()
                        .any(|part| there.aabb(&part.bounds).overlaps(&swing))
                    {
                        found.push((piece.name.clone(), front.label.clone(), other.name.clone()));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn the_guide_s_l_kitchen_stands_clear_and_every_door_can_open() {
        for row in [
            "x 560, y -1228, z 0, rotation 1",
            "x 628, y -560, z 0",
            "x 1428, y -560, z 0",
            "box 600 long, 1228 wide, 38 high | position x 0, y -1228, z 870",
            "box 1428 long, 600 wide, 38 high | position x 600, y -600, z 870",
        ] {
            assert!(GUIDE.contains(row), "the guide should give {row:?}");
        }
        let (engine, warnings) = build(at(560, -1228, 1));
        assert_eq!(warnings, vec![], "no PIECES_OVERLAP and nothing else");
        let bounds: Vec<Aabb> = engine
            .pieces()
            .iter()
            .map(|piece| piece.world_bounds().unwrap())
            .collect();
        assert_eq!(
            bounds,
            vec![
                Aabb::from_corners(mm(0, -1228, 0), mm(578, -628, 870)),
                Aabb::from_corners(mm(628, -578, 0), mm(1428, 0, 870)),
                Aabb::from_corners(mm(1428, -578, 0), mm(2028, 0, 870)),
            ]
        );
        assert_eq!(blocked(engine.pieces()), vec![]);
        // The worktops cover every unit, meet at x 600 and sit on the units' tops.
        let worktops = [
            Aabb::from_corners(mm(0, -1228, 870), mm(600, 0, 908)),
            Aabb::from_corners(mm(600, -600, 870), mm(2028, 0, 908)),
        ];
        assert!(!worktops[0].overlaps(&worktops[1]));
        for unit in &bounds {
            let under = worktops.iter().any(|top| {
                top.min.x <= unit.min.x
                    && unit.max.x <= top.max.x
                    && top.min.y <= unit.min.y
                    && unit.max.y <= top.max.y
                    && top.min.z == unit.max.z
            });
            assert!(under, "{unit:?} has no worktop over it");
        }
    }

    #[test]
    fn a_unit_turned_into_the_corner_square_cannot_open_its_door() {
        // The layout the guide used to give: the left unit in the corner square, its
        // door 50 mm from the sink unit's side.
        let (engine, _) = build(at(560, -600, 1));
        let blocked = blocked(engine.pieces());
        assert!(
            blocked
                .iter()
                .any(|(piece, _, other)| piece == "Left unit" && other == "Sink unit"),
            "{blocked:?}"
        );
    }
}
