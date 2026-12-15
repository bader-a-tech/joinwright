//! The carcass template: two sides, a top, a bottom, an optional back and shelves.

use super::base::{self, Base, BaseLayout};
use super::builder::Builder;
use super::fronts::{self, Fronts};
use super::{Crowding, TemplateError};
use crate::catalog::{Catalog, MAX_LENGTH, Rules};
use crate::connection::Joint;
use crate::geometry::{Axis, Vec3};
use crate::hardware::{HardwareId, HardwareKind};
use crate::material::{EdgeBandId, MaterialId};
use crate::part::Role;
use crate::piece::{Piece, PieceId};
use crate::units::Length;
use serde::{Deserialize, Serialize};

/// How the top and bottom meet the sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TopBottomStyle {
    /// Top and bottom sit between the sides, and the sides run the full height. The
    /// usual choice for wall and base cabinets.
    BetweenSides,
    /// Top and bottom run the full width, and the sides sit between them, so the top
    /// and bottom edges show at the sides.
    OverSides,
}

/// The back of the carcass, chosen by `style`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "style", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackStyle {
    /// No back panel.
    Open,
    /// A thin panel, such as "hdf-3", that slides into grooves in the sides, top and
    /// bottom near the rear edge. Shelves stop in front of it. The carcass material
    /// must be thick enough to take the groove.
    Grooved {
        /// Catalog material of the back panel, usually a thin board such as "hdf-3".
        material: MaterialId,
    },
    /// A panel screwed over the rear edges, covering the full width and height. The
    /// box gets shallower by the back's thickness, so `depth` stays the overall depth.
    Applied {
        /// Catalog material of the back panel, usually a thin board such as "hdf-3".
        material: MaterialId,
        /// Catalog screw that fixes the back; it must be longer than the back is thick.
        screw: HardwareId,
    },
}

/// The fittings that join the sides to the top, bottom and fixed shelves, chosen by `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Connector {
    /// Knock-down cam locks paired with wooden dowels. Nothing shows on the outside,
    /// and the cam housings need open space in front of them.
    CamDowel {
        /// Catalog cam lock, such as "cam-15". The board must lie in its thickness range.
        cam: HardwareId,
        /// Catalog dowel, such as "dowel-8x30".
        dowel: HardwareId,
    },
    /// One-piece confirmat screws driven through the outer panel into the edge of the
    /// panel it joins. Strong and simple, but the screw heads show on the outside.
    Confirmat {
        /// Catalog confirmat screw, such as "confirmat-7x50". The board must lie in its
        /// thickness range.
        screw: HardwareId,
    },
}

