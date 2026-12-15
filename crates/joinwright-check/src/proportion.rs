//! Proportions that work but wear badly: shelves that sag under load and fronts too
//! wide to stay flat or open well. These are warnings, so the design is kept.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Axis;
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;

pub(crate) fn check(piece: &Piece, catalog: &Catalog, issues: &mut Vec<Issue>) {
    let rules = &catalog.rules;
    for part in &piece.parts {
        match part.role {
            Role::FixedShelf | Role::AdjustableShelf => shelf_sag(piece, part, catalog, issues),
            Role::Door => {
                let width = part.bounds.extent(Axis::X);
                if width > rules.max_door_width {
                    issues.push(Issue::warning(
                        Code::DoorTooWide,
                        piece,
                        &[&part.label],
                        format!(
                            "door {} is {width} mm wide, more than the {} mm a door stays flat and swings well at; use a pair of doors or make the carcass narrower",
                            part.label, rules.max_door_width
                        ),
                    ));
                }
            }
            Role::DrawerFront => {
                let width = part.bounds.extent(Axis::X);
                if width > rules.max_drawer_width {
                    issues.push(Issue::warning(
                        Code::DrawerTooWide,
                        piece,
                        &[&part.label],
                        format!(
                            "drawer front {} is {width} mm wide, more than the {} mm a drawer runs smoothly at; make the carcass narrower or split it in two",
                            part.label, rules.max_drawer_width
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
}

/// The sag in the middle of a shelf resting on its two ends, under the catalog's even
/// load: 5 p L⁴ / (384 E I) for a strip a millimeter wide, where I = t³ / 12.
fn shelf_sag(piece: &Piece, part: &Part, catalog: &Catalog, issues: &mut Vec<Issue>) {
    let Some(material) = catalog.material(&part.material) else {
        return;
    };
    let rules = &catalog.rules;
    let length = part.bounds.extent(Axis::X);
    let mm = |l: Length| l.um() as f64 / 1000.0;
    let span = mm(length);
    let thickness = mm(part.thickness());
    let load = f64::from(rules.shelf_load_n_per_m2) / 1e6;
    let modulus = f64::from(material.elastic_modulus_mpa);
    let sag = 5.0 * load * span.powi(4) * 12.0 / (384.0 * modulus * thickness.powi(3));
    let limit = span / f64::from(rules.max_sag_ratio);
    if sag > limit {
        issues.push(Issue::warning(
            Code::ShelfSag,
            piece,
            &[&part.label],
            format!(
                "shelf {} spans {length} mm and sags about {sag:.1} mm under {} N/m², more than the {limit:.1} mm (1/{} of its span) a shelf should; add a fixed shelf or divider to shorten it, use a stiffer or thicker board, or make the carcass narrower",
                part.label, rules.shelf_load_n_per_m2, rules.max_sag_ratio
            ),
        ));
    }
}
