mod common;

use common::{applied_back, at, bookcase, build, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::{ConnectionId, Joint};
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::geometry::{Aabb, Direction, Vec3};
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::part::{Part, PartId};
use joinwright_core::piece::Piece;
use joinwright_core::template::Connector;
use joinwright_core::units::Length;
use joinwright_joinery::{FrameError, JoineryError, compile};
use std::collections::BTreeMap;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn summary(part: &Part) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for feature in &part.features {
        let name = match feature {
            Feature::Hole(hole) => format!("{:?}", hole.kind),
            Feature::Groove(_) => "Groove".to_string(),
        };
        *counts.entry(name).or_insert(0) += 1;
    }
    counts
}

fn expect(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
    pairs
        .iter()
        .map(|&(name, count)| (name.to_string(), count))
        .collect()
}

fn total(piece: &Piece) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for part in &piece.parts {
        for (name, count) in summary(part) {
            *counts.entry(name).or_insert(0) += count;
        }
    }
    counts
}

#[test]
fn reference_bookcase_features_per_part() {
    let piece = compile(&build(&bookcase()), &Catalog::builtin()).unwrap();
    let side = expect(&[
        ("CamBoltFace", 6),
        ("DowelFace", 6),
        ("Groove", 1),
        ("ShelfPin", 4),
    ]);
    let panel = expect(&[
        ("CamBoltEdge", 4),
        ("CamHousing", 4),
        ("DowelEdge", 4),
        ("Groove", 1),
    ]);
    assert_eq!(summary(part(&piece, "A")), side);
    assert_eq!(summary(part(&piece, "B")), side);
    assert_eq!(summary(part(&piece, "C")), panel);
    assert_eq!(summary(part(&piece, "D")), panel);
    assert_eq!(
        summary(part(&piece, "F")),
        expect(&[("CamBoltEdge", 4), ("CamHousing", 4), ("DowelEdge", 4)])
    );
    for label in ["E", "G", "H"] {
        assert!(part(&piece, label).features.is_empty(), "{label}");
    }
}

#[test]
fn spot_checks_on_the_reference_bookcase() {
    let piece = compile(&build(&bookcase()), &Catalog::builtin()).unwrap();
    let holes_of = |label: &str, kind: HoleKind| -> Vec<(Vec3, Direction)> {
        part(&piece, label)
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Hole(hole) if hole.kind == kind => Some((hole.entry, hole.direction)),
                _ => None,
            })
            .collect()
    };
    let pins = [
        at(18, 37, 402),
        at(18, 229, 402),
        at(18, 37, 1490),
        at(18, 229, 1490),
    ];
    assert_eq!(
        holes_of("A", HoleKind::ShelfPin),
        pins.map(|p| (p, Direction::NegX)).to_vec()
    );
    let housings = [
        at(42, 37, 18),
        at(42, 261, 18),
        at(758, 37, 18),
        at(758, 261, 18),
    ];
    assert_eq!(
        holes_of("C", HoleKind::CamHousing),
        housings.map(|p| (p, Direction::NegZ)).to_vec()
    );
    let grooves: Vec<Aabb> = part(&piece, "A")
        .features
        .iter()
        .filter_map(|f| match f {
            Feature::Groove(groove) => Some(groove.region),
            _ => None,
        })
        .collect();
    assert_eq!(
        grooves,
        vec![Aabb::from_corners(at(10, 286, 10), at(18, 290, 1990))]
    );
}

#[test]
fn compiling_twice_gives_the_same_piece() {
    let catalog = Catalog::builtin();
    let once = compile(&build(&bookcase()), &catalog).unwrap();
    assert_eq!(compile(&once, &catalog).unwrap(), once);
}

#[test]
fn confirmat_and_an_applied_back_compile() {
    let mut params = applied_back();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let piece = compile(&build(&params), &Catalog::builtin()).unwrap();
    assert_eq!(
        total(&piece),
        expect(&[
            ("ConfirmatClearance", 12),
            ("ConfirmatPilot", 12),
            ("ScrewClearance", 24),
            ("ScrewPilot", 24),
            ("ShelfPin", 8),
        ])
    );
}

#[test]
fn reports_missing_parts_and_bad_hardware() {
    let catalog = Catalog::builtin();

    let mut piece = build(&bookcase());
    piece.connections[0].guest = PartId(99);
    assert_eq!(
        compile(&piece, &catalog),
        Err(JoineryError::MissingPart {
            connection: ConnectionId(0)
        })
    );

    let mut piece = build(&bookcase());
    piece.connections[0].joint = Joint::CamDowel {
        cam: HardwareId::new("dowel-8x30"),
        dowel: HardwareId::new("dowel-8x30"),
    };
    assert_eq!(
        compile(&piece, &catalog),
        Err(JoineryError::WrongHardwareKind {
            connection: ConnectionId(0),
            id: "dowel-8x30".to_string(),
            expected: "cam_lock"
        })
    );

    let mut piece = build(&bookcase());
    piece.connections[0].joint = Joint::Confirmat {
        screw: HardwareId::new("confirmat-9x90"),
    };
    assert_eq!(
        compile(&piece, &catalog),
        Err(JoineryError::UnknownHardware {
            connection: ConnectionId(0),
            id: "confirmat-9x90".to_string()
        })
    );
}

#[test]
fn reports_parts_that_do_not_meet() {
    let mut piece = build(&bookcase());
    let bottom = piece.parts.iter_mut().find(|p| p.label == "C").unwrap();
    bottom.bounds.min.x = mm(19);
    assert_eq!(
        compile(&piece, &Catalog::builtin()),
        Err(JoineryError::BadFrame {
            connection: ConnectionId(0),
            host: "A".to_string(),
            guest: "C".to_string(),
            problem: FrameError::NotTouching
        })
    );
}

#[test]
fn reports_features_that_leave_their_part() {
    // Thinning side A from its outer face keeps it touching bottom C, so the frame
    // still forms, but its face holes now run past the outer face.
    let mut piece = build(&bookcase());
    piece.parts[0].bounds.min.x = mm(10);
    assert_eq!(
        compile(&piece, &Catalog::builtin()),
        Err(JoineryError::LeavesPart {
            connection: ConnectionId(0),
            label: "A".into()
        })
    );
}

#[test]
fn reports_holes_too_deep_and_screws_too_short() {
    let mut catalog = Catalog::builtin();
    let dowel = catalog
        .hardware
        .iter_mut()
        .find(|h| h.id == HardwareId::new("dowel-8x30"))
        .unwrap();
    if let HardwareKind::Dowel(spec) = &mut dowel.kind {
        spec.face_hole_depth = mm(16);
    }
    assert_eq!(
        compile(&build(&bookcase()), &catalog),
        Err(JoineryError::TooDeep {
            connection: ConnectionId(0),
            label: "A".to_string(),
            depth: mm(16),
            available: mm(18),
            min_behind: mm(4)
        })
    );

    let mut catalog = Catalog::builtin();
    let screw = catalog
        .hardware
        .iter_mut()
        .find(|h| h.id == HardwareId::new("confirmat-7x50"))
        .unwrap();
    if let HardwareKind::Confirmat(spec) = &mut screw.kind {
        spec.screw_length = mm(18);
    }
    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    assert_eq!(
        compile(&build(&params), &catalog),
        Err(JoineryError::ScrewTooShort {
            connection: ConnectionId(0),
            label: "A".to_string()
        })
    );
}