/// A carcass: two sides, a top, a bottom, an optional back and shelves. Every length
/// is in millimeters, measured from the carcass's own origin: x runs across the
/// width from the left side, y runs from the front edge toward the back, and z runs
/// up from the floor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CarcassParams {
    /// Outside width of the carcass in millimeters, side to side. At least twice the
    /// board thickness plus 100, and at most 10000.
    pub width: Length,
    /// Outside height of the carcass in millimeters, floor to top. At least twice the
    /// board thickness plus 100, and at most 10000.
    pub height: Length,
    /// Outside depth of the carcass in millimeters, front edge to back face, including
    /// an applied back. At least 100, and more with a back, and at most 10000.
    pub depth: Length,
    /// Catalog material of the sides, top, bottom and shelves, such as
    /// "melamine-white-18". Its thickness is the board thickness every other rule uses.
    pub material: MaterialId,
    /// Whether the top and bottom sit between the sides or over them.
    pub top_bottom: TopBottomStyle,
    /// The back panel, if any.
    pub back: BackStyle,
    /// The fittings that join the sides to the top, bottom and fixed shelves.
    pub connector: Connector,
    /// Catalog edge band, such as "pvc-2", for the front edge of every panel except
    /// the back. Leave it out or set it to null for no banding.
    #[serde(default)]
    pub front_edge_band: Option<EdgeBandId>,
    /// Heights of fixed shelf undersides above the floor, in millimeters, in any order.
    /// Each must lie between the top face of the bottom (the board thickness, plus the
    /// plinth or leg height with a base) and the height minus two board thicknesses.
    /// Fixed shelves are joined with the connector, so they may not crowd each other,
    /// the top, the bottom or their fittings. At most 50 of them.
    #[serde(default)]
    pub fixed_shelves: Vec<Length>,
    /// Requested heights of adjustable shelf undersides above the floor, in millimeters,
    /// at most 50 of them.
    /// Each request must lie between the top face of the bottom and the height minus
    /// two board thicknesses, then snaps to the nearest pin row of the catalog's System 32 grid
    /// (rows every 32 mm in the built-in catalog). The snapped row must not be above
    /// the height minus two board thicknesses either, and no two shelves may snap to the
    /// same row. The shelves rest on `shelf_pin` and are shorter than the inside width
    /// by the catalog's shelf clearance at each end, so with adjustable shelves the width
    /// must be at least two board thicknesses, two clearances and 100 (2 x 18 + 2 x 1 +
    /// 100 = 138 for an 18 mm board in the built-in catalog).
    #[serde(default)]
    pub adjustable_shelves: Vec<Length>,
    /// Catalog shelf pin that carries the adjustable shelves. Defaults to "shelf-pin-5"
    /// and is only used when there are adjustable shelves.
    #[serde(default = "default_shelf_pin")]
    pub shelf_pin: HardwareId,
    /// What the carcass stands on: a plinth or legs. Leave it out or set it to null to
    /// stand it on the floor. With a base, `height` is still the overall height from the
    /// floor, and every shelf height is still measured from the floor.
    #[serde(default)]
    pub base: Option<Base>,
    /// Doors (and later drawers) across the front of the carcass, stacked from the top
    /// of the base (or the floor) up to the top. Leave it out or set it to null for an
    /// open carcass.
    #[serde(default)]
    pub fronts: Option<Fronts>,
}

fn default_shelf_pin() -> HardwareId {
    HardwareId::new("shelf-pin-5")
}

/// Smallest inside width or height the template accepts.
pub(super) const MIN_OPENING: Length = Length::mm(100);
const MIN_DEPTH: Length = Length::mm(100);

/// The most fixed shelves, and separately the most adjustable shelves, one carcass
/// can have. With `MAX_LENGTH` this bounds the holes in a side, whose pairwise checks
/// are the slowest part of building and checking a piece.
pub const MAX_SHELVES: usize = 50;

enum BackLayout {
    Open,
    Grooved {
        material: MaterialId,
        thickness: Length,
    },
    Applied {
        material: MaterialId,
        thickness: Length,
        screw: HardwareId,
    },
}

