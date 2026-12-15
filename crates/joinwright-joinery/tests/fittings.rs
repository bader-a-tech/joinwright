//! Fittings placed by joinery: legs, hinges, runners, front screws and handles.

use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, Base, CarcassParams, Connector, Template, TopBottomStyle,
};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use joinwright_output::hardware::hardware_list;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

/// The box of the reference kitchen base unit, on a 150 mm plinth.
fn kitchen() -> CarcassParams {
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
        fronts: None,
    }
}

/// The box of the reference chest of drawers, on adjustable legs.
fn chest() -> CarcassParams {
    CarcassParams {
        width: mm(800),
        height: mm(900),
        depth: mm(450),
        back: BackStyle::Open,
        base: Some(Base::Legs {
            leg: HardwareId::new("leg-adjustable-100"),
        }),
        ..kitchen()
    }
}

fn compiled(params: &CarcassParams) -> Piece {
    let catalog = Catalog::builtin();
    let piece = Template::Carcass(params.clone())
        .build(PieceId(0), "Unit", &catalog)
        .expect("a valid carcass");
    compile(&piece, &catalog).expect("the carcass compiles")
}

fn holes(piece: &Piece, label: &str, kind: HoleKind) -> Vec<Hole> {
    piece
        .part_by_label(label)
        .unwrap_or_else(|| panic!("no part {label}"))
        .features
        .iter()
        .filter_map(|f| match f {
            Feature::Hole(hole) if hole.kind == kind => Some(hole.clone()),
            _ => None,
        })
        .collect()
}

fn quantity(piece: &Piece, id: &str) -> u32 {
    hardware_list(std::slice::from_ref(piece), &Catalog::builtin())
        .unwrap()
        .into_iter()
        .find(|row| row.hardware == HardwareId::new(id))
        .map_or(0, |row| row.quantity)
}

/// The screw pilots of legs centered at `centers`, in order, 20 mm each way from the
/// middle of each leg, drilled up into the underside of a bottom at `z`.
fn leg_screws(centers: &[(i64, i64)], z: i64) -> Vec<Vec3> {
    centers
        .iter()
        .flat_map(|&(x, y)| {
            [(-20, -20), (20, -20), (-20, 20), (20, 20)].map(|(dx, dy)| Vec3::mm(x + dx, y + dy, z))
        })
        .collect()
}

#[test]
fn legs_are_screwed_up_into_the_bottom_corners() {
    // The legs stand 60 in from the bottom's edges, so their screws keep clear of the
    // cam housings that sit within 31.5 of each end of the bottom.
    let piece = compiled(&chest());
    let screws = holes(&piece, "C", HoleKind::LegScrew);
    let entries: Vec<Vec3> = screws.iter().map(|h| h.entry).collect();
    assert_eq!(
        entries,
        leg_screws(&[(78, 60), (722, 60), (78, 390), (722, 390)], 100)
    );
    for hole in &screws {
        assert_eq!(hole.direction, Direction::PosZ);
        assert_eq!((hole.diameter, hole.depth), (mm(3), mm(10)));
        assert!(!hole.through);
    }
    let legs: Vec<_> = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Leg { .. }))
        .map(|c| c.id)
        .collect();
    for (i, hole) in screws.iter().enumerate() {
        assert_eq!(hole.connection, legs[i / 4]);
    }
    assert_eq!(quantity(&piece, "leg-adjustable-100"), 4);
}

#[test]
fn a_wide_carcass_gets_a_middle_leg_front_and_back() {
    let mut params = chest();
    params.width = mm(1200);
    let piece = compiled(&params);
    let entries: Vec<Vec3> = holes(&piece, "C", HoleKind::LegScrew)
        .iter()
        .map(|h| h.entry)
        .collect();
    assert_eq!(
        entries,
        leg_screws(
            &[
                (78, 60),
                (600, 60),
                (1122, 60),
                (78, 390),
                (600, 390),
                (1122, 390)
            ],
            100
        )
    );
    assert_eq!(quantity(&piece, "leg-adjustable-100"), 6);
}

