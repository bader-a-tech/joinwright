use joinwright_core::catalog::Catalog;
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
