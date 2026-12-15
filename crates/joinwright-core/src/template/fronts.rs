//! Doors and drawer fronts across the front of a carcass.

use super::TemplateError;
use super::builder::Builder;
use super::carcass::{CarcassParams, hardware_kind, material_thickness};
use crate::catalog::{Catalog, Rules};
pub use crate::connection::HandleAt;
use crate::connection::Joint;
use crate::geometry::{Axis, Vec3};
use crate::hardware::{HardwareId, HardwareKind};
use crate::material::{EdgeBandId, MaterialId};
use crate::part::{PartId, Role};
use crate::units::Length;
use serde::{Deserialize, Serialize};

/// The fronts of a carcass: doors and drawers stacked from the bottom up, covering the
/// front of the carcass from the top of its base (the floor without a base) to its
/// top. Fronts overlay the carcass edges, with the catalog's front gap (3 mm in the
/// built-in catalog) around and between them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Fronts {
    /// Catalog material of the fronts. Leave it out to use the carcass material.
    #[serde(default)]
    pub material: Option<MaterialId>,
    /// Catalog edge band for all four edges of every front. Leave it out to use the
    /// carcass's `front_edge_band`.
    #[serde(default)]
    pub edge_band: Option<EdgeBandId>,
    /// Catalog handle for every front, such as "handle-bar-128". Leave it out for
    /// fronts that push to open. A drawer handle lies across the front; a door handle
    /// stands up beside the edge away from the hinges.
    #[serde(default)]
    pub handle: Option<HardwareId>,
    /// Where door handles go: near the top of the door (the default, for base units)
    /// or near the bottom (for wall units).
    #[serde(default)]
    pub handle_at: HandleAt,
    /// How fronts without a height share the space left: "graduated" (the default)
    /// makes each one lower than the one below it, "even" makes them the same.
    #[serde(default)]
    pub split: Split,
    /// Catalog hinge for the doors. Leave it out for "hinge-110".
    #[serde(default)]
    pub hinge: Option<HardwareId>,
    /// Listed from the bottom up: the first section is the lowest front, the last the
    /// highest. At least one. Sections with a height take it; the others share what is
    /// left. If every section has a height, any space left stays open above the top
    /// front.
    pub sections: Vec<Section>,
}

/// How fronts without a height share the space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Split {
    /// Each front is the catalog's `drawer_grading_percent` (120 in the built-in
    /// catalog) of the one above it, so the lowest is the tallest.
    #[default]
    Graduated,
    /// Every front is the same height.
    Even,
}

/// One section of fronts, chosen by `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Section {
    /// A door, or a pair of doors side by side, hung on cup hinges.
    Door {
        /// Which side the door hangs on, or a pair.
        doors: Doors,
        /// Height of the front in millimeters. Leave it out to share the space left.
        #[serde(default)]
        height: Option<Length>,
    },
    /// A drawer: a front screwed to a box on a pair of runners. The box is made of the
    /// catalog's drawer box board, with a bottom in grooves, and stands clear of the
    /// front by its top and bottom clearances.
    Drawer {
        /// Height of the front in millimeters. Leave it out to share the space left.
        #[serde(default)]
        height: Option<Length>,
        /// Catalog runner. Leave it out for the longest one that fits.
        #[serde(default)]
        runner: Option<HardwareId>,
    },
}

impl Section {
    fn height(&self) -> Option<Length> {
        match self {
            Section::Door { height, .. } | Section::Drawer { height, .. } => *height,
        }
    }
}

/// Which side a door hangs on, chosen by `hinged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "hinged", rename_all = "snake_case", deny_unknown_fields)]
pub enum Doors {
    /// One door hung on the left side.
    Left,
    /// One door hung on the right side.
    Right,
    /// Two doors meeting in the middle, each hung on its own side.
    Pair,
}

/// Where one front sits, from its lower edge to its upper edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrontSlot {
    pub low: Length,
    pub high: Length,
}