#[test]
fn a_plinth_is_joined_like_the_bottom_and_counted() {
    let piece = compiled(&kitchen());
    // Cams at 37 and 101 up the plinth, a dowel at 69, from both sides.
    let bolts: Vec<Vec3> = holes(&piece, "A", HoleKind::CamBoltFace)
        .iter()
        .map(|h| h.entry)
        .filter(|at| at.z < mm(150))
        .collect();
    assert_eq!(bolts, vec![Vec3::mm(18, 59, 37), Vec3::mm(18, 59, 101)]);
    let housings = holes(&piece, "F", HoleKind::CamHousing);
    assert_eq!(housings.len(), 4);
    for housing in &housings {
        // The housings face the inside of the carcass, behind the plinth.
        assert_eq!(housing.entry.y, mm(68));
        assert_eq!(housing.direction, Direction::NegY);
    }
    let mut flat = kitchen();
    flat.base = None;
    let flat = compiled(&flat);
    assert_eq!(quantity(&piece, "cam-15"), quantity(&flat, "cam-15") + 4);
    assert_eq!(
        quantity(&piece, "dowel-8x30"),
        quantity(&flat, "dowel-8x30") + 2
    );
}

#[test]
fn legs_go_in_rows_under_a_horizontal_panel() {
    use joinwright_core::connection::{Connection, ConnectionId};
    use joinwright_joinery::{JoineryError, LegError};
    let catalog = Catalog::builtin();
    let piece = Template::Carcass(chest())
        .build(PieceId(0), "Unit", &catalog)
        .unwrap();

    // Five legs can't stand in two even rows.
    let mut odd = piece.clone();
    let bottom = odd.part_by_label("C").unwrap().id;
    let id = ConnectionId(odd.connections.len() as u32);
    odd.connections.push(Connection {
        id,
        host: bottom,
        guest: bottom,
        joint: Joint::Leg {
            leg: HardwareId::new("leg-adjustable-100"),
        },
    });
    let error = compile(&odd, &catalog).unwrap_err();
    assert!(
        matches!(
            error,
            JoineryError::BadLegs {
                problem: LegError::Count(5),
                ..
            }
        ),
        "{error:?}"
    );
    assert!(error.to_string().contains("5 legs"), "{error}");

    // Legs under a side are refused.
    let mut sideways = piece.clone();
    let side = sideways.part_by_label("A").unwrap().id;
    for leg in sideways
        .connections
        .iter_mut()
        .filter(|c| matches!(c.joint, Joint::Leg { .. }))
    {
        leg.host = side;
        leg.guest = side;
    }
    let error = compile(&sideways, &catalog).unwrap_err();
    assert!(
        matches!(
            error,
            JoineryError::BadLegs {
                problem: LegError::NotHorizontal,
                ..
            }
        ),
        "{error:?}"
    );
}

fn door_on_kitchen(sections: Vec<joinwright_core::template::Section>) -> CarcassParams {
    use joinwright_core::template::{Fronts, HandleAt, Split};
    CarcassParams {
        fronts: Some(Fronts {
            material: None,
            edge_band: None,
            handle: None,
            handle_at: HandleAt::Top,
            split: Split::Graduated,
            hinge: None,
            sections,
        }),
        ..kitchen()
    }
}

fn left_door(height: Option<Length>) -> joinwright_core::template::Section {
    joinwright_core::template::Section::Door {
        doors: joinwright_core::template::Doors::Left,
        height,
    }
}

fn tenth(value: i64) -> Length {
    Length::tenth_mm(value)
}

/// Every hole of `kind` in part `label`, as (entry, direction, diameter, depth).
fn hole_set(piece: &Piece, label: &str, kind: HoleKind) -> Vec<(Vec3, Direction, Length, Length)> {
    holes(piece, label, kind)
        .into_iter()
        .map(|h| {
            assert!(!h.through);
            (h.entry, h.direction, h.diameter, h.depth)
        })
        .collect()
}

fn cup(z: i64) -> (Vec3, Direction, Length, Length) {
    (
        Vec3::new(mm(23), mm(0), tenth(z)),
        Direction::NegY,
        mm(35),
        mm(13),
    )
}

fn plate(x: i64, direction: Direction, z: i64) -> (Vec3, Direction, Length, Length) {
    (Vec3::new(mm(x), mm(37), tenth(z)), direction, mm(5), mm(12))
}

#[test]
fn the_reference_kitchen_door_hangs_on_two_hinges() {
    // The reference door, 574 tall, with the drawer's space above it left open.
    let piece = compiled(&door_on_kitchen(vec![left_door(Some(mm(574)))]));
    let door = piece.part_by_label("G").unwrap();
    assert_eq!(
        (door.bounds.min.z, door.bounds.max.z),
        (tenth(1515), tenth(7255))
    );
    assert_eq!(
        hole_set(&piece, "G", HoleKind::HingeCup),
        vec![cup(2515), cup(6255)]
    );
    assert_eq!(
        hole_set(&piece, "A", HoleKind::HingePlate),
        vec![
            plate(18, Direction::NegX, 2355),
            plate(18, Direction::NegX, 2675),
            plate(18, Direction::NegX, 6095),
            plate(18, Direction::NegX, 6415)
        ]
    );
    assert!(holes(&piece, "B", HoleKind::HingePlate).is_empty());
    let hinge = piece
        .connections
        .iter()
        .find(|c| matches!(c.joint, Joint::Hinge { .. }))
        .unwrap()
        .id;
    for label in ["A", "G"] {
        for hole in piece.part_by_label(label).unwrap().features.iter() {
            let Feature::Hole(hole) = hole else { continue };
            if matches!(hole.kind, HoleKind::HingeCup | HoleKind::HingePlate) {
                assert_eq!(hole.connection, hinge);
            }
        }
    }
    assert_eq!(quantity(&piece, "hinge-110"), 2);
}

