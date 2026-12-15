//! Shared by the scene tests.
#![allow(dead_code)]

use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};

pub fn bookcase(width: i64) -> CarcassParams {
    CarcassParams {
        width: Length::mm(width),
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

/// An engine holding one bookcase per width, named "Bookcase 1", "Bookcase 2" and on.
pub fn engine_with(widths: &[i64]) -> Engine {
    named_engine(
        &widths
            .iter()
            .enumerate()
            .map(|(index, width)| (format!("Bookcase {}", index + 1), *width))
            .collect::<Vec<_>>(),
    )
}

pub fn named_engine(pieces: &[(String, i64)]) -> Engine {
    let mut engine = Engine::new(Catalog::builtin());
    for (name, width) in pieces {
        engine
            .apply(Command::AddPiece {
                name: name.clone(),
                template: Template::Carcass(bookcase(*width)),
                placement: None,
            })
            .expect("the bookcase is valid");
    }
    engine
}

pub fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{actual} is not {expected}"
    );
}

pub fn assert_all_close(actual: [f64; 3], expected: [f64; 3]) {
    for (a, e) in actual.iter().zip(expected) {
        assert_close(*a, e);
    }
}
