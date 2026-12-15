use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_output::cutlist::{CutListError, cut_list, to_csv};

fn reference_bookcase() -> Template {
    Template::Carcass(CarcassParams {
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
    })
}

const REFERENCE_CSV: &str = "\
label,piece,role,material,length_mm,width_mm,thickness_mm,quantity,grain,edge_banding
A,Bookcase,side,melamine-white-18,2000,298,18,1,no,L1=pvc-2
B,Bookcase,side,melamine-white-18,2000,298,18,1,no,L1=pvc-2
C,Bookcase,bottom,melamine-white-18,764,298,18,1,no,L1=pvc-2
D,Bookcase,top,melamine-white-18,764,298,18,1,no,L1=pvc-2
E,Bookcase,back,hdf-3,1978,778,3,1,no,
F,Bookcase,fixed_shelf,melamine-white-18,764,284,18,1,no,L1=pvc-2
G,Bookcase,adjustable_shelf,melamine-white-18,762,284,18,1,no,L1=pvc-2
H,Bookcase,adjustable_shelf,melamine-white-18,762,284,18,1,no,L1=pvc-2
";

#[test]
fn reference_bookcase_cut_list() {
    let catalog = Catalog::builtin();
    let piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &catalog)
        .unwrap();
    let rows = cut_list(&[piece], &catalog).unwrap();
    assert_eq!(to_csv(&rows), REFERENCE_CSV);
}

#[test]
fn length_follows_the_grain_on_plywood() {
    let catalog = Catalog::builtin();
    let Template::Carcass(mut params) = reference_bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.width = Length::mm(600);
    params.height = Length::mm(200);
    params.back = BackStyle::Open;
    params.fixed_shelves.clear();
    params.adjustable_shelves.clear();
    let piece = Template::Carcass(params)
        .build(PieceId(0), "Low unit", &catalog)
        .unwrap();
    let rows = cut_list(&[piece], &catalog).unwrap();
    // The side is 200 tall and 298 deep. Its grain runs vertically, so its
    // length is the shorter 200, not the longer 298.
    let side = &rows[0];
    assert_eq!(
        (side.length, side.width),
        (Length::mm(200), Length::mm(298))
    );
    assert!(side.grain);
}

#[test]
fn quotes_fields_that_contain_commas() {
    let catalog = Catalog::builtin();
    let piece = reference_bookcase()
        .build(PieceId(0), "Hall, left", &catalog)
        .unwrap();
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert!(
        csv.lines()
            .nth(1)
            .unwrap()
            .starts_with("A,\"Hall, left\",side,")
    );
}

#[test]
fn reports_an_unknown_edge_band() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &catalog)
        .unwrap();
    let band = piece.parts[0].edge_banding.values_mut().next().unwrap();
    *band = EdgeBandId::new("abs-1");
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::UnknownEdgeBand {
            label: "A".to_string(),
            band: "abs-1".to_string()
        })
    );
}

#[test]
fn rejects_banding_on_a_face() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &catalog)
        .unwrap();
    piece.parts[0]
        .edge_banding
        .insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::BandOnFace {
            label: "A".to_string(),
            direction: Direction::PosX
        })
    );
}

#[test]
fn banding_on_every_edge_uses_shop_notation() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &catalog)
        .unwrap();
    let side = &mut piece.parts[0].edge_banding;
    side.insert(Direction::PosY, EdgeBandId::new("pvc-2"));
    side.insert(Direction::NegZ, EdgeBandId::new("pvc-0.4"));
    side.insert(Direction::PosZ, EdgeBandId::new("pvc-0.4"));
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert_eq!(
        csv.lines().nth(1).unwrap(),
        "A,Bookcase,side,melamine-white-18,1999.2,296,18,1,no,L1=pvc-2;L2=pvc-2;W1=pvc-0.4;W2=pvc-0.4"
    );
}

#[test]
fn rejects_a_grained_part_without_a_usable_grain_axis() {
    let catalog = Catalog::builtin();
    let Template::Carcass(mut params) = reference_bookcase();
    params.material = MaterialId::new("birch-ply-18");
    let piece = Template::Carcass(params)
        .build(PieceId(0), "Ply", &catalog)
        .unwrap();
    for bad in [None, Some(Axis::X)] {
        let mut piece = piece.clone();
        piece.parts[0].grain_axis = bad;
        assert_eq!(
            cut_list(&[piece], &catalog),
            Err(CutListError::GrainAxis {
                label: "A".to_string()
            })
        );
    }
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert!(csv.lines().nth(1).unwrap().contains(",yes,"));
}

#[test]
fn rejects_banding_thicker_than_the_part() {
    let mut catalog = Catalog::builtin();
    let band = catalog
        .edge_bands
        .iter_mut()
        .find(|e| e.id == EdgeBandId::new("pvc-2"))
        .unwrap();
    band.thickness = Length::mm(200);
    let mut piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &Catalog::builtin())
        .unwrap();
    piece.parts[0]
        .edge_banding
        .insert(Direction::PosY, EdgeBandId::new("pvc-2"));
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::BandTooThick {
            label: "A".to_string()
        })
    );
}

#[test]
fn csv_neutralizes_formulas_and_quotes_carriage_returns() {
    let catalog = Catalog::builtin();
    let piece = reference_bookcase()
        .build(PieceId(0), "=1+1", &catalog)
        .unwrap();
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert!(csv.lines().nth(1).unwrap().starts_with("A,'=1+1,side,"));

    let piece = reference_bookcase()
        .build(PieceId(0), "a\rb", &catalog)
        .unwrap();
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert!(csv.contains("\"a\rb\""));
}

#[test]
fn reports_an_unknown_material() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase()
        .build(PieceId(0), "Bookcase", &catalog)
        .unwrap();
    piece.parts[0].material = MaterialId::new("oak-40");
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::UnknownMaterial {
            label: "A".to_string(),
            material: "oak-40".to_string()
        })
    );
}