pub(super) fn build(
    p: &CarcassParams,
    id: PieceId,
    name: &str,
    catalog: &Catalog,
) -> Result<Piece, TemplateError> {
    check_limits(p)?;
    let rules = &catalog.rules;
    let t = material_thickness(&p.material, catalog)?;
    let joint = connector_joint(&p.connector, catalog)?;
    if let Some(band) = &p.front_edge_band
        && catalog.edge_band(band).is_none()
    {
        return Err(TemplateError::UnknownEdgeBand(band.0.clone()));
    }
    check_size(p, t)?;
    let back = back_layout(&p.back, catalog)?;
    check_back_fits(&back, p, t, rules)?;
    check_board_fits(p, t, catalog)?;
    let base = base::layout(p, t, catalog)?;

    let (w, h, d) = (p.width, p.height, p.depth);
    let zero = Length::ZERO;
    let box_depth = match &back {
        BackLayout::Applied { thickness, .. } => d - *thickness,
        _ => d,
    };
    let shelf_depth = match &back {
        BackLayout::Grooved { thickness, .. } => {
            d - rules.back_groove_setback - *thickness - rules.back_groove_extra_width
        }
        _ => box_depth,
    };

    // The box starts at `floor`, on the floor or on the legs, and its bottom panel at
    // `bottom_z`, which a plinth raises. Shelves are measured from the floor.
    let floor = base.floor();
    let bottom_z = base.bottom();

    // Shelves. `low` is the top face of the bottom panel; `high` is the highest
    // shelf underside that still leaves room for the shelf below the top.
    let low = bottom_z + t;
    let high = h - t - t;
    for (index, &z) in p.fixed_shelves.iter().enumerate() {
        if !(low..=high).contains(&z) {
            return Err(TemplateError::ShelfOutsideOpening {
                index,
                height: z,
                low,
                high,
            });
        }
    }
    let mut fixed = p.fixed_shelves.clone();
    fixed.sort();

    let mut snapped = Vec::new();
    let mut pin_hole = Length::ZERO;
    if !p.adjustable_shelves.is_empty() {
        let min = t * 2 + rules.shelf_clearance * 2 + MIN_OPENING;
        if p.width < min {
            return Err(TemplateError::TooSmall {
                dimension: "width",
                min,
                actual: p.width,
            });
        }
        pin_hole = shelf_pin_hole(&p.shelf_pin, catalog)?;
        let pin_radius = pin_hole / 2;
        for (index, &requested) in p.adjustable_shelves.iter().enumerate() {
            let error = TemplateError::AdjustableShelfOutsideOpening {
                index,
                requested,
                low,
                high,
            };
            if !(low..=high).contains(&requested) {
                return Err(error);
            }
            let z = snap_to_pin_grid(requested, low, rules, pin_radius);
            if z > high {
                return Err(error);
            }
            snapped.push(z);
        }
    }
    let panels = horizontal_panels(p, t, bottom_z, &snapped);
    snapped.sort();
    if let Some(pair) = snapped.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(TemplateError::AdjustableShelvesShareRow { row: pair[0] });
    }
    check_shelf_room(p, t, &panels, pin_hole, catalog)?;
    check_housings_open(p, t, floor + (h - floor) / 2, &panels, catalog)?;
    let interior = fronts::Interior {
        zone_low: bottom_z,
        bottom_top: bottom_z + t,
        top_underside: h - t,
        bottom_reach: match p.top_bottom {
            TopBottomStyle::OverSides => fitting_reach(&p.connector, t, catalog)?.into_end,
            TopBottomStyle::BetweenSides => Length::ZERO,
        },
        board: t,
        shelf_depth,
        shelves: fixed.iter().chain(&snapped).copied().collect(),
    };
    let front_layout = fronts::check(p, &interior, catalog)?;

    let mut b = Builder::new(id, name, p.front_edge_band.clone());

    // Sides, bottom and top.
    let (side_z0, side_z1, panel_x0, panel_x1) = match p.top_bottom {
        TopBottomStyle::BetweenSides => (floor, h, t, w - t),
        TopBottomStyle::OverSides => (floor + t, h - t, zero, w),
    };
    let mat = &p.material;
    let left = b.panel(
        Role::Side,
        mat,
        Vec3::new(zero, zero, side_z0),
        Vec3::new(t, box_depth, side_z1),
        Axis::X,
        Some(Axis::Z),
    );
    let right = b.panel(
        Role::Side,
        mat,
        Vec3::new(w - t, zero, side_z0),
        Vec3::new(w, box_depth, side_z1),
        Axis::X,
        Some(Axis::Z),
    );
    let bottom = b.panel(
        Role::Bottom,
        mat,
        Vec3::new(panel_x0, zero, bottom_z),
        Vec3::new(panel_x1, box_depth, bottom_z + t),
        Axis::Z,
        Some(Axis::X),
    );
    let top = b.panel(
        Role::Top,
        mat,
        Vec3::new(panel_x0, zero, h - t),
        Vec3::new(panel_x1, box_depth, h),
        Axis::Z,
        Some(Axis::X),
    );

    match p.top_bottom {
        TopBottomStyle::BetweenSides => {
            for side in [left, right] {
                for panel in [bottom, top] {
                    b.connect(side, panel, joint.clone());
                }
            }
        }
        TopBottomStyle::OverSides => {
            for panel in [bottom, top] {
                for side in [left, right] {
                    b.connect(panel, side, joint.clone());
                }
            }
        }
    }

    // Back panel.
    match &back {
        BackLayout::Open => {}
        BackLayout::Grooved {
            material,
            thickness,
        } => {
            let reach = rules.back_groove_depth - rules.back_panel_clearance;
            let y1 = d - rules.back_groove_setback;
            let panel = b.panel(
                Role::Back,
                material,
                Vec3::new(t - reach, y1 - *thickness, bottom_z + t - reach),
                Vec3::new(w - t + reach, y1, h - t + reach),
                Axis::Y,
                Some(Axis::Z),
            );
            for host in [left, right, bottom, top] {
                b.connect(host, panel, Joint::BackGroove);
            }
        }
        BackLayout::Applied {
            material,
            thickness,
            screw,
        } => {
            let panel = b.panel(
                Role::Back,
                material,
                Vec3::new(zero, d - *thickness, floor),
                Vec3::new(w, d, h),
                Axis::Y,
                Some(Axis::Z),
            );
            for frame in [left, right, bottom, top] {
                b.connect(
                    panel,
                    frame,
                    Joint::BackScrews {
                        screw: screw.clone(),
                    },
                );
            }
        }
    }

    for z in fixed {
        let shelf = b.panel(
            Role::FixedShelf,
            mat,
            Vec3::new(t, zero, z),
            Vec3::new(w - t, shelf_depth, z + t),
            Axis::Z,
            Some(Axis::X),
        );
        for side in [left, right] {
            b.connect(side, shelf, joint.clone());
        }
    }

    if !snapped.is_empty() {
        let gap = rules.shelf_clearance;
        let pins = Joint::ShelfPins {
            pin: p.shelf_pin.clone(),
        };
        for z in snapped {
            let shelf = b.panel(
                Role::AdjustableShelf,
                mat,
                Vec3::new(t + gap, zero, z),
                Vec3::new(w - t - gap, shelf_depth, z + t),
                Axis::Z,
                Some(Axis::X),
            );
            for side in [left, right] {
                b.connect(side, shelf, pins.clone());
            }
        }
    }

    match &base {
        BaseLayout::None => {}
        BaseLayout::Plinth { height, setback } => {
            let plinth = b.panel(
                Role::Plinth,
                mat,
                Vec3::new(t, *setback, zero),
                Vec3::new(w - t, *setback + t, *height),
                Axis::Y,
                Some(Axis::X),
            );
            for side in [left, right] {
                b.connect(side, plinth, joint.clone());
            }
        }
        BaseLayout::Legs { leg, .. } => {
            let count = if w > rules.leg_middle_from { 6 } else { 4 };
            for _ in 0..count {
                b.connect(bottom, bottom, Joint::Leg { leg: leg.clone() });
            }
        }
    }

    if let Some(layout) = &front_layout {
        fronts::add(&mut b, layout, w, t, [left, right], rules);
    }

    Ok(b.finish())
}

