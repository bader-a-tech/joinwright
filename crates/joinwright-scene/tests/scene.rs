mod common;

use common::{assert_all_close, assert_close, engine_with};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, Hole, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::material::MaterialId;
use joinwright_core::part::{Part, PartId, Role};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::units::Length;
use joinwright_engine::Engine;
use joinwright_scene::{Cut, FittingShape, OVERCUT, PIECE_GAP_MM, build};
use std::collections::{BTreeMap, HashSet};

/// An 18 x 300 x 600 side board standing at `x` along X, with the given features.
fn board(x: i64, features: Vec<Feature>) -> Piece {
    Piece {
        id: PieceId(7),
        name: "Test".to_string(),
        parts: vec![Part {
            id: PartId(0),
            label: "A".to_string(),
            role: Role::Side,
            material: MaterialId::new("melamine-white-18"),
            bounds: Aabb::from_corners(Vec3::mm(x, 0, 0), Vec3::mm(x + 18, 300, 600)),
            thickness_axis: Axis::X,
            grain_axis: Some(Axis::Z),
            edge_banding: BTreeMap::new(),
            features,
        }],
        connections: Vec::new(),
        placement: None,
    }
}

/// A hole drilled into a board's inner face at `face_x`, going toward -X.
fn hole(face_x: i64, depth: i64, through: bool) -> Feature {
    Feature::Hole(Hole {
        connection: ConnectionId(0),
        kind: HoleKind::DowelFace,
        entry: Vec3::mm(face_x, 50, 100),
        direction: Direction::NegX,
        diameter: Length::mm(8),
        depth: Length::mm(depth),
        through,
    })
}

fn cylinder(cut: &Cut) -> ([f64; 3], [f64; 3], f64, f64) {
    match cut {
        Cut::Cylinder {
            base,
            axis,
            radius,
            height,
        } => (*base, *axis, *radius, *height),
        Cut::Block(_) => panic!("expected a cylinder, got {cut:?}"),
    }
}

#[test]
fn every_board_becomes_one_solid_with_a_readable_label() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces(), engine.catalog());
    assert_eq!(scene.groups.len(), 1);
    let group = &scene.groups[0];
    assert_eq!(group.key, "jw0");
    assert_eq!(group.name, "Bookcase 1");
    assert_eq!(group.solids.len(), engine.pieces()[0].parts.len());
    let side = &group.solids[0];
    assert_eq!(side.key, "jw0_A");
    assert_eq!(side.label, "Bookcase 1: A side");
    assert_eq!(side.role, Role::Side);
    assert_all_close(side.block.size, [18.0, 300.0, 2000.0]);
    let shelf = group
        .solids
        .iter()
        .find(|s| s.role == Role::AdjustableShelf)
        .unwrap();
    assert!(
        shelf.label.ends_with(" adjustable shelf"),
        "{}",
        shelf.label
    );
}

#[test]
fn holes_become_cylinders_that_start_just_outside_the_face() {
    let engine = engine_with(&[800]);
    let piece = &engine.pieces()[0];
    let scene = build(engine.pieces(), engine.catalog());
    for (part, solid) in piece.parts.iter().zip(&scene.groups[0].solids) {
        assert_eq!(part.features.len(), solid.cuts.len(), "part {}", part.label);
    }
    let cylinders: Vec<_> = scene.groups[0]
        .solids
        .iter()
        .flat_map(|s| &s.cuts)
        .filter(|c| matches!(c, Cut::Cylinder { .. }))
        .map(cylinder)
        .collect();
    assert!(!cylinders.is_empty());
    for (_, axis, radius, height) in &cylinders {
        let length: f64 = axis.iter().map(|a| a * a).sum();
        assert_close(length, 1.0);
        assert!(*radius > 0.0 && *height > 0.0);
    }
    // A cam housing is 15 mm across, so radius 7.5.
    assert!(cylinders.iter().any(|(_, _, r, _)| (*r - 7.5).abs() < 1e-9));
}

#[test]
fn a_blind_hole_starts_one_overcut_outside_and_goes_one_overcut_deeper() {
    let scene = build(&[board(0, vec![hole(18, 10, false)])], &Catalog::builtin());
    let (base, axis, radius, height) = cylinder(&scene.groups[0].solids[0].cuts[0]);
    assert_all_close(base, [18.01, 50.0, 100.0]);
    assert_all_close(axis, [-1.0, 0.0, 0.0]);
    assert_close(radius, 4.0);
    assert_close(height, 10.01);
}

