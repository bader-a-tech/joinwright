#![allow(dead_code)]

use joinwright_check::{Code, Report};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;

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

/// A carcass built from `params` and compiled with the built-in catalog.
pub fn compiled(params: CarcassParams) -> Piece {
    let catalog = Catalog::builtin();
    let piece = Template::Carcass(params)
        .build(PieceId(0), "Bookcase", &catalog)
        .expect("a valid carcass");
    compile(&piece, &catalog).expect("the carcass compiles")
}

/// Like `compiled`, but first moves part `label` up or down so its underside sits at
/// `z`. The template refuses shelves that crowd each other, so the tests for the
/// checks that catch crowding move a shelf after the template has built the carcass.
pub fn compiled_with_part_at(params: CarcassParams, label: &str, z: Length) -> Piece {
    let catalog = Catalog::builtin();
    let mut piece = Template::Carcass(params)
        .build(PieceId(0), "Bookcase", &catalog)
        .expect("a valid carcass");
    let part = piece
        .parts
        .iter_mut()
        .find(|p| p.label == label)
        .unwrap_or_else(|| panic!("no part {label}"));
    let shift = z - part.bounds.min.z;
    part.bounds.min.z += shift;
    part.bounds.max.z += shift;
    compile(&piece, &catalog).expect("the carcass compiles")
}

pub fn codes(report: &Report) -> Vec<Code> {
    report.codes()
}
