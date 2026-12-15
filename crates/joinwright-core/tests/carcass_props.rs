use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::MaterialId;
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;
use proptest::prelude::*;
use std::collections::BTreeSet;

/// Builds params whose shelf requests always fit, so the template must accept them.
#[allow(clippy::too_many_arguments)]
fn params(
    width: i64,
    height: i64,
    depth: i64,
    over_sides: bool,
    back: u8,
    confirmat: bool,
    fixed: &[i64],
    adjustable: &[i64],
) -> CarcassParams {
    let t = 18;
    // Fixed shelf undersides between 18 and height - 36.
    let fixed_span = Length::mm(height - 3 * t);
    let fixed_shelves = fixed
        .iter()
        .map(|&f| Length::mm(t) + Length::from_um(fixed_span.um() * f / 1000))
        .collect();
    // Adjustable requests low enough that snapping up by half a pitch still fits.
    let adjustable_span = Length::mm(height - 3 * t - 32 - 32 - 16);
    let adjustable_shelves = adjustable
        .iter()
        .map(|&f| Length::mm(t + 32) + Length::from_um(adjustable_span.um() * f / 1000))
        .collect();
    CarcassParams {
        width: Length::mm(width),
        height: Length::mm(height),
        depth: Length::mm(depth),
        material: MaterialId::new("melamine-white-18"),
        top_bottom: if over_sides {
            TopBottomStyle::OverSides
        } else {
            TopBottomStyle::BetweenSides
        },
        back: match back {
            0 => BackStyle::Open,
            1 => BackStyle::Grooved {
                material: MaterialId::new("hdf-3"),
            },
            _ => BackStyle::Applied {
                material: MaterialId::new("hdf-3"),
                screw: HardwareId::new("screw-3.5x16"),
            },
        },
        connector: if confirmat {
            Connector::Confirmat {
                screw: HardwareId::new("confirmat-7x50"),
            }
        } else {
            Connector::CamDowel {
                cam: HardwareId::new("cam-15"),
                dowel: HardwareId::new("dowel-8x30"),
            }
        },
        front_edge_band: None,
        fixed_shelves,
        adjustable_shelves,
        shelf_pin: HardwareId::new("shelf-pin-5"),
        base: None,
        fronts: None,
    }
}

/// Builds the piece, or `None` when shelves land too close together, the one
/// rejection the generator cannot avoid. Any other error fails the test.
fn build(p: &CarcassParams) -> Option<Piece> {
    match Template::Carcass(p.clone()).build(PieceId(0), "Prop", &Catalog::builtin()) {
        Ok(piece) => Some(piece),
        Err(
            TemplateError::AdjustableShelvesShareRow { .. }
            | TemplateError::ShelvesTooClose { .. }
            | TemplateError::HousingsCovered { .. },
        ) => None,
        Err(error) => panic!("generated params are always valid: {error}"),
    }
}

proptest! {
    // Crowded shelves are refused often, so allow more rejects than the default for
    // long runs.
    #![proptest_config(ProptestConfig {
        max_global_rejects: 100_000,
        ..ProptestConfig::default()
    })]

    #[test]
    fn every_carcass_is_well_formed(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        over_sides in any::<bool>(),
        back in 0u8..3,
        confirmat in any::<bool>(),
        fixed in proptest::collection::vec(0i64..=1000, 0..3),
        adjustable in proptest::collection::vec(0i64..=1000, 0..3),
    ) {
        let p = params(width, height, depth, over_sides, back, confirmat, &fixed, &adjustable);
        let Some(piece) = build(&p) else {
            return Err(TestCaseError::reject("shelves landed too close together"));
        };
        let outer = Aabb::from_corners(Vec3::ZERO, Vec3::mm(width, depth, height));

        // The back panel of a grooved carcass reaches into the grooves, but every
        // part still lies inside the overall box.
        for part in &piece.parts {
            prop_assert!(outer.contains(&part.bounds), "part {} leaves the carcass", part.label);
            for axis in Axis::ALL {
                prop_assert!(part.bounds.extent(axis) > Length::ZERO, "part {} is flat", part.label);
            }
        }

        // Labels are unique.
        let labels: BTreeSet<&str> = piece.parts.iter().map(|p| p.label.as_str()).collect();
        prop_assert_eq!(labels.len(), piece.parts.len());

        // Every connection points at real parts, and every part is connected.
        let mut connected = BTreeSet::new();
        for c in &piece.connections {
            prop_assert!(piece.part(c.host).is_some());
            prop_assert!(piece.part(c.guest).is_some());
            prop_assert_ne!(c.host, c.guest);
            connected.insert(c.host);
            connected.insert(c.guest);
        }
        prop_assert_eq!(connected.len(), piece.parts.len());

        // Sides, top and bottom never overlap each other.
        let frame: Vec<_> = piece
            .parts
            .iter()
            .filter(|p| matches!(p.role, Role::Side | Role::Top | Role::Bottom))
            .collect();
        for (i, a) in frame.iter().enumerate() {
            for b in &frame[i + 1..] {
                prop_assert!(!a.bounds.overlaps(&b.bounds), "{} overlaps {}", a.label, b.label);
            }
        }

        // The same inputs always give the same piece.
        prop_assert_eq!(build(&p), Some(piece));
    }
}