#[test]
fn a_through_hole_overcuts_at_both_faces() {
    let scene = build(&[board(0, vec![hole(18, 18, true)])], &Catalog::builtin());
    let (base, _, _, height) = cylinder(&scene.groups[0].solids[0].cuts[0]);
    assert_close(base[0], 18.01);
    assert_close(height, 18.02);
}

#[test]
fn a_groove_reaching_the_board_edge_cuts_past_it() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces(), engine.catalog());
    let overcut = OVERCUT.um() as f64 / 1000.0;
    let side = &scene.groups[0].solids[0];
    let groove = side
        .cuts
        .iter()
        .find_map(|c| match c {
            Cut::Block(b) => Some(*b),
            Cut::Cylinder { .. } => None,
        })
        .expect("a grooved back puts a groove in the side");
    let low = side.block.origin;
    let high = [
        low[0] + side.block.size[0],
        low[1] + side.block.size[1],
        low[2] + side.block.size[2],
    ];
    let groove_high = [
        groove.origin[0] + groove.size[0],
        groove.origin[1] + groove.size[1],
        groove.origin[2] + groove.size[2],
    ];
    // The left side's groove opens on its inner face, so it pokes out past that face.
    assert_close(groove_high[0], high[0] + overcut);
    // Along the height it is a stopped groove, so its ends stay inside the board.
    assert!(groove.origin[2] > low[2] && groove_high[2] < high[2]);
}

#[test]
fn pieces_stand_side_by_side_with_a_gap() {
    let engine = engine_with(&[800, 600]);
    let scene = build(engine.pieces(), engine.catalog());
    let lowest_x = |g: &joinwright_scene::Group| {
        g.solids
            .iter()
            .map(|s| s.block.origin[0])
            .fold(f64::INFINITY, f64::min)
    };
    assert_close(lowest_x(&scene.groups[0]), 0.0);
    assert_close(lowest_x(&scene.groups[1]), 800.0 + PIECE_GAP_MM);
    assert_eq!(scene.groups[1].key, "jw1");
}

#[test]
fn a_piece_that_starts_away_from_zero_is_moved_to_zero() {
    let scene = build(
        &[board(500, vec![hole(518, 10, false)])],
        &Catalog::builtin(),
    );
    let solid = &scene.groups[0].solids[0];
    assert_close(solid.block.origin[0], 0.0);
    // Its holes move with it.
    let (base, _, _, _) = cylinder(&solid.cuts[0]);
    assert_close(base[0], 18.01);
}

#[test]
fn every_key_in_a_design_is_unique() {
    let engine = engine_with(&[800, 600, 400]);
    let scene = build(engine.pieces(), engine.catalog());
    let mut keys = HashSet::new();
    for group in &scene.groups {
        assert!(keys.insert(group.key.clone()), "{} twice", group.key);
        for solid in &group.solids {
            assert!(keys.insert(solid.key.clone()), "{} twice", solid.key);
        }
    }
}

#[test]
fn an_empty_design_is_an_empty_scene() {
    let engine = Engine::new(Catalog::builtin());
    assert!(build(engine.pieces(), engine.catalog()).groups.is_empty());
}

#[test]
fn the_expected_volume_takes_off_holes_inside_the_board() {
    let full = 18.0 * 300.0 * 600.0;
    let scene = build(
        &[board(0, vec![hole(18, 10, false), hole(18, 18, true)])],
        &Catalog::builtin(),
    );
    let hole_area = std::f64::consts::PI * 4.0 * 4.0;
    // The overcut outside the board removes nothing, so only the depths count.
    assert_close(
        scene.groups[0].solids[0].expected_volume(),
        full - hole_area * 10.0 - hole_area * 18.0,
    );
}

#[test]
fn the_expected_volume_takes_off_grooves_clipped_to_the_board() {
    let groove = Feature::Groove(Groove {
        connection: ConnectionId(0),
        region: Aabb::from_corners(Vec3::mm(10, 280, 0), Vec3::mm(18, 283, 600)),
    });
    let scene = build(&[board(0, vec![groove])], &Catalog::builtin());
    assert_close(
        scene.groups[0].solids[0].expected_volume(),
        18.0 * 300.0 * 600.0 - 8.0 * 3.0 * 600.0,
    );
}