pub(super) fn material_thickness(
    id: &MaterialId,
    catalog: &Catalog,
) -> Result<Length, TemplateError> {
    catalog
        .material(id)
        .map(|m| m.thickness)
        .ok_or_else(|| TemplateError::UnknownMaterial(id.0.clone()))
}

pub(super) fn hardware_kind<'a>(
    id: &HardwareId,
    catalog: &'a Catalog,
    expected: &'static str,
) -> Result<&'a HardwareKind, TemplateError> {
    let hardware = catalog
        .hardware(id)
        .ok_or_else(|| TemplateError::UnknownHardware(id.0.clone()))?;
    if hardware.kind.name() == expected {
        Ok(&hardware.kind)
    } else {
        Err(TemplateError::WrongHardwareKind {
            id: id.0.clone(),
            expected,
        })
    }
}

fn connector_joint(connector: &Connector, catalog: &Catalog) -> Result<Joint, TemplateError> {
    match connector {
        Connector::CamDowel { cam, dowel } => {
            hardware_kind(cam, catalog, "cam_lock")?;
            hardware_kind(dowel, catalog, "dowel")?;
            Ok(Joint::CamDowel {
                cam: cam.clone(),
                dowel: dowel.clone(),
            })
        }
        Connector::Confirmat { screw } => {
            hardware_kind(screw, catalog, "confirmat")?;
            Ok(Joint::Confirmat {
                screw: screw.clone(),
            })
        }
    }
}

