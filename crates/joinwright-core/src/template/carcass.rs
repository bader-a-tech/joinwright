//! The carcass template: two sides, a top, a bottom, an optional back and shelves.

use super::TemplateError;
use crate::catalog::{Catalog, Rules};
use crate::connection::{Connection, ConnectionId, Joint};
use crate::geometry::{Aabb, Axis, Direction, Vec3};
use crate::hardware::{HardwareId, HardwareKind};
use crate::label::label_for_index;
use crate::material::{EdgeBandId, MaterialId};
use crate::part::{Part, PartId, Role};
use crate::piece::{Piece, PieceId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopBottomStyle {
    /// Top and bottom sit between the sides, and the sides run full height.
    BetweenSides,
    /// Top and bottom run full width, and the sides sit between them.
    OverSides,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "style", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackStyle {
    Open,
    /// A thin panel that slides into grooves in the sides, top and bottom.
    Grooved {
        material: MaterialId,
    },
    /// A panel screwed over the rear edges. The box gets shallower by its thickness.
    Applied {
        material: MaterialId,
        screw: HardwareId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Connector {
    CamDowel { cam: HardwareId, dowel: HardwareId },
    Confirmat { screw: HardwareId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarcassParams {
    pub width: Length,
    pub height: Length,
    pub depth: Length,
    pub material: MaterialId,
    pub top_bottom: TopBottomStyle,
    pub back: BackStyle,
    pub connector: Connector,
    #[serde(default)]
    pub front_edge_band: Option<EdgeBandId>,
    /// Heights of fixed shelf undersides above the floor.
    #[serde(default)]
    pub fixed_shelves: Vec<Length>,
    /// Requested heights of adjustable shelf undersides. Each snaps to the nearest pin position.
    #[serde(default)]
    pub adjustable_shelves: Vec<Length>,
    #[serde(default = "default_shelf_pin")]
    pub shelf_pin: HardwareId,
}

fn default_shelf_pin() -> HardwareId {
    HardwareId::new("shelf-pin-5")
}

/// Smallest inside width or height the template accepts.
const MIN_OPENING: Length = Length::mm(100);
const MIN_DEPTH: Length = Length::mm(100);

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

    // Shelves. `low` is the top face of the bottom panel; `high` is the highest
    // shelf underside that still leaves room for the shelf below the top.
    let low = t;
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
    let requested_order = snapped.clone();
    snapped.sort();
    if let Some(pair) = snapped.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(TemplateError::AdjustableShelvesShareRow { row: pair[0] });
    }
    check_shelf_room(p, t, &requested_order, pin_hole, catalog)?;
    check_housings_open(p, t, &requested_order, catalog)?;

    let mut b = Builder::new(id, name, p.front_edge_band.clone());

    // Sides, bottom and top.
    let (side_z0, side_z1, panel_x0, panel_x1) = match p.top_bottom {
        TopBottomStyle::BetweenSides => (zero, h, t, w - t),
        TopBottomStyle::OverSides => (t, h - t, zero, w),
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
        Vec3::new(panel_x0, zero, zero),
        Vec3::new(panel_x1, box_depth, t),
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
                Vec3::new(t - reach, y1 - *thickness, t - reach),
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
                Vec3::new(zero, d - *thickness, zero),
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

    Ok(b.finish())
}

fn material_thickness(id: &MaterialId, catalog: &Catalog) -> Result<Length, TemplateError> {
    catalog
        .material(id)
        .map(|m| m.thickness)
        .ok_or_else(|| TemplateError::UnknownMaterial(id.0.clone()))
}

fn hardware_kind<'a>(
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

/// A range of height on the sides, from low to high.
type Span = (Length, Length);

/// What a horizontal panel takes up on the sides: the stretch of the inside face it
/// covers or needs open, and the stretch its holes are drilled in.
struct Band {
    name: String,
    face: Option<Span>,
    holes: Span,
}

fn overlap(a: Span, b: Span) -> Option<Span> {
    (a.0 < b.1 && b.0 < a.1).then(|| (a.0.max(b.0), a.1.min(b.1)))
}

/// Rejects shelves that crowd each other, the top or the bottom. Two panels may not
/// share any stretch of a side's inside face, or panels collide, a shelf covers a cam
/// housing or a pin hole, or pin holes open into another panel's end. Nor may their
/// holes share any stretch of height, or they run into each other inside the side.
/// `snapped` holds adjustable shelf heights in the order they were requested.
fn check_shelf_room(
    p: &CarcassParams,
    t: Length,
    snapped: &[Length],
    pin_hole: Length,
    catalog: &Catalog,
) -> Result<(), TemplateError> {
    let reach = fitting_reach(&p.connector, t, catalog)?;
    let joined = |name: String, z: Length| {
        let middle = z + t / 2;
        Band {
            name,
            face: Some((z, z + t)),
            holes: (middle - reach.across, middle + reach.across),
        }
    };
    let h = p.height;
    let mut bands = match p.top_bottom {
        TopBottomStyle::BetweenSides => vec![
            joined("the bottom".to_string(), Length::ZERO),
            joined("the top".to_string(), h - t),
        ],
        TopBottomStyle::OverSides => vec![
            Band {
                name: "the bottom".to_string(),
                face: reach.open_at_end.map(|(near, far)| (t + near, t + far)),
                holes: (t, t + reach.into_end),
            },
            Band {
                name: "the top".to_string(),
                face: reach
                    .open_at_end
                    .map(|(near, far)| (h - t - far, h - t - near)),
                holes: (h - t - reach.into_end, h - t),
            },
        ],
    };
    for (index, &z) in p.fixed_shelves.iter().enumerate() {
        bands.push(joined(format!("fixed shelf {index} at {z} mm"), z));
    }
    for (index, &z) in snapped.iter().enumerate() {
        bands.push(Band {
            name: format!("adjustable shelf {index} at {z} mm on the pin grid"),
            face: Some((z - pin_hole, z + t)),
            holes: (z - pin_hole, z),
        });
    }
    for (i, a) in bands.iter().enumerate() {
        for b in &bands[i + 1..] {
            let faces = a.face.zip(b.face).and_then(|(x, y)| overlap(x, y));
            if let Some((from, to)) = faces.or_else(|| overlap(a.holes, b.holes)) {
                return Err(TemplateError::ShelvesTooClose {
                    first: a.name.clone(),
                    second: b.name.clone(),
                    from,
                    to,
                });
            }
        }
    }
    Ok(())
}

/// Rejects panels that cover the cam housings in another panel's face. A horizontal
/// panel joined to the sides by cams has its housings in the face that looks toward
/// the middle of the carcass: its top face if it sits in the lower half, its
/// underside otherwise. The cams go in through that face, so no other panel may come
/// closer to it than the housing is deep. `snapped` holds adjustable shelf heights in
/// the order they were requested.
fn check_housings_open(
    p: &CarcassParams,
    t: Length,
    snapped: &[Length],
    catalog: &Catalog,
) -> Result<(), TemplateError> {
    let Connector::CamDowel { cam, .. } = &p.connector else {
        return Ok(());
    };
    let HardwareKind::CamLock(cam) = hardware_kind(cam, catalog, "cam_lock")? else {
        unreachable!("hardware_kind already checked the kind");
    };
    let needed = cam.housing_depth;
    let h = p.height;
    let middle = h / 2;

    // Every horizontal panel, by name and underside, and whether it holds cams.
    let between = p.top_bottom == TopBottomStyle::BetweenSides;
    let mut panels = vec![
        ("the bottom".to_string(), Length::ZERO, between),
        ("the top".to_string(), h - t, between),
    ];
    for (index, &z) in p.fixed_shelves.iter().enumerate() {
        panels.push((format!("fixed shelf {index} at {z} mm"), z, true));
    }
    for (index, &z) in snapped.iter().enumerate() {
        panels.push((
            format!("adjustable shelf {index} at {z} mm on the pin grid"),
            z,
            false,
        ));
    }

    for (covered, z, holds_cams) in &panels {
        if !holds_cams {
            continue;
        }
        // The stretch in front of the housings that must stay clear.
        let (face, clear) = if *z + t / 2 > middle {
            (*z, (*z - needed, *z))
        } else {
            (*z + t, (*z + t, *z + t + needed))
        };
        for (by, other, _) in &panels {
            if by != covered && *other < clear.1 && clear.0 < *other + t {
                return Err(TemplateError::HousingsCovered {
                    covered: covered.clone(),
                    by: by.clone(),
                    face,
                    needed,
                });
            }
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

/// Collects parts and connections in a fixed order, so labels are deterministic.
struct Builder {
    id: PieceId,
    name: String,
    front_band: Option<EdgeBandId>,
    parts: Vec<Part>,
    connections: Vec<Connection>,
}

impl Builder {
    fn new(id: PieceId, name: &str, front_band: Option<EdgeBandId>) -> Self {
        Builder {
            id,
            name: name.to_string(),
            front_band,
            parts: Vec::new(),
            connections: Vec::new(),
        }
    }

    /// Adds a panel spanning `a`, the minimum corner, to `b`, the maximum corner.
    /// The front edge band goes on the -Y edge, which exists unless the board's
    /// thickness runs along Y.
    fn panel(
        &mut self,
        role: Role,
        material: &MaterialId,
        a: Vec3,
        b: Vec3,
        thickness_axis: Axis,
        grain_axis: Option<Axis>,
    ) -> PartId {
        assert!(
            a.x <= b.x && a.y <= b.y && a.z <= b.z,
            "{role:?} panel has reversed corners {a:?} and {b:?}"
        );
        let index = self.parts.len();
        let id = PartId(index as u32);
        let mut edge_banding = BTreeMap::new();
        if thickness_axis != Axis::Y
            && let Some(band) = &self.front_band
        {
            edge_banding.insert(Direction::NegY, band.clone());
        }
        self.parts.push(Part {
            id,
            label: label_for_index(index),
            role,
            material: material.clone(),
            bounds: Aabb::from_corners(a, b),
            thickness_axis,
            grain_axis,
            edge_banding,
            features: Vec::new(),
        });
        id
    }

    fn connect(&mut self, host: PartId, guest: PartId, joint: Joint) {
        let id = ConnectionId(self.connections.len() as u32);
        self.connections.push(Connection {
            id,
            host,
            guest,
            joint,
        });
    }

    fn finish(self) -> Piece {
        Piece {
            id: self.id,
            name: self.name,
            parts: self.parts,
            connections: self.connections,
        }
    }
}
