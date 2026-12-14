use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use proptest::prelude::*;

const MATERIALS: [&str; 2] = ["melamine-white-18", "birch-ply-18"];

fn back(choice: u8) -> BackStyle {
    match choice {
        0 => BackStyle::Open,
        1 => BackStyle::Grooved {
            material: MaterialId::new("hdf-3"),
        },
        2 => BackStyle::Grooved {
            material: MaterialId::new("birch-ply-18"),
        },
        3 => BackStyle::Applied {
            material: MaterialId::new("hdf-3"),
            screw: HardwareId::new("screw-3.5x16"),
        },
        _ => BackStyle::Applied {
            material: MaterialId::new("birch-ply-18"),
            screw: HardwareId::new("screw-4x30"),
        },
    }
}

/// A height `fraction` thousandths of the way up a range that starts at `low` and is
/// `span` long.
fn up(low: i64, span: i64, fraction: i64) -> Length {
    Length::mm(low) + Length::from_um(Length::mm(span).um() * fraction / 1000)
}

proptest! {
    /// Every carcass the template accepts compiles and validates. The only issue a
    /// sound carcass may have is a part larger than its sheet, which depends on size.
    #[test]
    fn every_accepted_carcass_validates(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        material in 0usize..2,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        confirmat in any::<bool>(),
        fixed in proptest::collection::vec(0i64..=1000, 0..3),
        adjustable in proptest::collection::vec(0i64..=1000, 0..3),
    ) {
        // Shelves go anywhere in the opening, so they often crowd each other, the top
        // or the bottom. The template must refuse those rather than build them.
        let params = CarcassParams {
            width: Length::mm(width),
            height: Length::mm(height),
            depth: Length::mm(depth),
            material: MaterialId::new(MATERIALS[material]),
            top_bottom: if over_sides { TopBottomStyle::OverSides } else { TopBottomStyle::BetweenSides },
            back: back(back_choice),
            connector: if confirmat {
                Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") }
            } else {
                Connector::CamDowel { cam: HardwareId::new("cam-15"), dowel: HardwareId::new("dowel-8x30") }
            },
            front_edge_band: Some(EdgeBandId::new("pvc-2")),
            fixed_shelves: fixed.iter().map(|&f| up(18, height - 54, f)).collect(),
            adjustable_shelves: adjustable.iter().map(|&f| up(50, height - 152, f)).collect(),
            shelf_pin: HardwareId::new("shelf-pin-5"),
        };
        let catalog = Catalog::builtin();
        // The template is allowed to refuse a combination; only accepted ones must validate.
        let Ok(piece) = Template::Carcass(params).build(PieceId(0), "Prop", &catalog) else {
            return Err(TestCaseError::reject("the template refused these params"));
        };
        let piece = compile(&piece, &catalog).expect("an accepted carcass compiles");
        let report = validate(&[piece], &catalog);
        prop_assert!(
            report.issues.iter().all(|issue| issue.code == Code::PanelExceedsSheet),
            "unexpected issues: {:?}",
            report.issues
        );
    }
}