#[test]
fn a_fingerprint_changes_only_when_the_piece_does() {
    let first = {
        let engine = engine_with(&[800, 600]);
        build(engine.pieces(), engine.catalog())
    };
    let again = {
        let engine = engine_with(&[800, 600]);
        build(engine.pieces(), engine.catalog())
    };
    let wider = {
        let engine = engine_with(&[800, 700]);
        build(engine.pieces(), engine.catalog())
    };
    assert_eq!(first.groups[0].fingerprint(), again.groups[0].fingerprint());
    assert_eq!(first.groups[1].fingerprint(), again.groups[1].fingerprint());
    // The first piece is untouched by the second one's change.
    assert_eq!(first.groups[0].fingerprint(), wider.groups[0].fingerprint());
    assert_ne!(first.groups[1].fingerprint(), wider.groups[1].fingerprint());
    let mut renamed = first.groups[0].clone();
    renamed.name.push('!');
    assert_ne!(first.groups[0].fingerprint(), renamed.fingerprint());
    let mut moved_hole = first.groups[0].clone();
    if let Some(Cut::Cylinder { base, .. }) = moved_hole.solids[0]
        .cuts
        .iter_mut()
        .find(|c| matches!(c, Cut::Cylinder { .. }))
    {
        base[1] += 0.001;
    }
    assert_ne!(first.groups[0].fingerprint(), moved_hole.fingerprint());
}

/// The reference kitchen base unit with its handles, or the reference chest on legs.
fn furniture(kitchen: bool) -> Engine {
    use joinwright_core::hardware::HardwareId;
    use joinwright_core::template::{Base, Doors, Fronts, HandleAt, Section, Split, Template};
    let drawer = |height: Option<i64>| Section::Drawer {
        height: height.map(Length::mm),
        runner: None,
    };
    let fronts = |sections| {
        Some(Fronts {
            material: None,
            edge_band: None,
            handle: Some(HardwareId::new("handle-bar-128")),
            handle_at: HandleAt::Top,
            split: Split::Graduated,
            hinge: None,
            sections,
        })
    };
    let params = if kitchen {
        joinwright_core::template::CarcassParams {
            width: Length::mm(600),
            height: Length::mm(870),
            depth: Length::mm(560),
            fixed_shelves: vec![],
            adjustable_shelves: vec![],
            base: Some(Base::Plinth {
                height: Length::mm(150),
                setback: None,
            }),
            fronts: fronts(vec![
                Section::Door {
                    doors: Doors::Left,
                    height: None,
                },
                drawer(Some(140)),
            ]),
            ..common::bookcase(600)
        }
    } else {
        joinwright_core::template::CarcassParams {
            width: Length::mm(800),
            height: Length::mm(900),
            depth: Length::mm(450),
            back: joinwright_core::template::BackStyle::Open,
            fixed_shelves: vec![],
            adjustable_shelves: vec![],
            base: Some(Base::Legs {
                leg: HardwareId::new("leg-adjustable-100"),
            }),
            fronts: fronts(vec![drawer(None), drawer(None), drawer(None), drawer(None)]),
            ..common::bookcase(800)
        }
    };
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(joinwright_engine::Command::AddPiece {
            name: "Unit".to_string(),
            template: Template::Carcass(params),
            placement: None,
        })
        .expect("the reference furniture is valid");
    engine
}

const DARK_GREY: (f32, f32, f32) = (0.25, 0.25, 0.27);