/// Stacks `sections` from the bottom up between `zone_low` and `zone_high`, with half
/// a front gap at each end of the zone and a whole gap between fronts. Sections with a
/// height take it. The others share what is left, rounded to whole millimeters from
/// the top down, with the lowest taking the rest: by `split`, either evenly or each
/// one `drawer_grading_percent` of the one above.
pub fn layout(
    zone_low: Length,
    zone_high: Length,
    sections: &[Section],
    split: Split,
    rules: &Rules,
) -> Result<Vec<FrontSlot>, TemplateError> {
    if sections.is_empty() {
        return Err(TemplateError::NoFrontSections);
    }
    let gap = rules.front_gap;
    let count = i64::try_from(sections.len()).expect("a carcass holds few fronts");
    let space = zone_high - zone_low - gap * count;
    let min = rules.min_front_size;
    let mut sized = Length::ZERO;
    for (index, section) in sections.iter().enumerate() {
        if let Some(height) = section.height() {
            if height < min {
                return Err(TemplateError::FrontTooSmall { index, height, min });
            }
            sized += height;
        }
    }
    if sized > space {
        return Err(TemplateError::FrontsDoNotFit { sized, space });
    }

    // Share the rest among the fronts without a height, from the top down.
    let mut heights: Vec<Option<Length>> = sections.iter().map(Section::height).collect();
    let open: Vec<usize> = (0..sections.len())
        .rev()
        .filter(|&i| heights[i].is_none())
        .collect();
    if let Some((&lowest, upper)) = open.split_last() {
        let rest = space - sized;
        let step = match split {
            Split::Graduated => f64::from(rules.drawer_grading_percent) / 100.0,
            Split::Even => 1.0,
        };
        let weights: Vec<f64> = (0..open.len())
            .map(|k| step.powi(i32::try_from(k).expect("a carcass holds few fronts")))
            .collect();
        let total: f64 = weights.iter().sum();
        let mut given = Length::ZERO;
        for (k, &index) in upper.iter().enumerate() {
            // A share of a length under 10 m, so the float is exact to well under a
            // micrometer before it is rounded to whole millimeters.
            let share = rest.um() as f64 * weights[k] / total / 1000.0;
            let height = Length::mm(share.round() as i64);
            heights[index] = Some(height);
            given += height;
        }
        heights[lowest] = Some(rest - given);
        for &index in &open {
            let height = heights[index].expect("every open front got a share");
            if height < min {
                return Err(TemplateError::FrontTooSmall { index, height, min });
            }
        }
    }

    let mut z = zone_low + gap / 2;
    Ok(heights
        .into_iter()
        .map(|height| {
            let low = z;
            let high = low + height.expect("every front has a height");
            z = high + gap;
            FrontSlot { low, high }
        })
        .collect())
}

/// How far in from each end of a drawer box front its two front screws go. A box
/// front longer than [`MIDDLE_SCREW_FROM`] gets a third screw in the middle.
pub const FRONT_SCREW_INSET: Length = Length::mm(50);

/// The box front length above which a drawer front gets a third screw.
pub const MIDDLE_SCREW_FROM: Length = Length::mm(600);

/// The inside of a carcass, as fronts and drawers see it.
pub(super) struct Interior {
    /// Where the fronts start: the top of the base, or the floor.
    pub zone_low: Length,
    /// The top face of the bottom panel.
    pub bottom_top: Length,
    /// The underside of the top panel.
    pub top_underside: Length,
    /// How far the bottom's connectors reach up into the sides above the bottom's top
    /// face: nothing when the bottom sits between the sides, and the depth of the
    /// pilot or cam housing in the sides' ends when it runs under them.
    pub bottom_reach: Length,
    /// The board thickness of the carcass.
    pub board: Length,
    /// How deep a shelf, and so a drawer, can reach from the front.
    pub shelf_depth: Length,
    /// Every fixed and adjustable shelf, as the height of its underside.
    pub shelves: Vec<Length>,
}

/// A drawer's box, checked.
struct DrawerBox {
    runner: HardwareId,
    length: Length,
    /// The gap the runner takes on each side of the box.
    clearance: Length,
    low: Length,
    high: Length,
}

enum Planned {
    Door { doors: Doors, slot: FrontSlot },
    Drawer { slot: FrontSlot, inside: DrawerBox },
}

