use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;
use joinwright_output::cutlist::cut_list;
use proptest::prelude::*;

const MATERIALS: [&str; 2] = ["melamine-white-18", "birch-ply-18"];
const BANDS: [Option<&str>; 3] = [None, Some("pvc-0.4"), Some("pvc-2")];

fn back(choice: u8) -> BackStyle {
    let screw = HardwareId::new("screw-3.5x16");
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
            screw,
        },
        _ => BackStyle::Applied {
            material: MaterialId::new("birch-ply-18"),
            screw: HardwareId::new("screw-4x30"),
        },
    }
}

proptest! {
    // Crowded shelves are refused often, so allow more rejects than the default for
    // long runs.
    #![proptest_config(ProptestConfig {
        max_global_rejects: 100_000,
        ..ProptestConfig::default()
    })]

    /// Every carcass the template accepts must also produce a cut list.
    #[test]
    fn every_accepted_carcass_has_a_cut_list(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        material in 0usize..2,
        band in 0usize..3,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        shelf in proptest::option::of(0i64..=1000),
    ) {
        let fixed_shelves = shelf
            .map(|f| vec![Length::mm(18) + Length::from_um(Length::mm(height - 54).um() * f / 1000)])
            .unwrap_or_default();
        let params = CarcassParams {
            width: Length::mm(width),
            height: Length::mm(height),
            depth: Length::mm(depth),
            material: MaterialId::new(MATERIALS[material]),
            top_bottom: if over_sides { TopBottomStyle::OverSides } else { TopBottomStyle::BetweenSides },
            back: back(back_choice),
            connector: Connector::CamDowel { cam: HardwareId::new("cam-15"), dowel: HardwareId::new("dowel-8x30") },
            front_edge_band: BANDS[band].map(EdgeBandId::new),
            fixed_shelves,
            adjustable_shelves: vec![],
            shelf_pin: HardwareId::new("shelf-pin-5"),
            base: None,
            fronts: None,
        };
        let catalog = Catalog::builtin();
        let piece = match Template::Carcass(params).build(PieceId(0), "Prop", &catalog) {
            Ok(piece) => piece,
            // A shelf right at the top or bottom crowds its fittings, which the
            // generator does not avoid.
            Err(TemplateError::ShelvesTooClose { .. } | TemplateError::HousingsCovered { .. }) => {
                return Err(TestCaseError::reject("the shelf crowds the top or bottom"));
            }
            Err(error) => {
                return Err(TestCaseError::fail(format!("template rejected generated params: {error:?}")));
            }
        };
        let rows = cut_list(&[piece], &catalog);
        prop_assert!(rows.is_ok(), "cut list failed: {:?}", rows);
    }
}
