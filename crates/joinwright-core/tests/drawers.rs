use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, Base, CarcassParams, Connector, Doors, Fronts, HandleAt, Section, Split, Template,
    TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn tenth(value: i64) -> Length {
    Length::tenth_mm(value)
}

fn at(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::new(tenth(x), tenth(y), tenth(z))
}

fn bx(min: Vec3, max: Vec3) -> Aabb {
    Aabb::from_corners(min, max)
}

fn drawer(height: Option<Length>) -> Section {
    Section::Drawer {
        height,
        runner: None,
    }
}

fn left_door() -> Section {
    Section::Door {
        doors: Doors::Left,
        height: None,
    }
}

/// The reference kitchen base unit, without handles: a door with a 140 mm drawer above.
fn kitchen(sections: Vec<Section>) -> CarcassParams {
    CarcassParams {
        width: mm(600),
        height: mm(870),
        depth: mm(560),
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
        fixed_shelves: vec![],
        adjustable_shelves: vec![],
        shelf_pin: HardwareId::new("shelf-pin-5"),
        base: Some(Base::Plinth {
            height: mm(150),
            setback: None,
        }),
        fronts: Some(Fronts {
            material: None,
            edge_band: None,
            handle: None,
            handle_at: HandleAt::Top,
            split: Split::Graduated,
            hinge: None,
            sections,
        }),
    }
}

fn reference() -> CarcassParams {
    kitchen(vec![left_door(), drawer(Some(mm(140)))])
}

/// The reference chest: four graduated drawers on legs.
fn chest() -> CarcassParams {
    CarcassParams {
        width: mm(800),
        height: mm(900),
        depth: mm(450),
        back: BackStyle::Open,
        base: Some(Base::Legs {
            leg: HardwareId::new("leg-adjustable-100"),
        }),
        ..kitchen(vec![drawer(None), drawer(None), drawer(None), drawer(None)])
    }
}

fn build(params: &CarcassParams) -> Result<Piece, TemplateError> {
    Template::Carcass(params.clone()).build(PieceId(0), "Unit", &Catalog::builtin())
}

fn joints(piece: &Piece) -> Vec<(String, String, Joint)> {
    piece
        .connections
        .iter()
        .map(|c| {
            (
                piece.part(c.host).unwrap().label.clone(),
                piece.part(c.guest).unwrap().label.clone(),
                c.joint.clone(),
            )
        })
        .collect()
}

#[test]
fn a_drawer_gets_a_front_and_a_box_on_the_longest_runner_that_fits() {
    let piece = build(&reference()).unwrap();
    let parts: Vec<(&str, Role, &str, Aabb)> = piece.parts[6..]
        .iter()
        .map(|p| (p.label.as_str(), p.role, p.material.0.as_str(), p.bounds))
        .collect();
    let box_ = "melamine-white-16";
    assert_eq!(
        parts,
        vec![
            (
                "G",
                Role::Door,
                "melamine-white-18",
                bx(at(15, -180, 1515), at(5985, 0, 7255))
            ),
            (
                "H",
                Role::DrawerFront,
                "melamine-white-18",
                bx(at(15, -180, 7285), at(5985, 0, 8685))
            ),
            (
                "I",
                Role::DrawerSide,
                box_,
                bx(at(305, 0, 7335), at(465, 5000, 8385))
            ),
            (
                "J",
                Role::DrawerSide,
                box_,
                bx(at(5535, 0, 7335), at(5695, 5000, 8385))
            ),
            (
                "K",
                Role::DrawerBoxFront,
                box_,
                bx(at(465, 0, 7335), at(5535, 160, 8385))
            ),
            (
                "L",
                Role::DrawerBoxBack,
                box_,
                bx(at(465, 4840, 7335), at(5535, 5000, 8385))
            ),
            (
                "M",
                Role::DrawerBottom,
                "hdf-3",
                bx(at(395, 90, 7435), at(5605, 4910, 7465))
            ),
        ]
    );
    let front = piece.part_by_label("H").unwrap();
    assert_eq!(front.edge_banding.len(), 4);
    for label in ["I", "J", "K", "L", "M"] {
        let part = piece.part_by_label(label).unwrap();
        assert!(part.edge_banding.is_empty(), "{label} is banded");
    }
    assert_eq!(piece.part_by_label("M").unwrap().thickness_axis, Axis::Z);

    let runner = Joint::Runner {
        runner: HardwareId::new("runner-ball-500"),
    };
    let confirmat = Joint::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let s = |a: &str, b: &str, j: &Joint| (a.to_string(), b.to_string(), j.clone());
    let drawer_joints: Vec<_> = joints(&piece)
        .into_iter()
        .filter(|(_, guest, _)| ["H", "I", "J", "K", "L", "M"].contains(&guest.as_str()))
        .collect();
    assert_eq!(
        drawer_joints,
        vec![
            s("A", "I", &runner),
            s("B", "J", &runner),
            s("I", "K", &confirmat),
            s("I", "L", &confirmat),
            s("J", "K", &confirmat),
            s("J", "L", &confirmat),
            s("I", "M", &Joint::BackGroove),
            s("J", "M", &Joint::BackGroove),
            s("K", "M", &Joint::BackGroove),
            s("L", "M", &Joint::BackGroove),
            s(
                "K",
                "H",
                &Joint::FrontScrews {
                    screw: HardwareId::new("screw-3.5x25")
                }
            ),
        ]
    );
}