/// Checked fronts, ready to build.
pub(super) struct FrontsLayout {
    material: MaterialId,
    thickness: Length,
    band: Option<EdgeBandId>,
    hinge: HardwareId,
    handle: Option<(HardwareId, HandleAt)>,
    box_material: MaterialId,
    box_board: Length,
    bottom_material: MaterialId,
    bottom_board: Length,
    fronts: Vec<Planned>,
}

/// Checks the fronts of `p` and lays them out from the top of the base to the top.
pub(super) fn check(
    p: &CarcassParams,
    inside: &Interior,
    catalog: &Catalog,
) -> Result<Option<FrontsLayout>, TemplateError> {
    let Some(f) = &p.fronts else {
        return Ok(None);
    };
    let rules = &catalog.rules;
    let material = f.material.clone().unwrap_or_else(|| p.material.clone());
    let thickness = material_thickness(&material, catalog)?;
    let band = f.edge_band.clone().or_else(|| p.front_edge_band.clone());
    if let Some(band) = &band
        && catalog.edge_band(band).is_none()
    {
        return Err(TemplateError::UnknownEdgeBand(band.0.clone()));
    }
    let hinge = f
        .hinge
        .clone()
        .unwrap_or_else(|| HardwareId::new("hinge-110"));
    let has_doors = f.sections.iter().any(|s| matches!(s, Section::Door { .. }));
    if has_doors {
        let HardwareKind::Hinge(spec) = hardware_kind(&hinge, catalog, "hinge")? else {
            unreachable!("hardware_kind already checked the kind");
        };
        if thickness < spec.min_door_thickness {
            return Err(TemplateError::DoorTooThin {
                hinge: hinge.0.clone(),
                thickness,
                min: spec.min_door_thickness,
            });
        }
    }
    let box_board = material_thickness(&rules.drawer_box_material, catalog)?;
    let bottom_board = material_thickness(&rules.drawer_bottom_material, catalog)?;

    let slots = layout(inside.zone_low, p.height, &f.sections, f.split, rules)?;
    let handle = match &f.handle {
        Some(id) => {
            let HardwareKind::Handle(spec) = hardware_kind(id, catalog, "handle")? else {
                unreachable!("hardware_kind already checked the kind");
            };
            let min = spec.centers + rules.handle_edge_distance * 2;
            for (index, (section, slot)) in f.sections.iter().zip(&slots).enumerate() {
                // A drawer handle lies across the front; a door handle stands up.
                let length = match section {
                    Section::Drawer { .. } => p.width - rules.front_gap,
                    Section::Door { .. } => slot.high - slot.low,
                };
                if length < min {
                    return Err(TemplateError::FrontTooSmallForHandle {
                        index,
                        handle: id.0.clone(),
                        length,
                        min,
                    });
                }
            }
            Some((id.clone(), f.handle_at))
        }
        None => None,
    };
    let mut fronts = Vec::new();
    for (index, (section, slot)) in f.sections.iter().zip(slots).enumerate() {
        let height = slot.high - slot.low;
        match section {
            Section::Door { doors, .. } => {
                let Some(count) = rules.hinge_count(height) else {
                    return Err(TemplateError::DoorTooTall {
                        index,
                        height,
                        max: rules.tallest_hinged_door(),
                    });
                };
                let min = min_hinged_height(count, rules);
                if height < min {
                    return Err(TemplateError::DoorTooShortForHinges { index, height, min });
                }
                fronts.push(Planned::Door {
                    doors: *doors,
                    slot,
                });
            }
            Section::Drawer { runner, .. } => {
                let inside =
                    drawer_box(index, slot, runner.as_ref(), p, inside, box_board, catalog)?;
                fronts.push(Planned::Drawer { slot, inside });
            }
        }
    }
    Ok(Some(FrontsLayout {
        material,
        thickness,
        band,
        hinge,
        handle,
        box_material: rules.drawer_box_material.clone(),
        box_board,
        bottom_material: rules.drawer_bottom_material.clone(),
        bottom_board,
        fronts,
    }))
}

