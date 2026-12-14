mod common;

use common::{at, bookcase, build, center, entries, facing_context, holes, kind, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Direction};
use joinwright_core::hardware::{HardwareKind, ShelfPinSpec};
use joinwright_core::units::Length;
use joinwright_joinery::{Placed, TooShort, back_groove, shelf_pins};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn region(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
    Aabb::from_corners(at(min.0, min.1, min.2), at(max.0, max.1, max.2))
}

fn pin(catalog: &Catalog) -> &ShelfPinSpec {
    let HardwareKind::ShelfPin(pin) = kind(catalog, "shelf-pin-5") else {
        panic!("the built-in shelf pin")
    };
    pin
}

#[test]
fn a_grooved_back_gets_a_groove_in_every_frame_part() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let back = part(&piece, "E");
    let groove = |host: &str| {
        back_groove(
            ConnectionId(4),
            part(&piece, host),
            back,
            &catalog.rules,
            center(&piece),
        )
    };
    assert_eq!(
        groove("A"),
        Some(Placed {
            part: part(&piece, "A").id,
            feature: Feature::Groove(Groove {
                connection: ConnectionId(4),
                region: region((10, 286, 10), (18, 290, 1990)),
            }),
        })
    );
    let region_of = |host: &str| match groove(host) {
        Some(Placed {
            feature: Feature::Groove(g),
            ..
        }) => g.region,
        other => panic!("expected a groove in {host}, got {other:?}"),
    };
    assert_eq!(region_of("B"), region((782, 286, 10), (790, 290, 1990)));
    assert_eq!(region_of("C"), region((18, 286, 10), (782, 290, 18)));
    assert_eq!(region_of("D"), region((18, 286, 1982), (782, 290, 1990)));
}

#[test]
fn every_groove_is_eight_deep_and_four_wide() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    for host in ["A", "B", "C", "D"] {
        let host = part(&piece, host);
        let placed = back_groove(
            ConnectionId(4),
            host,
            part(&piece, "E"),
            &catalog.rules,
            center(&piece),
        )
        .unwrap();
        let Feature::Groove(groove) = placed.feature else {
            panic!("a groove")
        };
        assert_eq!(
            groove.region.extent(host.thickness_axis),
            mm(8),
            "{}",
            host.label
        );
        assert_eq!(groove.region.extent(Axis::Y), mm(4), "{}", host.label);
    }
}

#[test]
fn no_groove_where_the_back_does_not_reach() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let shelf = part(&piece, "F");
    assert_eq!(
        back_groove(
            ConnectionId(4),
            shelf,
            part(&piece, "E"),
            &catalog.rules,
            center(&piece)
        ),
        None
    );
}

#[test]
fn shelf_pins_hold_each_adjustable_shelf() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());

    let left = facing_context(&piece, "A", "G", &catalog.rules);
    let placed = shelf_pins(&left, pin(&catalog)).unwrap();
    let pins = holes(&placed, HoleKind::ShelfPin);
    assert_eq!(entries(&pins), vec![at(18, 37, 402), at(18, 229, 402)]);
    assert!(
        pins.iter()
            .all(|h| h.direction == Direction::NegX && h.diameter == mm(5) && h.depth == mm(10))
    );
    assert!(placed.iter().all(|p| p.part == part(&piece, "A").id));

    let right = facing_context(&piece, "B", "H", &catalog.rules);
    let pins = holes(
        &shelf_pins(&right, pin(&catalog)).unwrap(),
        HoleKind::ShelfPin,
    );
    assert_eq!(entries(&pins), vec![at(782, 37, 1490), at(782, 229, 1490)]);
    assert!(pins.iter().all(|h| h.direction == Direction::PosX));
}

#[test]
fn shallow_shelves_get_one_column_and_too_shallow_ones_fail() {
    let catalog = Catalog::builtin();
    for (depth, expected) in [
        (100, Ok(vec![at(18, 37, 402)])),
        (
            73,
            Err(TooShort {
                length: mm(73),
                min: mm(74),
            }),
        ),
    ] {
        let mut piece = build(&bookcase());
        let shelf = piece.parts.iter_mut().find(|p| p.label == "G").unwrap();
        shelf.bounds.max.y = mm(depth);
        let ctx = facing_context(&piece, "A", "G", &catalog.rules);
        let found = shelf_pins(&ctx, pin(&catalog))
            .map(|placed| entries(&holes(&placed, HoleKind::ShelfPin)));
        assert_eq!(found, expected, "shelf {depth} deep");
    }
}