#[test]
fn a_named_runner_is_used_if_it_fits() {
    let mut params = reference();
    params.fronts.as_mut().unwrap().sections[1] = Section::Drawer {
        height: Some(mm(140)),
        runner: Some(HardwareId::new("runner-ball-300")),
    };
    let piece = build(&params).unwrap();
    assert_eq!(piece.part_by_label("I").unwrap().bounds.max.y, mm(300));

    // The shelf depth of 500 less the 10 mm groove setback, 3 mm back and 1 mm extra
    // leaves 486, and the rear clearance leaves 476 for the runner.
    params.depth = mm(500);
    params.fronts.as_mut().unwrap().sections[1] = Section::Drawer {
        height: Some(mm(140)),
        runner: Some(HardwareId::new("runner-ball-500")),
    };
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::RunnerTooLong {
            runner: "runner-ball-500".to_string(),
            length: mm(500),
            max: mm(476),
        }
    );
    assert!(error.to_string().contains("476"), "{error}");

    params.fronts.as_mut().unwrap().sections[1] = Section::Drawer {
        height: Some(mm(140)),
        runner: Some(HardwareId::new("hinge-110")),
    };
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::WrongHardwareKind {
            id: "hinge-110".to_string(),
            expected: "runner",
        }
    );

    let mut params = reference();
    params.depth = mm(300);
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::NoRunnerFits {
            max: mm(276),
            shortest: mm(300),
        }
    );
    assert!(error.to_string().contains("276"), "{error}");
}

#[test]
fn a_drawer_box_needs_height_room_and_width() {
    // A 100 mm front leaves a box of 100 - 5 - 30 = 65, too low for its connectors.
    let params = kitchen(vec![left_door(), drawer(Some(mm(100)))]);
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::DrawerBoxTooLow {
            index: 1,
            height: mm(65),
            min: mm(74),
        }
    );
    assert!(error.to_string().contains("74"), "{error}");

    let mut params = reference();
    params.fixed_shelves = vec![mm(760)];
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::ShelfInDrawer {
            index: 1,
            shelf: mm(760),
            low: tenth(7335),
            high: tenth(8385),
            clearance: mm(5),
        }
    );
    let mut params = reference();
    params.adjustable_shelves = vec![mm(780)];
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::ShelfInDrawer {
            index: 1,
            shelf: tenth(7785),
            low: tenth(7335),
            high: tenth(8385),
            clearance: mm(5),
        }
    );
    // A shelf just under the box is fine.
    let mut params = reference();
    params.fixed_shelves = vec![mm(600)];
    assert!(build(&params).is_ok());

    // A shelf must stay the box's 5 mm bottom clearance away from it. The box starts
    // at 733.5, so an 18 mm shelf may come up to 710.5 and no further.
    for (shelf, refused) in [(7155, true), (7110, true), (7105, false)] {
        let mut params = reference();
        params.fixed_shelves = vec![tenth(shelf)];
        let result = build(&params);
        assert_eq!(result.is_err(), refused, "shelf at {shelf}: {result:?}");
        if let Err(error) = result {
            assert!(
                matches!(error, TemplateError::ShelfInDrawer { .. }),
                "{error}"
            );
            assert!(error.to_string().contains("5 mm"), "{error}");
        }
    }

    // The box front must take two front screws 50 in from its ends, a pitch apart:
    // 132 mm. A 224 wide carcass leaves 224 - 36 - 25 - 32 = 131.
    let mut params = kitchen(vec![drawer(None)]);
    params.width = mm(224);
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::DrawerTooNarrow {
            index: 0,
            width: mm(221),
            min: mm(222),
        }
    );
    assert!(error.to_string().contains("222"), "{error}");
    params.width = mm(225);
    assert!(build(&params).is_ok());
}