/// Checks the box behind drawer `index`, whose front fills `slot`.
fn drawer_box(
    index: usize,
    slot: FrontSlot,
    named: Option<&HardwareId>,
    p: &CarcassParams,
    inside: &Interior,
    box_board: Length,
    catalog: &Catalog,
) -> Result<DrawerBox, TemplateError> {
    let rules = &catalog.rules;
    let max = inside.shelf_depth - rules.drawer_rear_clearance;
    let (runner, spec) = match named {
        Some(id) => {
            let HardwareKind::Runner(spec) = hardware_kind(id, catalog, "runner")? else {
                unreachable!("hardware_kind already checked the kind");
            };
            if spec.length > max {
                return Err(TemplateError::RunnerTooLong {
                    runner: id.0.clone(),
                    length: spec.length,
                    max,
                });
            }
            (id.clone(), spec)
        }
        None => {
            let runners = catalog.hardware.iter().filter_map(|h| match &h.kind {
                HardwareKind::Runner(spec) => Some((&h.id, spec)),
                _ => None,
            });
            let shortest = runners
                .clone()
                .map(|(_, spec)| spec.length)
                .min()
                .ok_or(TemplateError::NoRunnersInCatalog)?;
            let (id, spec) = runners
                .filter(|(_, spec)| spec.length <= max)
                .max_by_key(|(_, spec)| spec.length)
                .ok_or(TemplateError::NoRunnerFits { max, shortest })?;
            (id.clone(), spec)
        }
    };

    // The lowest box is raised, if it must be, so its runner holes stay clear of the
    // bottom's connectors in the sides.
    let clear = inside.bottom_top
        + inside.bottom_reach
        + rules.min_material_behind_hole
        + spec.carcass_hole_diameter / 2
        - spec.hole_height;
    let low = (slot.low.max(inside.bottom_top) + rules.drawer_box_bottom_clearance).max(clear);
    let high = (slot.high - rules.drawer_box_top_clearance)
        .min(inside.top_underside - rules.drawer_box_bottom_clearance);
    let min = spec.min_box_height.max(rules.system32_front_setback * 2);
    if high - low < min {
        return Err(TemplateError::DrawerBoxTooLow {
            index,
            height: high - low,
            min,
        });
    }
    // A shelf keeps the box's bottom clearance from it, above and below.
    let clearance = rules.drawer_box_bottom_clearance;
    if let Some(&shelf) = inside
        .shelves
        .iter()
        .find(|&&z| z < high + clearance && low < z + inside.board + clearance)
    {
        return Err(TemplateError::ShelfInDrawer {
            index,
            shelf,
            low,
            high,
            clearance,
        });
    }

    // The box front sits between the box sides, inside the runners.
    let spare = inside.board * 2 + spec.side_clearance * 2 + box_board * 2;
    let shortest_front = FRONT_SCREW_INSET * 2 + rules.system32_pitch;
    let width = p.width - rules.front_gap;
    let min = rules
        .min_front_size
        .max(shortest_front + spare - rules.front_gap);
    if width < min {
        return Err(TemplateError::DrawerTooNarrow { index, width, min });
    }
    Ok(DrawerBox {
        runner,
        length: spec.length,
        clearance: spec.side_clearance,
        low,
        high,
    })
}

/// The lowest door that fits `count` hinges: one `hinge_end_distance` from each end
/// and at least two pitches between hinges, so their plate holes stay apart.
fn min_hinged_height(count: u32, rules: &Rules) -> Length {
    rules.hinge_end_distance * 2 + rules.system32_pitch * 2 * i64::from(count.max(2) - 1)
}

