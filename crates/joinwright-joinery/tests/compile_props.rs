use joinwright_core::catalog::Catalog;
use joinwright_core::feature::Feature;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use proptest::prelude::*;
use std::collections::BTreeSet;

const MATERIALS: [&str; 3] = ["melamine-white-18", "birch-ply-18", "hdf-3"];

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
    // The template refuses a large share of what this generator asks for (hdf
    // carcasses, crowded shelves), so allow more rejects than the default for long runs.
    #![proptest_config(ProptestConfig {
        max_global_rejects: 100_000,
        ..ProptestConfig::default()
    })]

    /// Every carcass the template accepts compiles, and every feature it gets is sound.
    #[test]
    fn every_accepted_carcass_compiles_into_sound_features(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        material in 0usize..3,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        confirmat in any::<bool>(),
        fixed in proptest::option::of(0i64..=1000),
        adjustable in proptest::option::of(0i64..=1000),
    ) {
        let fixed_shelves = fixed
            .map(|f| vec![Length::mm(18) + Length::from_um(Length::mm(height - 54).um() * f / 1000)])
            .unwrap_or_default();
        let adjustable_shelves = adjustable
            .map(|f| vec![Length::mm(50) + Length::from_um(Length::mm(height - 152).um() * f / 1000)])
            .unwrap_or_default();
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
            fixed_shelves,
            adjustable_shelves,
            shelf_pin: HardwareId::new("shelf-pin-5"),
            base: None,
            fronts: None,
        };
        let catalog = Catalog::builtin();
        let rules = &catalog.rules;
        let Ok(piece) = Template::Carcass(params).build(PieceId(0), "Prop", &catalog) else {
            return Err(TestCaseError::reject("template rejected the params"));
        };
        let compiled = compile(&piece, &catalog);
        prop_assert!(compiled.is_ok(), "compile failed: {:?}", compiled);
        let compiled = compiled.unwrap();

        let mut used = BTreeSet::new();
        for part in &compiled.parts {
            for feature in &part.features {
                used.insert(feature.connection());
                match feature {
                    Feature::Hole(hole) => {
                        prop_assert!(part.bounds.contains(&hole.envelope()), "{:?} leaves part {}", hole, part.label);
                        let axis = hole.direction.axis();
                        let surface = if hole.direction.is_positive() { part.bounds.min.get(axis) } else { part.bounds.max.get(axis) };
                        prop_assert_eq!(hole.entry.get(axis), surface, "{:?} does not start on a face of {}", hole, part.label);
                        if !hole.through {
                            prop_assert!(hole.depth + rules.min_material_behind_hole <= part.bounds.extent(axis));
                        }
                    }
                    Feature::Groove(groove) => {
                        prop_assert!(part.bounds.contains(&groove.region), "groove leaves part {}", part.label);
                        prop_assert_eq!(groove.region.extent(part.thickness_axis), rules.back_groove_depth);
                    }
                }
            }
        }
        for connection in &compiled.connections {
            prop_assert!(used.contains(&connection.id), "connection {} placed nothing", connection.id.0);
        }
        prop_assert_eq!(compile(&compiled, &catalog).unwrap(), compiled);
    }
}