#[test]
fn the_chest_gets_four_boxes_on_shorter_runners() {
    let piece = build(&chest()).unwrap();
    assert_eq!(piece.parts.len(), 4 + 4 * 6);
    let boxes: Vec<(Length, Length)> = piece
        .parts
        .iter()
        .filter(|p| p.role == Role::DrawerSide && p.bounds.min.x == tenth(305))
        .map(|p| (p.bounds.min.z, p.bounds.max.z))
        .collect();
    assert_eq!(
        boxes,
        vec![
            (mm(123), tenth(3255)),
            (tenth(3635), tenth(5395)),
            (tenth(5775), tenth(7185)),
            (tenth(7565), tenth(8685))
        ]
    );
    let labels: Vec<(&str, Role)> = piece.parts[4..11]
        .iter()
        .map(|p| (p.label.as_str(), p.role))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("E", Role::DrawerFront),
            ("F", Role::DrawerSide),
            ("G", Role::DrawerSide),
            ("H", Role::DrawerBoxFront),
            ("I", Role::DrawerBoxBack),
            ("J", Role::DrawerBottom),
            ("K", Role::DrawerFront)
        ]
    );
    let runners = piece
        .connections
        .iter()
        .filter(|c| {
            c.joint
                == Joint::Runner {
                    runner: HardwareId::new("runner-ball-400"),
                }
        })
        .count();
    assert_eq!(runners, 8);
}

#[test]
fn the_lowest_box_clears_the_bottom_connectors_in_the_sides() {
    // With the bottom under the sides, its confirmat pilots reach 50 - 18 + 2 = 34 up
    // into each side's end, from 118 to 152. The lowest runner hole, 3 across, must
    // leave 4 mm of board above that: its center at 157.5, so the box starts at 135
    // rather than 118 + 5.
    let mut params = chest();
    params.top_bottom = TopBottomStyle::OverSides;
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let piece = build(&params).unwrap();
    let lowest = piece
        .parts
        .iter()
        .filter(|p| p.role == Role::DrawerSide)
        .map(|p| p.bounds.min.z)
        .min()
        .unwrap();
    assert_eq!(lowest, mm(135));
    assert_eq!(
        build(&chest())
            .unwrap()
            .parts
            .iter()
            .filter(|p| p.role == Role::DrawerSide)
            .map(|p| p.bounds.min.z)
            .min(),
        Some(mm(123))
    );
}

#[test]
fn a_catalog_without_runners_says_so() {
    use joinwright_core::hardware::HardwareKind;
    let mut catalog = Catalog::builtin();
    catalog
        .hardware
        .retain(|h| !matches!(h.kind, HardwareKind::Runner(_)));
    let error = Template::Carcass(reference())
        .build(PieceId(0), "Unit", &catalog)
        .unwrap_err();
    assert_eq!(error, TemplateError::NoRunnersInCatalog);
    let message = error.to_string();
    assert!(message.contains("no drawer runners"), "{message}");
    assert!(!message.contains("0 mm"), "{message}");
}
