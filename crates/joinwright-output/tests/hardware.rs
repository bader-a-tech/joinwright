use joinwright_core::catalog::Catalog;
use joinwright_core::connection::{Connection, ConnectionId, Joint};
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use joinwright_output::hardware::{HardwareListError, hardware_list, to_csv};

fn bookcase() -> CarcassParams {
    CarcassParams {
        width: Length::mm(800),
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
        base: None,
        fronts: None,
    }
}

fn built(params: CarcassParams) -> Piece {
    Template::Carcass(params)
        .build(PieceId(0), "Bookcase", &Catalog::builtin())
        .unwrap()
}

fn compiled(params: CarcassParams) -> Piece {
    compile(&built(params), &Catalog::builtin()).unwrap()
}

#[test]
fn reference_bookcase_hardware() {
    let catalog = Catalog::builtin();
    let rows = hardware_list(&[compiled(bookcase())], &catalog).unwrap();
    assert_eq!(
        to_csv(&rows),
        "hardware,name_key,quantity\n\
         cam-15,hardware-cam-15,12\n\
         dowel-8x30,hardware-dowel-8x30,12\n\
         shelf-pin-5,hardware-shelf-pin-5,8\n"
    );
}

#[test]
fn confirmat_screws_and_back_screws_are_counted() {
    let catalog = Catalog::builtin();
    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params.adjustable_shelves.clear();
    let rows = hardware_list(&[compiled(params)], &catalog).unwrap();
    assert_eq!(
        to_csv(&rows),
        "hardware,name_key,quantity\n\
         confirmat-7x50,hardware-confirmat-7x50,12\n\
         screw-3.5x16,hardware-screw-3-5x16,24\n"
    );
}

#[test]
fn several_pieces_add_up() {
    let catalog = Catalog::builtin();
    let one = compiled(bookcase());
    let rows = hardware_list(&[one.clone(), one], &catalog).unwrap();
    let cams = rows
        .iter()
        .find(|r| r.hardware == HardwareId::new("cam-15"))
        .unwrap();
    assert_eq!(cams.quantity, 24);
}

#[test]
fn a_piece_without_joinery_needs_no_hardware() {
    let rows = hardware_list(&[built(bookcase())], &Catalog::builtin()).unwrap();
    assert!(rows.is_empty());
}

#[test]
fn reports_a_hole_for_a_missing_connection() {
    let mut piece = compiled(bookcase());
    piece.connections.clear();
    assert_eq!(
        hardware_list(&[piece], &Catalog::builtin()),
        Err(HardwareListError::MissingConnection {
            piece: "Bookcase".to_string(),
            connection: 0
        })
    );
}

/// Adds a connection and gives it `count` holes of each kind on part `on`.
fn add_fitting(piece: &mut Piece, on: usize, joint: Joint, holes: &[(HoleKind, usize)]) {
    let id = ConnectionId(piece.connections.len() as u32);
    let part = piece.parts[on].id;
    piece.connections.push(Connection {
        id,
        host: part,
        guest: part,
        joint,
    });
    for &(kind, count) in holes {
        for _ in 0..count {
            piece.parts[on].features.push(Feature::Hole(Hole {
                connection: id,
                kind,
                entry: Vec3::mm(0, 0, 0),
                direction: Direction::PosX,
                diameter: Length::mm(5),
                depth: Length::mm(10),
                through: false,
            }));
        }
    }
}

#[test]
fn each_connection_counts_its_own_fittings() {
    let catalog = Catalog::builtin();
    let id = HardwareId::new;
    let mut piece = compiled(bookcase());
    add_fitting(
        &mut piece,
        0,
        Joint::Hinge {
            hinge: id("hinge-110"),
        },
        &[(HoleKind::HingeCup, 2), (HoleKind::HingePlate, 4)],
    );
    add_fitting(
        &mut piece,
        0,
        Joint::Runner {
            runner: id("runner-ball-500"),
        },
        &[(HoleKind::RunnerCarcass, 3), (HoleKind::RunnerBox, 2)],
    );
    add_fitting(
        &mut piece,
        1,
        Joint::Runner {
            runner: id("runner-ball-500"),
        },
        &[(HoleKind::RunnerCarcass, 3)],
    );
    add_fitting(
        &mut piece,
        1,
        Joint::Runner {
            runner: id("runner-ball-300"),
        },
        &[],
    );
    add_fitting(
        &mut piece,
        2,
        Joint::FrontScrews {
            screw: id("screw-3.5x25"),
        },
        &[(HoleKind::ScrewClearance, 3), (HoleKind::ScrewPilot, 3)],
    );
    add_fitting(
        &mut piece,
        2,
        Joint::Handle {
            handle: id("handle-bar-128"),
            at: Default::default(),
        },
        &[(HoleKind::HandleBolt, 2)],
    );
    add_fitting(
        &mut piece,
        3,
        Joint::Leg {
            leg: id("leg-adjustable-100"),
        },
        &[(HoleKind::LegScrew, 4)],
    );
    add_fitting(
        &mut piece,
        3,
        Joint::Leg {
            leg: id("leg-adjustable-100"),
        },
        &[(HoleKind::LegScrew, 4)],
    );
    let rows = hardware_list(&[piece], &catalog).unwrap();
    assert_eq!(
        to_csv(&rows),
        "hardware,name_key,quantity\n\
         cam-15,hardware-cam-15,12\n\
         dowel-8x30,hardware-dowel-8x30,12\n\
         handle-bar-128,hardware-handle-bar-128,1\n\
         hinge-110,hardware-hinge-110,2\n\
         leg-adjustable-100,hardware-leg-adjustable-100,2\n\
         runner-ball-500,hardware-runner-ball-500,2\n\
         screw-3.5x25,hardware-screw-3-5x25,3\n\
         shelf-pin-5,hardware-shelf-pin-5,8\n"
    );
}