#[test]
fn a_full_height_door_hangs_on_the_right_side_too() {
    let mut params = door_on_kitchen(vec![joinwright_core::template::Section::Door {
        doors: joinwright_core::template::Doors::Right,
        height: None,
    }]);
    params.width = mm(500);
    let piece = compiled(&params);
    // The cup sits 4 + 35 / 2 in from the door's right edge at 498.5.
    let cups: Vec<Vec3> = holes(&piece, "G", HoleKind::HingeCup)
        .iter()
        .map(|h| h.entry)
        .collect();
    assert_eq!(
        cups,
        vec![
            Vec3::new(mm(477), mm(0), tenth(2515)),
            Vec3::new(mm(477), mm(0), tenth(7685))
        ]
    );
    assert_eq!(
        hole_set(&piece, "B", HoleKind::HingePlate),
        vec![
            plate(482, Direction::PosX, 2355),
            plate(482, Direction::PosX, 2675),
            plate(482, Direction::PosX, 7525),
            plate(482, Direction::PosX, 7845)
        ]
    );
}

#[test]
fn a_hinge_steps_toward_the_middle_of_the_door_to_clear_a_shelf() {
    // The shelf at 600 to 618 keeps hinges out of 568 to 650. The top hinge's plate
    // holes at 609.5 and 641.5 land in it, so the hinge steps down by 32 until both
    // holes are clear: 593.5 and 561.5 still have a hole at 577.5, 529.5 is clear.
    let mut params = door_on_kitchen(vec![left_door(Some(mm(574)))]);
    params.fixed_shelves = vec![mm(600)];
    let piece = compiled(&params);
    let door = piece
        .parts
        .iter()
        .find(|p| p.role == joinwright_core::part::Role::Door)
        .unwrap()
        .label
        .clone();
    assert_eq!(
        hole_set(&piece, &door, HoleKind::HingeCup),
        vec![cup(2515), cup(5295)]
    );
    assert_eq!(
        hole_set(&piece, "A", HoleKind::HingePlate),
        vec![
            plate(18, Direction::NegX, 2355),
            plate(18, Direction::NegX, 2675),
            plate(18, Direction::NegX, 5135),
            plate(18, Direction::NegX, 5455)
        ]
    );
}

#[test]
fn a_middle_hinge_on_a_shelf_tries_below_then_above() {
    // A door 151.5 to 1068.5 is 917 tall, so it gets three hinges, the middle one at
    // 610. The shelf at 600 keeps out 568 to 650: at 578 the hole at 594 is in it, at
    // 642 the hole at 626 is, and at 546 both holes, 530 and 562, are clear.
    let mut params = door_on_kitchen(vec![left_door(None)]);
    params.height = mm(1070);
    params.fixed_shelves = vec![mm(600)];
    let piece = compiled(&params);
    let door = piece
        .parts
        .iter()
        .find(|p| p.role == joinwright_core::part::Role::Door)
        .unwrap()
        .label
        .clone();
    assert_eq!(
        hole_set(&piece, &door, HoleKind::HingeCup),
        vec![cup(2515), cup(5460), cup(9685)]
    );
    assert_eq!(quantity(&piece, "hinge-110"), 3);
}

