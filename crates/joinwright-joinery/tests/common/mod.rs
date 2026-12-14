#![allow(dead_code)]

use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Part;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;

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
