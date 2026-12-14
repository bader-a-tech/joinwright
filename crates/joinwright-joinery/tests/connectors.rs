mod common;

use common::{applied_back, at, bookcase, build, edge_context, entries, holes, kind, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::{CamLockSpec, DowelSpec, HardwareKind};
use joinwright_core::units::Length;
use joinwright_joinery::{JointContext, back_screws, cam_dowel, confirmat, stations};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn cam_and_dowel(catalog: &Catalog) -> (&CamLockSpec, &DowelSpec) {
    let (HardwareKind::CamLock(cam), HardwareKind::Dowel(dowel)) =
        (kind(catalog, "cam-15"), kind(catalog, "dowel-8x30"))
    else {
        panic!("the built-in cam and dowel");
    };
    (cam, dowel)
}

fn along(ctx: &JointContext, catalog: &Catalog) -> Vec<Length> {
    stations(ctx.frame.span.0, ctx.frame.span.1, &catalog.rules).unwrap()
}

#[test]
fn cam_and_dowel_holes_join_the_left_side_and_bottom() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let ctx = edge_context(&piece, "A", "C", &catalog.rules);
    let (cam, dowel) = cam_and_dowel(&catalog);
    let placed = cam_dowel(&ctx, cam, dowel, &along(&ctx, &catalog));

    let bolts = holes(&placed, HoleKind::CamBoltFace);
    assert_eq!(entries(&bolts), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(bolts.iter().all(|h| h.direction == Direction::NegX
        && h.diameter == mm(5)
        && h.depth == mm(11)
        && !h.through));

    let bolt_edges = holes(&placed, HoleKind::CamBoltEdge);
    assert_eq!(entries(&bolt_edges), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(
        bolt_edges
            .iter()
            .all(|h| h.direction == Direction::PosX && h.diameter == mm(8) && h.depth == mm(24))
    );

    let housings = holes(&placed, HoleKind::CamHousing);
    assert_eq!(entries(&housings), vec![at(42, 37, 18), at(42, 261, 18)]);
    assert!(
        housings
            .iter()
            .all(|h| h.direction == Direction::NegZ && h.diameter == mm(15) && h.depth == mm(12))
    );

    let dowel_faces = holes(&placed, HoleKind::DowelFace);
    assert_eq!(entries(&dowel_faces), vec![at(18, 69, 9), at(18, 229, 9)]);
    assert!(
        dowel_faces
            .iter()
            .all(|h| h.direction == Direction::NegX && h.diameter == mm(8) && h.depth == mm(12))
    );

    let dowel_edges = holes(&placed, HoleKind::DowelEdge);
    assert_eq!(entries(&dowel_edges), vec![at(18, 69, 9), at(18, 229, 9)]);
    assert!(
        dowel_edges
            .iter()
            .all(|h| h.direction == Direction::PosX && h.depth == mm(19))
    );

    assert_eq!(placed.len(), 10);
    let (side, bottom) = (part(&piece, "A").id, part(&piece, "C").id);
    for p in &placed {
        let Feature::Hole(hole) = &p.feature else {
            panic!("cam joints only drill")
        };
        let in_host = matches!(hole.kind, HoleKind::CamBoltFace | HoleKind::DowelFace);
        assert_eq!(
            p.part,
            if in_host { side } else { bottom },
            "{:?}",
            hole.kind
        );
    }
}

#[test]
fn housings_sit_on_the_inside_face_set_back_from_the_host() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let (cam, dowel) = cam_and_dowel(&catalog);
    let housings = |host: &str, guest: &str| -> Vec<(Vec3, Direction)> {
        let ctx = edge_context(&piece, host, guest, &catalog.rules);
        let placed = cam_dowel(&ctx, cam, dowel, &along(&ctx, &catalog));
        holes(&placed, HoleKind::CamHousing)
            .iter()
            .map(|h| (h.entry, h.direction))
            .collect()
    };
    assert_eq!(
        housings("B", "C"),
        vec![
            (at(758, 37, 18), Direction::NegZ),
            (at(758, 261, 18), Direction::NegZ)
        ]
    );
    assert_eq!(
        housings("A", "D"),
        vec![
            (at(42, 37, 1982), Direction::PosZ),
            (at(42, 261, 1982), Direction::PosZ)
        ]
    );
    assert_eq!(
        housings("A", "F"),
        vec![
            (at(42, 37, 1000), Direction::PosZ),
            (at(42, 229, 1000), Direction::PosZ)
        ]
    );
}

#[test]
fn confirmat_screws_through_the_side_into_the_bottom() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let ctx = edge_context(&piece, "A", "C", &catalog.rules);
    let HardwareKind::Confirmat(screw) = kind(&catalog, "confirmat-7x50") else {
        panic!("the built-in confirmat")
    };
    let placed = confirmat(&ctx, screw, &along(&ctx, &catalog));

    let clearances = holes(&placed, HoleKind::ConfirmatClearance);
    assert_eq!(entries(&clearances), vec![at(0, 37, 9), at(0, 261, 9)]);
    assert!(clearances.iter().all(|h| h.direction == Direction::PosX
        && h.diameter == mm(7)
        && h.depth == mm(18)
        && h.through));

    let pilots = holes(&placed, HoleKind::ConfirmatPilot);
    assert_eq!(entries(&pilots), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(pilots.iter().all(|h| h.direction == Direction::PosX
        && h.diameter == mm(5)
        && h.depth == mm(34)
        && !h.through));

    assert_eq!(placed.len(), 4);
    assert!(placed.iter().all(|p| {
        let Feature::Hole(hole) = &p.feature else {
            return false;
        };
        let in_host = hole.kind == HoleKind::ConfirmatClearance;
        p.part
            == if in_host {
                part(&piece, "A").id
            } else {
                part(&piece, "C").id
            }
    }));
}

#[test]
fn back_screws_hold_an_applied_back_to_the_frame() {
    let catalog = Catalog::builtin();
    let piece = build(&applied_back());
    let HardwareKind::Screw(screw) = kind(&catalog, "screw-3.5x16") else {
        panic!("the built-in screw")
    };

    let side = edge_context(&piece, "E", "A", &catalog.rules);
    let placed = back_screws(&side, screw, &along(&side, &catalog));
    let heights = [37, 325, 581, 869, 1125, 1413, 1669, 1957];
    let clearances = holes(&placed, HoleKind::ScrewClearance);
    assert_eq!(
        entries(&clearances),
        heights.iter().map(|&z| at(9, 300, z)).collect::<Vec<_>>()
    );
    assert!(clearances.iter().all(|h| h.direction == Direction::NegY
        && h.diameter == Length::tenth_mm(35)
        && h.depth == mm(3)
        && h.through));
    let pilots = holes(&placed, HoleKind::ScrewPilot);
    assert_eq!(
        entries(&pilots),
        heights.iter().map(|&z| at(9, 297, z)).collect::<Vec<_>>()
    );
    assert!(
        pilots
            .iter()
            .all(|h| h.direction == Direction::NegY && h.diameter == mm(2) && h.depth == mm(13))
    );

    let bottom = edge_context(&piece, "E", "C", &catalog.rules);
    let placed = back_screws(&bottom, screw, &along(&bottom, &catalog));
    assert_eq!(
        entries(&holes(&placed, HoleKind::ScrewPilot)),
        vec![
            at(55, 297, 9),
            at(279, 297, 9),
            at(503, 297, 9),
            at(727, 297, 9)
        ]
    );
}