fn back_layout(back: &BackStyle, catalog: &Catalog) -> Result<BackLayout, TemplateError> {
    Ok(match back {
        BackStyle::Open => BackLayout::Open,
        BackStyle::Grooved { material } => BackLayout::Grooved {
            material: material.clone(),
            thickness: material_thickness(material, catalog)?,
        },
        BackStyle::Applied { material, screw } => {
            let HardwareKind::Screw(spec) = hardware_kind(screw, catalog, "screw")? else {
                unreachable!("hardware_kind returned a screw");
            };
            let thickness = material_thickness(material, catalog)?;
            if spec.length <= thickness {
                return Err(TemplateError::ScrewTooShortForBack {
                    screw: screw.0.clone(),
                    length: spec.length,
                    thickness,
                });
            }
            BackLayout::Applied {
                material: material.clone(),
                thickness,
                screw: screw.clone(),
            }
        }
    })
}

/// Rejects backs that can't fit: a groove deeper than the board allows, or a carcass
/// too shallow for the back and a usable shelf.
fn check_back_fits(
    back: &BackLayout,
    p: &CarcassParams,
    t: Length,
    rules: &Rules,
) -> Result<(), TemplateError> {
    let min_depth = match back {
        BackLayout::Open => return Ok(()),
        BackLayout::Grooved { thickness, .. } => {
            let required = rules.back_groove_depth + rules.min_material_behind_hole;
            if t < required {
                return Err(TemplateError::TooThinForGroove {
                    thickness: t,
                    groove: rules.back_groove_depth,
                    required,
                });
            }
            rules.back_groove_setback + *thickness + rules.back_groove_extra_width + MIN_DEPTH
        }
        BackLayout::Applied { thickness, .. } => *thickness + MIN_DEPTH,
    };
    if p.depth < min_depth {
        return Err(TemplateError::TooSmall {
            dimension: "depth",
            min: min_depth,
            actual: p.depth,
        });
    }
    Ok(())
}

/// Rejects boards the fittings can't work in: outside a fitting's thickness range, or
/// too thin to keep material behind its deepest hole.
fn check_board_fits(p: &CarcassParams, t: Length, catalog: &Catalog) -> Result<(), TemplateError> {
    let behind = catalog.rules.min_material_behind_hole;
    let reject = |hardware: &HardwareId, reason: String| TemplateError::BoardDoesNotFit {
        hardware: hardware.0.clone(),
        thickness: t,
        reason,
    };
    match &p.connector {
        Connector::CamDowel { cam, dowel } => {
            if let HardwareKind::CamLock(spec) = hardware_kind(cam, catalog, "cam_lock")? {
                let (min, max) = (spec.min_board_thickness, spec.max_board_thickness);
                if !(min..=max).contains(&t) {
                    return Err(reject(
                        cam,
                        format!("it is outside the cam's {min} to {max} mm range"),
                    ));
                }
                if spec.bolt_face_hole_depth + behind > t || spec.housing_depth + behind > t {
                    return Err(reject(
                        cam,
                        format!("the cam holes would leave less than {behind} mm behind them"),
                    ));
                }
            }
            if let HardwareKind::Dowel(spec) = hardware_kind(dowel, catalog, "dowel")?
                && spec.face_hole_depth + behind > t
            {
                return Err(reject(
                    dowel,
                    format!("the dowel hole would leave less than {behind} mm behind it"),
                ));
            }
        }
        Connector::Confirmat { screw } => {
            if let HardwareKind::Confirmat(spec) = hardware_kind(screw, catalog, "confirmat")? {
                let (min, max) = (spec.min_board_thickness, spec.max_board_thickness);
                if !(min..=max).contains(&t) {
                    return Err(reject(
                        screw,
                        format!("it is outside the confirmat's {min} to {max} mm range"),
                    ));
                }
                if spec.screw_length <= t {
                    return Err(reject(
                        screw,
                        "the screw is too short to reach through the board".to_string(),
                    ));
                }
            }
        }
    }
    if !p.adjustable_shelves.is_empty()
        && let HardwareKind::ShelfPin(spec) = hardware_kind(&p.shelf_pin, catalog, "shelf_pin")?
        && spec.hole_depth + behind > t
    {
        return Err(reject(
            &p.shelf_pin,
            format!("the pin hole would leave less than {behind} mm behind it"),
        ));
    }
    Ok(())
}

