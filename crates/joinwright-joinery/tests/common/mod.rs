#![allow(dead_code)]

use joinwright_core::catalog::{Catalog, Rules};
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Part;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::{JointContext, Placed, edge_to_face, facing};

/// The reference bookcase from plan 1A.
pub fn bookcase() -> CarcassParams {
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

/// The reference bookcase with a 3 mm back screwed over the rear instead of grooved.
pub fn applied_back() -> CarcassParams {
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params
}

pub fn build(params: &CarcassParams) -> Piece {
    Template::Carcass(params.clone())
        .build(PieceId(0), "Bookcase", &Catalog::builtin())
        .expect("a valid carcass")
}

pub fn part<'a>(piece: &'a Piece, label: &str) -> &'a Part {
    piece
        .part_by_label(label)
        .unwrap_or_else(|| panic!("no part {label}"))
}

pub fn at(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::mm(x, y, z)
}

/// The middle of the piece's bounding box.
pub fn center(piece: &Piece) -> Vec3 {
    let b = piece.bounds().expect("a piece with parts");
    Vec3::new(
        b.min.x + (b.max.x - b.min.x) / 2,
        b.min.y + (b.max.y - b.min.y) / 2,
        b.min.z + (b.max.z - b.min.z) / 2,
    )
}

/// The joint between two parts that meet edge to face.
pub fn edge_context<'a>(
    piece: &'a Piece,
    host: &str,
    guest: &str,
    rules: &'a Rules,
) -> JointContext<'a> {
    let (h, g) = (part(piece, host), part(piece, guest));
    JointContext {
        connection: ConnectionId(0),
        host: h,
        guest: g,
        frame: edge_to_face(h, g).expect("parts meet edge to face"),
        rules,
        group_center: center(piece),
    }
}

/// The joint between a host and a guest beside its face.
pub fn facing_context<'a>(
    piece: &'a Piece,
    host: &str,
    guest: &str,
    rules: &'a Rules,
) -> JointContext<'a> {
    let (h, g) = (part(piece, host), part(piece, guest));
    JointContext {
        connection: ConnectionId(0),
        host: h,
        guest: g,
        frame: facing(h, g).expect("guest faces the host"),
        rules,
        group_center: center(piece),
    }
}

pub fn kind<'a>(catalog: &'a Catalog, id: &str) -> &'a HardwareKind {
    &catalog
        .hardware(&HardwareId::new(id))
        .expect("built-in hardware")
        .kind
}

pub fn holes(placed: &[Placed], kind: HoleKind) -> Vec<Hole> {
    placed
        .iter()
        .filter_map(|p| match &p.feature {
            Feature::Hole(hole) if hole.kind == kind => Some(hole.clone()),
            _ => None,
        })
        .collect()
}

pub fn entries(holes: &[Hole]) -> Vec<Vec3> {
    holes.iter().map(|hole| hole.entry).collect()
}
