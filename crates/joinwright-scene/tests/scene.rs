use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::{Cut, OVERCUT, PIECE_GAP_MM, build};

fn bookcase(width: i64) -> CarcassParams {
    CarcassParams {
        width: Length::mm(width),
        height: Length::mm(2000),
        depth: Length::mm(300),
        material: MaterialId::new("melamine-white-18"),
        top_bottom: TopBottomStyle::BetweenSides,
        back: BackStyle::Grooved {
            material: MaterialId::new("hdf-3"),
        },
        connector: Connector::CamDowel {
            cam: HardwareId::new("cam-15"),
            dowel: HardwareId::new("dowel-8x30"),
        },
        front_edge_band: Some(EdgeBandId::new("pvc-2")),
        fixed_shelves: vec![Length::mm(1000)],
        adjustable_shelves: vec![Length::mm(400), Length::mm(1500)],
        shelf_pin: HardwareId::new("shelf-pin-5"),
    }
}

fn engine_with(widths: &[i64]) -> Engine {
    let mut engine = Engine::new(Catalog::builtin());
    for (index, width) in widths.iter().enumerate() {
        engine
            .apply(Command::AddPiece {
                name: format!("Bookcase {}", index + 1),
                template: Template::Carcass(bookcase(*width)),
            })
            .expect("the bookcase is valid");
    }
    engine
}

#[test]
fn every_board_becomes_one_solid_with_a_readable_label() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces());
    assert_eq!(scene.groups.len(), 1);
    let group = &scene.groups[0];
    assert_eq!(group.key, "jw0");
    assert_eq!(group.name, "Bookcase 1");
    assert_eq!(group.solids.len(), engine.pieces()[0].parts.len());
    let side = &group.solids[0];
    assert_eq!(side.key, "jw0_A");
    assert_eq!(side.label, "A side");
    assert_eq!(side.role, Role::Side);
    assert_eq!(side.block.size, [18.0, 300.0, 2000.0]);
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
    let scene = build(engine.pieces());
    for (part, solid) in piece.parts.iter().zip(&scene.groups[0].solids) {
        assert_eq!(part.features.len(), solid.cuts.len(), "part {}", part.label);
    }
    let cylinders: Vec<_> = scene.groups[0]
        .solids
        .iter()
        .flat_map(|s| &s.cuts)
        .filter_map(|c| match c {
            Cut::Cylinder {
                base,
                axis,
                radius,
                height,
            } => Some((*base, *axis, *radius, *height)),
            Cut::Block(_) => None,
        })
        .collect();
    assert!(!cylinders.is_empty());
    for (_, axis, radius, height) in &cylinders {
        let length: f64 = axis.iter().map(|a| a * a).sum();
        assert_eq!(length, 1.0, "the drilling direction is a unit vector");
        assert!(*radius > 0.0 && *height > 0.0);
    }
    // A cam housing is 15 mm across, so radius 7.5, and drilled one overcut deeper.
    assert!(cylinders.iter().any(|(_, _, r, _)| *r == 7.5));
}

#[test]
fn a_groove_reaching_the_board_edge_cuts_past_it() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces());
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

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{actual} is not {expected}"
    );
}

#[test]
fn pieces_stand_side_by_side_with_a_gap() {
    let engine = engine_with(&[800, 600]);
    let scene = build(engine.pieces());
    let lowest_x = |g: &joinwright_scene::Group| {
        g.solids
            .iter()
            .map(|s| s.block.origin[0])
            .fold(f64::INFINITY, f64::min)
    };
    assert_eq!(lowest_x(&scene.groups[0]), 0.0);
    assert_eq!(lowest_x(&scene.groups[1]), 800.0 + PIECE_GAP_MM);
    assert_eq!(scene.groups[1].key, "jw1");
}

#[test]
fn an_empty_design_is_an_empty_scene() {
    let engine = Engine::new(Catalog::builtin());
    assert!(build(engine.pieces()).groups.is_empty());
}