#[test]
fn a_hinge_with_no_clear_row_is_refused() {
    use joinwright_joinery::JoineryError;
    // Shelves at 400, 500 and 600 keep the top hinge out of every row from its ideal
    // 625.5 down to the middle of the door at 438.5.
    let mut params = door_on_kitchen(vec![left_door(Some(mm(574)))]);
    params.fixed_shelves = vec![mm(400), mm(500), mm(600)];
    let catalog = Catalog::builtin();
    let piece = Template::Carcass(params)
        .build(PieceId(0), "Unit", &catalog)
        .unwrap();
    let error = compile(&piece, &catalog).unwrap_err();
    let JoineryError::HingeBlocked { door, panel, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!((door.as_str(), panel.as_str()), ("J", "H"));
    assert!(
        error.to_string().contains("J") && error.to_string().contains("H"),
        "{error}"
    );
}

fn drawer_section(height: Option<Length>) -> joinwright_core::template::Section {
    joinwright_core::template::Section::Drawer {
        height,
        runner: None,
    }
}

/// The reference kitchen unit without handles: a door with a 140 mm drawer above.
fn reference_kitchen() -> CarcassParams {
    door_on_kitchen(vec![left_door(None), drawer_section(Some(mm(140)))])
}

fn holes_of(
    piece: &Piece,
    label: &str,
    kind: HoleKind,
) -> Vec<(Vec3, Direction, Length, Length, bool)> {
    holes(piece, label, kind)
        .into_iter()
        .map(|h| (h.entry, h.direction, h.diameter, h.depth, h.through))
        .collect()
}

#[test]
fn runners_are_screwed_to_the_carcass_and_the_box_sides() {
    let piece = compiled(&reference_kitchen());
    let carcass = |x: i64, direction: Direction| {
        [37, 261, 453]
            .map(|y| {
                (
                    Vec3::new(mm(x), mm(y), mm(756)),
                    direction,
                    mm(3),
                    mm(10),
                    false,
                )
            })
            .to_vec()
    };
    assert_eq!(
        holes_of(&piece, "A", HoleKind::RunnerCarcass),
        carcass(18, Direction::NegX)
    );
    assert_eq!(
        holes_of(&piece, "B", HoleKind::RunnerCarcass),
        carcass(582, Direction::PosX)
    );
    let box_side = |x: i64, direction: Direction| {
        [35, 419]
            .map(|y| {
                (
                    Vec3::new(tenth(x), mm(y), mm(756)),
                    direction,
                    tenth(25),
                    mm(10),
                    false,
                )
            })
            .to_vec()
    };
    assert_eq!(
        holes_of(&piece, "I", HoleKind::RunnerBox),
        box_side(305, Direction::PosX)
    );
    assert_eq!(
        holes_of(&piece, "J", HoleKind::RunnerBox),
        box_side(5695, Direction::NegX)
    );
    assert_eq!(quantity(&piece, "runner-ball-500"), 2);
}

#[test]
fn the_front_is_screwed_on_from_inside_the_box() {
    let piece = compiled(&reference_kitchen());
    let at = |x: i64, y: i64| Vec3::new(tenth(x), mm(y), mm(786));
    assert_eq!(
        holes_of(&piece, "K", HoleKind::ScrewClearance),
        vec![
            (at(965, 16), Direction::NegY, tenth(35), mm(16), true),
            (at(5035, 16), Direction::NegY, tenth(35), mm(16), true)
        ]
    );
    assert_eq!(
        holes_of(&piece, "H", HoleKind::ScrewPilot),
        vec![
            (at(965, 0), Direction::NegY, mm(2), mm(9), false),
            (at(5035, 0), Direction::NegY, mm(2), mm(9), false)
        ]
    );
    assert_eq!(quantity(&piece, "screw-3.5x25"), 2);

    // A box front over 600 long gets a third screw in the middle.
    let mut wide = reference_kitchen();
    wide.width = mm(800);
    let piece = compiled(&wide);
    let xs: Vec<Length> = holes(&piece, "H", HoleKind::ScrewPilot)
        .iter()
        .map(|h| h.entry.x)
        .collect();
    assert_eq!(xs, vec![tenth(965), mm(400), tenth(7035)]);
}

#[test]
fn the_box_bottom_sits_in_grooves_widened_toward_the_box_middle() {
    let piece = compiled(&reference_kitchen());
    let grooves: Vec<_> = piece
        .part_by_label("I")
        .unwrap()
        .features
        .iter()
        .filter_map(|f| match f {
            Feature::Groove(g) => Some(g.region),
            Feature::Hole(_) => None,
        })
        .collect();
    assert_eq!(
        grooves,
        vec![joinwright_core::geometry::Aabb::from_corners(
            Vec3::new(tenth(385), mm(8), tenth(7435)),
            Vec3::new(tenth(465), mm(492), tenth(7475))
        )]
    );
    assert_eq!(quantity(&piece, "confirmat-7x50"), 4);
    assert_eq!(quantity(&piece, "hinge-110"), 2);
}

#[test]
fn the_chest_counts_its_drawer_fittings() {
    use joinwright_core::template::Section;
    let mut params = chest();
    params.fronts = door_on_kitchen(vec![
        drawer_section(None),
        drawer_section(None),
        drawer_section(None),
        drawer_section(None),
    ])
    .fronts;
    let piece = compiled(&params);
    assert!(matches!(
        params.fronts.as_ref().unwrap().sections[0],
        Section::Drawer { .. }
    ));
    assert_eq!(quantity(&piece, "runner-ball-400"), 8);
    // Every chest box is at least 112 tall, so each of its four joints takes two
    // confirmats, 37 in from each end; the 105 tall kitchen box takes one.
    assert_eq!(quantity(&piece, "confirmat-7x50"), 32);
    // Each box front is 707 long, so it takes three screws.
    assert_eq!(quantity(&piece, "screw-3.5x25"), 12);
    assert_eq!(quantity(&piece, "leg-adjustable-100"), 4);
}

fn with_handle(
    mut params: CarcassParams,
    at: joinwright_core::template::HandleAt,
) -> CarcassParams {
    let fronts = params.fronts.as_mut().unwrap();
    fronts.handle = Some(joinwright_core::hardware::HardwareId::new("handle-bar-128"));
    fronts.handle_at = at;
    params
}

fn bolts(piece: &Piece, label: &str) -> Vec<(Length, Length)> {
    holes(piece, label, HoleKind::HandleBolt)
        .into_iter()
        .map(|h| {
            assert_eq!(h.direction, Direction::NegY);
            assert_eq!(h.entry.y, Length::ZERO);
            assert_eq!(h.diameter, mm(5));
            assert_eq!(h.depth, mm(18));
            assert!(h.through);
            (h.entry.x, h.entry.z)
        })
        .collect()
}

#[test]
fn handles_go_through_the_reference_fronts() {
    use joinwright_core::template::HandleAt;
    let piece = compiled(&with_handle(reference_kitchen(), HandleAt::Top));
    // The drawer front is 140 tall, so its handle lies across its middle.
    assert_eq!(
        bolts(&piece, "H"),
        vec![(mm(236), tenth(7985)), (mm(364), tenth(7985))]
    );
    // The door is hinged left, so its handle stands 50 in from the right edge with
    // its top hole 50 below the top.
    assert_eq!(
        bolts(&piece, "G"),
        vec![(tenth(5485), tenth(5475)), (tenth(5485), tenth(6755))]
    );
    assert_eq!(quantity(&piece, "handle-bar-128"), 2);

    let piece = compiled(&with_handle(reference_kitchen(), HandleAt::Bottom));
    assert_eq!(
        bolts(&piece, "G"),
        vec![(tenth(5485), tenth(2015)), (tenth(5485), tenth(3295))]
    );
}

#[test]
fn handles_move_for_tall_fronts_pairs_and_right_hinges() {
    use joinwright_core::template::{Doors, HandleAt, Section};
    // A door hinged right takes its handle by the left edge.
    let mut params = with_handle(reference_kitchen(), HandleAt::Top);
    params.fronts.as_mut().unwrap().sections[0] = Section::Door {
        doors: Doors::Right,
        height: None,
    };
    assert_eq!(bolts(&compiled(&params), "G")[0].0, tenth(515));

    // A pair takes its handles beside the middle gap.
    params.fronts.as_mut().unwrap().sections[0] = Section::Door {
        doors: Doors::Pair,
        height: None,
    };
    let piece = compiled(&params);
    assert_eq!(bolts(&piece, "G")[0].0, tenth(2485));
    assert_eq!(bolts(&piece, "H")[0].0, tenth(3515));
    assert_eq!(quantity(&piece, "handle-bar-128"), 3);

    // A drawer front taller than 250 takes its handle 50 below its top edge.
    let mut params = with_handle(
        door_on_kitchen(vec![left_door(None), drawer_section(Some(mm(300)))]),
        HandleAt::Top,
    );
    let piece = compiled(&params);
    let top = piece.part_by_label("H").unwrap().bounds.max.z;
    assert_eq!(bolts(&piece, "H")[0].1, top - mm(50));

    // A door taller than 1200 takes its handle centered, wherever handle_at says.
    params.height = mm(2100);
    params.fronts.as_mut().unwrap().sections = vec![left_door(None)];
    params.fronts.as_mut().unwrap().handle_at = HandleAt::Bottom;
    let piece = compiled(&params);
    let door = piece.part_by_label("G").unwrap().bounds;
    let middle = door.min.z + door.extent(joinwright_core::geometry::Axis::Z) / 2;
    assert_eq!(
        bolts(&piece, "G"),
        vec![
            (tenth(5485), middle - mm(64)),
            (tenth(5485), middle + mm(64))
        ]
    );
}
