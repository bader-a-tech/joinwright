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