/// The upper limits, checked before anything else. The connectors along a joint, and
/// so the holes in a side, grow with the depth, width and height, and the holes are
/// checked in pairs, so an unbounded carcass could keep the engine busy for minutes
/// or run it out of memory.
fn check_limits(p: &CarcassParams) -> Result<(), TemplateError> {
    for (dimension, actual) in [("width", p.width), ("height", p.height), ("depth", p.depth)] {
        if actual > MAX_LENGTH {
            return Err(TemplateError::TooLarge {
                dimension,
                max: MAX_LENGTH,
                actual,
            });
        }
    }
    for (kind, count) in [
        ("fixed", p.fixed_shelves.len()),
        ("adjustable", p.adjustable_shelves.len()),
    ] {
        if count > MAX_SHELVES {
            return Err(TemplateError::TooManyShelves {
                kind,
                max: MAX_SHELVES,
                count,
            });
        }
    }
    Ok(())
}

fn check_size(p: &CarcassParams, t: Length) -> Result<(), TemplateError> {
    let min = t * 2 + MIN_OPENING;
    for (dimension, actual) in [("width", p.width), ("height", p.height)] {
        if actual < min {
            return Err(TemplateError::TooSmall {
                dimension,
                min,
                actual,
            });
        }
    }
    if p.depth < MIN_DEPTH {
        return Err(TemplateError::TooSmall {
            dimension: "depth",
            min: MIN_DEPTH,
            actual: p.depth,
        });
    }
    Ok(())
}

fn shelf_pin_hole(id: &HardwareId, catalog: &Catalog) -> Result<Length, TemplateError> {
    match hardware_kind(id, catalog, "shelf_pin")? {
        HardwareKind::ShelfPin(spec) => Ok(spec.hole_diameter),
        _ => unreachable!("hardware_kind already checked the kind"),
    }
}

/// Where a fixed joint's fittings sit on a side, as distances.
struct Reach {
    /// From the middle of a panel joined to the side's face, up and down.
    across: Length,
    /// Into the end of a side that sits between the top and bottom.
    into_end: Length,
    /// The part of that end the fittings open onto the side's inside face, measured
    /// from the end, if any. A cam housing does; a confirmat pilot hole does not.
    open_at_end: Option<(Length, Length)>,
}