#[test]
fn handles_are_bars_standing_in_front_of_their_fronts() {
    let engine = furniture(true);
    let scene = build(engine.pieces(), engine.catalog());
    let group = &scene.groups[0];
    let fittings: Vec<(&str, &str, (f32, f32, f32))> = group
        .fittings
        .iter()
        .map(|f| (f.key.as_str(), f.label.as_str(), f.color))
        .collect();
    assert_eq!(
        fittings,
        vec![
            ("jw0_G_handle", "Unit: G handle", DARK_GREY),
            ("jw0_H_handle", "Unit: H handle", DARK_GREY)
        ]
    );
    // The door's bar stands up 16 past its holes at 547.5 and 675.5, 30 in front of
    // the door's face at -18; the drawer's lies across, past its holes at 236 and 364.
    // An 8 mm post at each hole holds the bar off the face.
    let blocks: Vec<Vec<([f64; 3], [f64; 3])>> = group
        .fittings
        .iter()
        .map(|f| {
            f.shapes
                .iter()
                .map(|shape| match shape {
                    FittingShape::Block(block) => (block.origin, block.size),
                    FittingShape::Cylinder { .. } => panic!("a handle is blocks: {f:?}"),
                })
                .collect()
        })
        .collect();
    let post = [8.0, 18.0, 8.0];
    assert_eq!(
        blocks,
        vec![
            vec![
                ([542.5, -48.0, 531.5], [12.0, 12.0, 160.0]),
                ([544.5, -36.0, 543.5], post),
                ([544.5, -36.0, 671.5], post),
            ],
            vec![
                ([220.0, -48.0, 792.5], [160.0, 12.0, 12.0]),
                ([232.0, -36.0, 794.5], post),
                ([360.0, -36.0, 794.5], post),
            ],
        ]
    );
    assert_close(
        group.fittings[0].volume(),
        12.0 * 12.0 * 160.0 + 2.0 * 8.0 * 18.0 * 8.0,
    );

    // Door and drawer fronts, drawer boxes, plinth and back each get their color.
    let color = |label: &str| {
        group
            .solids
            .iter()
            .find(|s| s.label.starts_with(&format!("Unit: {label} ")))
            .unwrap()
            .color
    };
    assert_eq!(color("G"), (0.97, 0.96, 0.93));
    assert_eq!(color("H"), (0.97, 0.96, 0.93));
    assert_eq!(color("I"), (0.85, 0.83, 0.80));
    assert_eq!(color("L"), (0.85, 0.83, 0.80));
    assert_eq!(color("M"), (0.78, 0.72, 0.62));
    assert_eq!(color("F"), (0.55, 0.53, 0.50));
}

#[test]
fn legs_are_cylinders_under_their_screws() {
    let engine = furniture(false);
    let scene = build(engine.pieces(), engine.catalog());
    let group = &scene.groups[0];
    let legs: Vec<(&str, &str, [f64; 3], f64, f64)> = group
        .fittings
        .iter()
        .filter(|f| f.label.contains("leg"))
        .map(|f| match f.shapes[..] {
            [
                FittingShape::Cylinder {
                    base,
                    axis,
                    radius,
                    height,
                },
            ] => {
                assert_eq!(axis, [0.0, 0.0, 1.0]);
                assert_eq!(f.color, DARK_GREY);
                (f.key.as_str(), f.label.as_str(), base, radius, height)
            }
            _ => panic!("a leg is one cylinder: {f:?}"),
        })
        .collect();
    assert_eq!(
        legs,
        vec![
            (
                "jw0_C_leg1",
                "Unit: C leg 1",
                [78.0, 60.0, 0.0],
                15.0,
                100.0
            ),
            (
                "jw0_C_leg2",
                "Unit: C leg 2",
                [722.0, 60.0, 0.0],
                15.0,
                100.0
            ),
            (
                "jw0_C_leg3",
                "Unit: C leg 3",
                [78.0, 390.0, 0.0],
                15.0,
                100.0
            ),
            (
                "jw0_C_leg4",
                "Unit: C leg 4",
                [722.0, 390.0, 0.0],
                15.0,
                100.0
            ),
        ]
    );
    // And a handle on each of the four drawers.
    assert_eq!(group.fittings.len(), 8);
}

#[test]
fn a_fingerprint_changes_with_the_fittings() {
    let engine = furniture(true);
    let scene = build(engine.pieces(), engine.catalog());
    let mut moved = scene.groups[0].clone();
    if let FittingShape::Block(block) = &mut moved.fittings[0].shapes[0] {
        block.origin[2] += 1.0;
    }
    assert_ne!(moved.fingerprint(), scene.groups[0].fingerprint());
    let mut fewer = scene.groups[0].clone();
    fewer.fittings.pop();
    assert_ne!(fewer.fingerprint(), scene.groups[0].fingerprint());
}