/// Adds the fronts, bottom up, to a carcass `width` wide with boards `board` thick,
/// whose left and right sides are `sides`. Each door comes with its hinge joint, and
/// each drawer front with its box: side, side, front, back and bottom.
pub(super) fn add(
    b: &mut Builder,
    layout: &FrontsLayout,
    width: Length,
    board: Length,
    sides: [PartId; 2],
    rules: &Rules,
) {
    let half = rules.front_gap / 2;
    let y0 = -layout.thickness;
    let [left, right] = sides;
    let front = |b: &mut Builder, role: Role, x0: Length, x1: Length, slot: &FrontSlot| {
        let part = b.panel(
            role,
            &layout.material,
            Vec3::new(x0, y0, slot.low),
            Vec3::new(x1, Length::ZERO, slot.high),
            Axis::Y,
            Some(Axis::Z),
        );
        if let Some(band) = &layout.band {
            b.band_all_edges(part, band);
        }
        if let Some((handle, at)) = &layout.handle {
            let at = if role == Role::Door {
                *at
            } else {
                HandleAt::Top
            };
            b.connect(
                part,
                part,
                Joint::Handle {
                    handle: handle.clone(),
                    at,
                },
            );
        }
        part
    };
    for planned in &layout.fronts {
        match planned {
            Planned::Door { doors, slot } => {
                let middle = width / 2;
                let leaves: Vec<(Length, Length, PartId)> = match doors {
                    Doors::Left => vec![(half, width - half, left)],
                    Doors::Right => vec![(half, width - half, right)],
                    Doors::Pair => vec![
                        (half, middle - half, left),
                        (middle + half, width - half, right),
                    ],
                };
                for (x0, x1, side) in leaves {
                    let door = front(b, Role::Door, x0, x1, slot);
                    b.connect(
                        side,
                        door,
                        Joint::Hinge {
                            hinge: layout.hinge.clone(),
                        },
                    );
                }
            }
            Planned::Drawer { slot, inside } => {
                let drawer = front(b, Role::DrawerFront, half, width - half, slot);
                add_box(b, layout, inside, drawer, width, board, sides, rules);
            }
        }
    }
}

/// Adds the box behind `drawer` and its joints: runners to the carcass sides,
/// confirmats between the box parts, the bottom in grooves and the front screws.
#[allow(
    clippy::too_many_arguments,
    reason = "the box needs the whole carcass around it"
)]
fn add_box(
    b: &mut Builder,
    layout: &FrontsLayout,
    inside: &DrawerBox,
    drawer: PartId,
    width: Length,
    board: Length,
    sides: [PartId; 2],
    rules: &Rules,
) {
    let zero = Length::ZERO;
    let (low, high) = (inside.low, inside.high);
    let bt = layout.box_board;
    let x0 = board + inside.clearance;
    let x1 = width - board - inside.clearance;
    let length = inside.length;
    let mat = &layout.box_material;
    let plain = |b: &mut Builder, role, min: Vec3, max: Vec3, thick, grain| {
        let part = b.panel(role, mat, min, max, thick, Some(grain));
        b.unband(part);
        part
    };
    let left = plain(
        b,
        Role::DrawerSide,
        Vec3::new(x0, zero, low),
        Vec3::new(x0 + bt, length, high),
        Axis::X,
        Axis::Y,
    );
    let right = plain(
        b,
        Role::DrawerSide,
        Vec3::new(x1 - bt, zero, low),
        Vec3::new(x1, length, high),
        Axis::X,
        Axis::Y,
    );
    let box_front = plain(
        b,
        Role::DrawerBoxFront,
        Vec3::new(x0 + bt, zero, low),
        Vec3::new(x1 - bt, bt, high),
        Axis::Y,
        Axis::X,
    );
    let box_back = plain(
        b,
        Role::DrawerBoxBack,
        Vec3::new(x0 + bt, length - bt, low),
        Vec3::new(x1 - bt, length, high),
        Axis::Y,
        Axis::X,
    );
    let reach = rules.back_groove_depth - rules.back_panel_clearance;
    let floor = low + rules.drawer_bottom_setback;
    let bottom = b.panel(
        Role::DrawerBottom,
        &layout.bottom_material,
        Vec3::new(x0 + bt - reach, bt - reach, floor),
        Vec3::new(
            x1 - bt + reach,
            length - bt + reach,
            floor + layout.bottom_board,
        ),
        Axis::Z,
        None,
    );
    b.unband(bottom);

    let [carcass_left, carcass_right] = sides;
    let runner = Joint::Runner {
        runner: inside.runner.clone(),
    };
    b.connect(carcass_left, left, runner.clone());
    b.connect(carcass_right, right, runner);
    let confirmat = Joint::Confirmat {
        screw: rules.drawer_box_screw.clone(),
    };
    for side in [left, right] {
        for end in [box_front, box_back] {
            b.connect(side, end, confirmat.clone());
        }
    }
    for host in [left, right, box_front, box_back] {
        b.connect(host, bottom, Joint::BackGroove);
    }
    b.connect(
        box_front,
        drawer,
        Joint::FrontScrews {
            screw: rules.drawer_front_screw.clone(),
        },
    );
}