fn fitting_reach(
    connector: &Connector,
    t: Length,
    catalog: &Catalog,
) -> Result<Reach, TemplateError> {
    Ok(match connector {
        Connector::CamDowel { cam, dowel } => {
            let (HardwareKind::CamLock(cam), HardwareKind::Dowel(dowel)) = (
                hardware_kind(cam, catalog, "cam_lock")?,
                hardware_kind(dowel, catalog, "dowel")?,
            ) else {
                unreachable!("hardware_kind already checked the kinds");
            };
            let housing = cam.housing_diameter / 2;
            Reach {
                across: cam.bolt_face_hole_diameter.max(dowel.diameter) / 2,
                into_end: (cam.housing_setback + housing).max(dowel.edge_hole_depth),
                open_at_end: Some((cam.housing_setback - housing, cam.housing_setback + housing)),
            }
        }
        Connector::Confirmat { screw } => {
            let HardwareKind::Confirmat(screw) = hardware_kind(screw, catalog, "confirmat")? else {
                unreachable!("hardware_kind already checked the kind");
            };
            Reach {
                across: screw.face_hole_diameter / 2,
                into_end: screw.screw_length - t + screw.edge_hole_extra,
                open_at_end: None,
            }
        }
    })
}

/// A range of height, from low to high.
type Span = (Length, Length);

