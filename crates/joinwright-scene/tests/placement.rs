//! Pieces drawn where their placement puts them, and unplaced pieces in a row beside.

mod common;

use common::{assert_all_close, engine_with};
use joinwright_core::piece::{PieceId, Placement};
use joinwright_core::template::Template;
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::{Cut, Group, build, layout};

fn at(x: i64, y: i64, z: i64, rotation: u8) -> Placement {
    Placement {
        x: Length::mm(x),
        y: Length::mm(y),
        z: Length::mm(z),
        rotation,
    }
}

fn place(engine: &mut Engine, piece: u32, placement: Placement) {
    engine
        .apply(Command::PlacePiece {
            piece: PieceId(piece),
            placement: Some(placement),
        })
        .unwrap();
}

/// The lowest and highest corners of every board in a group.
fn extent(group: &Group) -> ([f64; 3], [f64; 3]) {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for solid in &group.solids {
        for i in 0..3 {
            low[i] = low[i].min(solid.block.origin[i]);
            high[i] = high[i].max(solid.block.origin[i] + solid.block.size[i]);
        }
    }
    (low, high)
}

#[test]
fn a_placed_piece_stands_where_it_is_put_and_the_rest_stand_beyond_it() {
    // An 800 wide bookcase, 300 deep and 2000 high, and a 600 wide one.
    let mut engine = engine_with(&[800, 600]);
    place(&mut engine, 0, at(1000, 2000, 50, 0));
    let scene = build(engine.pieces(), engine.catalog());
    let (low, high) = extent(&scene.groups[0]);
    assert_all_close(low, [1000.0, 2000.0, 50.0]);
    assert_all_close(high, [1800.0, 2300.0, 2050.0]);
    // The unplaced one starts 300 to the right of everything placed, on the floor.
    let (low, high) = extent(&scene.groups[1]);
    assert_all_close(low, [2100.0, 0.0, 0.0]);
    assert_all_close(high, [2700.0, 300.0, 2000.0]);
    assert_eq!(
        layout(engine.pieces()),
        vec![at(1000, 2000, 50, 0), at(2100, 0, 0, 0)]
    );
}

#[test]
fn a_quarter_turn_puts_the_front_toward_plus_x() {
    let mut engine = engine_with(&[800]);
    let unturned = build(engine.pieces(), engine.catalog());
    place(&mut engine, 0, at(300, 0, 0, 1));
    let scene = build(engine.pieces(), engine.catalog());
    // 800 wide and 300 deep, turned about its front left corner and moved 300 along
    // x: its back is on x 0, its front on x 300, and it runs from y 0 to 800.
    let (low, high) = extent(&scene.groups[0]);
    assert_all_close(low, [0.0, 0.0, 0.0]);
    assert_all_close(high, [300.0, 800.0, 2000.0]);
    // The left side, 18 thick and 300 deep, now lies along x at the low end of y.
    let side = &scene.groups[0].solids[0];
    assert_eq!(side.label, "Bookcase 1: A side");
    assert_all_close(side.block.origin, [0.0, 0.0, 0.0]);
    assert_all_close(side.block.size, [300.0, 18.0, 2000.0]);
    // Its holes turn with it: a point (x, y) goes to (300 - y, x), and a drill along x
    // now runs along y.
    let before = &unturned.groups[0].solids[0];
    let mut checked = 0;
    for (old, new) in before.cuts.iter().zip(&side.cuts) {
        if let (
            Cut::Cylinder {
                base: b0, axis: a0, ..
            },
            Cut::Cylinder {
                base: b1, axis: a1, ..
            },
        ) = (old, new)
        {
            assert_all_close(*b1, [300.0 - b0[1], b0[0], b0[2]]);
            assert_all_close(*a1, [-a0[1], a0[0], a0[2]]);
            checked += 1;
        }
    }
    assert!(checked > 0, "the side has holes");
}

#[test]
fn a_placed_piece_stays_put_when_another_piece_changes() {
    let mut engine = engine_with(&[800, 600]);
    place(&mut engine, 1, at(5000, 0, 0, 2));
    let before = build(engine.pieces(), engine.catalog());
    engine
        .apply(Command::UpdatePiece {
            piece: PieceId(0),
            template: Template::Carcass(common::bookcase(900)),
        })
        .unwrap();
    let after = build(engine.pieces(), engine.catalog());
    assert_eq!(before.groups[1], after.groups[1]);
    assert_eq!(
        before.groups[1].fingerprint(),
        after.groups[1].fingerprint()
    );
    // Turned half way about its origin at x 5000, it reaches back to x 4400; the
    // unplaced piece starts 300 past x 5000.
    let (low, high) = extent(&after.groups[1]);
    assert_all_close(low, [4400.0, -300.0, 0.0]);
    assert_all_close(high, [5000.0, 0.0, 2000.0]);
    assert_all_close(extent(&after.groups[0]).0, [5300.0, 0.0, 0.0]);
}

#[test]
fn moving_or_turning_a_piece_changes_its_fingerprint() {
    let mut engine = engine_with(&[800, 600]);
    place(&mut engine, 0, at(0, 0, 0, 0));
    let first = build(engine.pieces(), engine.catalog());
    place(&mut engine, 0, at(10, 0, 0, 0));
    let moved = build(engine.pieces(), engine.catalog());
    place(&mut engine, 0, at(10, 0, 0, 1));
    let turned = build(engine.pieces(), engine.catalog());
    let print = |scene: &joinwright_scene::Scene| scene.groups[0].fingerprint();
    assert_ne!(print(&first), print(&moved));
    assert_ne!(print(&moved), print(&turned));
    // The unplaced piece moved along with the end of the placed one, so it is redrawn.
    assert_ne!(first.groups[1].fingerprint(), moved.groups[1].fingerprint());
}
