use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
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

prop_compose! {
    /// Carcass params over the ranges the compile test already trusts. Shelves go
    /// anywhere in the opening, so they often crowd each other, the top or the
    /// bottom. The template must refuse those rather than build them.
    fn carcass_params()(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        material in 0usize..2,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        confirmat in any::<bool>(),
        fixed in proptest::collection::vec(0i64..=1000, 0..3),
        adjustable in proptest::collection::vec(0i64..=1000, 0..3),
    ) -> CarcassParams {
        CarcassParams {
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
            base: None,
            fronts: None,
        }
    }
}

/// The compiled carcass, or a rejected case when the template refuses the params.
/// The template is allowed to refuse a combination; only accepted ones are checked.
fn accepted(params: CarcassParams, catalog: &Catalog) -> Result<Piece, TestCaseError> {
    let Ok(piece) = Template::Carcass(params).build(PieceId(0), "Prop", catalog) else {
        return Err(TestCaseError::reject("the template refused these params"));
    };
    Ok(compile(&piece, catalog).expect("an accepted carcass compiles"))
}

/// The space a cam needs in front of its housing: from the face the housing is
/// drilled in, out as far as the housing is deep, and as wide as it is across.
fn space_in_front(entry: Vec3, into: Axis, outward: bool, depth: Length, diameter: Length) -> Aabb {
    let radius = diameter / 2;
    let mut low = entry;
    let mut high = entry;
    for axis in Axis::ALL {
        let at = entry.get(axis);
        let (from, to) = if axis != into {
            (at - radius, at + radius)
        } else if outward {
            (at, at + depth)
        } else {
            (at - depth, at)
        };
        low = low.with(axis, from);
        high = high.with(axis, to);
    }
    Aabb::from_corners(low, high)
}

proptest! {
    // The template refuses many generated carcasses, so allow more rejects than the
    // default for long runs.
    #![proptest_config(ProptestConfig {
        max_global_rejects: 100_000,
        ..ProptestConfig::default()
    })]

    /// Every carcass the template accepts compiles and validates. The only issues a
    /// sound carcass may have depend on its size: a part larger than its sheet, or a
    /// shelf long enough to sag.
    #[test]
    fn every_accepted_carcass_validates(params in carcass_params()) {
        let catalog = Catalog::builtin();
        let piece = accepted(params, &catalog)?;
        let report = validate(&[piece], &catalog);
        prop_assert!(
            report
                .issues
                .iter()
                .all(|issue| matches!(issue.code, Code::PanelExceedsSheet | Code::ShelfSag)),
            "unexpected issues: {:?}",
            report.issues
        );
    }

    /// Checked apart from the template's own rules: no part of an accepted carcass
    /// sits in front of a cam housing, within the housing depth the catalog gives,
    /// so every cam can go in.
    #[test]
    fn every_cam_housing_is_open(params in carcass_params()) {
        let catalog = Catalog::builtin();
        let Some(HardwareKind::CamLock(cam)) =
            catalog.hardware(&HardwareId::new("cam-15")).map(|h| &h.kind)
        else {
            panic!("the built-in catalog has cam-15");
        };
        let piece = accepted(params, &catalog)?;
        for part in &piece.parts {
            for feature in &part.features {
                let Feature::Hole(hole) = feature else { continue };
                if hole.kind != HoleKind::CamHousing {
                    continue;
                }
                // The hole is drilled into the part, so the space in front of it lies
                // the other way.
                let outward = !hole.direction.is_positive();
                let space = space_in_front(
                    hole.entry,
                    hole.direction.axis(),
                    outward,
                    cam.housing_depth,
                    cam.housing_diameter,
                );
                for other in piece.parts.iter().filter(|other| other.id != part.id) {
                    prop_assert!(
                        !other.bounds.overlaps(&space),
                        "part {} covers the cam housing in part {} entering at {:?}",
                        other.label,
                        part.label,
                        hole.entry
                    );
                }
            }
        }
    }
}