fn overlap(a: Span, b: Span) -> Option<Span> {
    (a.0 < b.1 && b.0 < a.1).then(|| (a.0.max(b.0), a.1.min(b.1)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Bottom,
    Top,
    Fixed,
    Adjustable,
}

/// A horizontal panel: the bottom, the top or a shelf, by name and underside.
struct Panel {
    name: String,
    level: Level,
    z: Length,
}

/// The bottom, the top, the fixed shelves and the adjustable shelves, in that order.
/// `adjustable` holds adjustable shelf undersides snapped to the pin grid, in the
/// order they were requested, so names keep the requested index.
fn horizontal_panels(
    p: &CarcassParams,
    t: Length,
    bottom_z: Length,
    adjustable: &[Length],
) -> Vec<Panel> {
    let panel = |name: String, level, z| Panel { name, level, z };
    let mut panels = vec![
        panel("the bottom".to_string(), Level::Bottom, bottom_z),
        panel("the top".to_string(), Level::Top, p.height - t),
    ];
    for (index, &z) in p.fixed_shelves.iter().enumerate() {
        panels.push(panel(
            format!("fixed shelf {index} at {z} mm"),
            Level::Fixed,
            z,
        ));
    }
    for (index, &z) in adjustable.iter().enumerate() {
        let name = format!("adjustable shelf {index} at {z} mm on the pin grid");
        panels.push(panel(name, Level::Adjustable, z));
    }
    panels
}

/// What a horizontal panel takes up on the sides: the stretch of the inside face it
/// covers or needs open, and the stretch its holes are drilled in.
struct Band {
    face: Option<Span>,
    holes: Span,
}

fn side_band(panel: &Panel, p: &CarcassParams, t: Length, reach: &Reach, pin: Length) -> Band {
    let (z, h) = (panel.z, p.height);
    let over = p.top_bottom == TopBottomStyle::OverSides;
    match panel.level {
        Level::Bottom if over => Band {
            face: reach
                .open_at_end
                .map(|(near, far)| (z + t + near, z + t + far)),
            holes: (z + t, z + t + reach.into_end),
        },
        Level::Top if over => Band {
            face: reach
                .open_at_end
                .map(|(near, far)| (h - t - far, h - t - near)),
            holes: (h - t - reach.into_end, h - t),
        },
        Level::Adjustable => Band {
            face: Some((z - pin, z + t)),
            holes: (z - pin, z),
        },
        _ => {
            let middle = z + t / 2;
            Band {
                face: Some((z, z + t)),
                holes: (middle - reach.across, middle + reach.across),
            }
        }
    }
}

/// The smallest move of `b` up or down that clears both of its stretches from `a`'s.
fn nearest_clear_shift(a: &Band, b: &Band) -> Length {
    let mut pairs = vec![(a.holes, b.holes)];
    pairs.extend(a.face.zip(b.face));
    let blocked = |s: Length| pairs.iter().any(|&(x, y)| x.0 < y.1 + s && y.0 + s < x.1);
    let mut shifts: Vec<Length> = pairs
        .iter()
        .flat_map(|&(x, y)| [x.1 - y.0, x.0 - y.1])
        .collect();
    shifts.sort_by_key(|s| s.um().abs());
    shifts
        .into_iter()
        .find(|&s| !blocked(s))
        .expect("moving above every stretch clears them all")
}

/// Rejects shelves that crowd each other, the top or the bottom. Two panels may not
/// share any stretch of a side's inside face: they would collide, or one would cover
/// a cam housing or pin hole of the other. Nor may their holes share any stretch of
/// height, or they run into each other inside the side.
fn check_shelf_room(
    p: &CarcassParams,
    t: Length,
    panels: &[Panel],
    pin_hole: Length,
    catalog: &Catalog,
) -> Result<(), TemplateError> {
    let reach = fitting_reach(&p.connector, t, catalog)?;
    let bands: Vec<Band> = panels
        .iter()
        .map(|panel| side_band(panel, p, t, &reach, pin_hole))
        .collect();
    for (i, a) in bands.iter().enumerate() {
        for (j, b) in bands.iter().enumerate().skip(i + 1) {
            let faces = a.face.zip(b.face).and_then(|(x, y)| overlap(x, y));
            let (kind, (from, to)) = match (faces, overlap(a.holes, b.holes)) {
                (Some(span), _) => (Crowding::Faces, span),
                (None, Some(span)) => (Crowding::Fittings, span),
                (None, None) => continue,
            };
            return Err(TemplateError::ShelvesTooClose {
                first: panels[i].name.clone(),
                second: panels[j].name.clone(),
                kind,
                from,
                to,
                clear_at: panels[j].z + nearest_clear_shift(a, b),
            });
        }
    }
    Ok(())
}

/// Rejects panels that cover the cam housings in another panel's face. A horizontal
/// panel joined to the sides by cams has its housings in the face that looks toward
/// the middle of the carcass: its top face if its middle is at or below the middle
/// of the carcass box, `middle`, which leaves out any legs, and its underside
/// otherwise. The cams go in through that face, so no
/// other panel may come closer to it than the housing is deep.
fn check_housings_open(
    p: &CarcassParams,
    t: Length,
    middle: Length,
    panels: &[Panel],
    catalog: &Catalog,
) -> Result<(), TemplateError> {
    let Connector::CamDowel { cam, .. } = &p.connector else {
        return Ok(());
    };
    let HardwareKind::CamLock(cam) = hardware_kind(cam, catalog, "cam_lock")? else {
        unreachable!("hardware_kind already checked the kind");
    };
    let needed = cam.housing_depth;
    let between = p.top_bottom == TopBottomStyle::BetweenSides;
    for covered in panels {
        let holds_cams = match covered.level {
            Level::Bottom | Level::Top => between,
            Level::Fixed => true,
            Level::Adjustable => false,
        };
        if !holds_cams {
            continue;
        }
        let z = covered.z;
        // The face with the housings, and the stretch in front of it that stays clear.
        let (face, clear) = if z + t / 2 > middle {
            (z, (z - needed, z))
        } else {
            (z + t, (z + t, z + t + needed))
        };
        if let Some(by) = panels
            .iter()
            .find(|by| by.name != covered.name && overlap(clear, (by.z, by.z + t)).is_some())
        {
            return Err(TemplateError::HousingsCovered {
                covered: covered.name.clone(),
                by: by.name.clone(),
                face,
                needed,
            });
        }
    }
    Ok(())
}

/// Snaps a requested shelf underside to the nearest pin position. Pin hole centers
/// sit at `low + pin_grid_start + k * pitch`, and a shelf rests on top of its pins.
fn snap_to_pin_grid(requested: Length, low: Length, rules: &Rules, pin_radius: Length) -> Length {
    let base = low + rules.pin_grid_start + pin_radius;
    let pitch = rules.system32_pitch.um();
    let offset = (requested - base).um();
    let steps = if offset <= 0 {
        0
    } else {
        (offset + pitch / 2) / pitch
    };
    base + Length::from_um(steps * pitch)
}
