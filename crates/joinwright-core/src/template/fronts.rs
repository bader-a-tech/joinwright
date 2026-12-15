//! Doors and drawer fronts across the front of a carcass.

use super::TemplateError;
use super::builder::Builder;
use super::carcass::{CarcassParams, hardware_kind, material_thickness};
use crate::catalog::{Catalog, Rules};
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
    /// Catalog handle, such as "handle-bar-128". Leave it out for push to open fronts.
    /// This build can't fit handles yet and refuses one.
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
    /// The sections from the bottom up, at least one. Sections with a height take it;
    /// the others share what is left. If every section has a height, any space left
    /// stays open above the top front.
    pub sections: Vec<Section>,
}

/// Where door handles go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HandleAt {
    #[default]
    Top,
    Bottom,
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
    /// A drawer. This build can't make drawers yet and refuses one.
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

/// Checked fronts, ready to build.
pub(super) struct FrontsLayout {
    material: MaterialId,
    thickness: Length,
    band: Option<EdgeBandId>,
    hinge: HardwareId,
    fronts: Vec<(Section, FrontSlot)>,
}

/// Checks the fronts of `p` and lays them out from `zone_low` to the top.
pub(super) fn check(
    p: &CarcassParams,
    zone_low: Length,
    catalog: &Catalog,
) -> Result<Option<FrontsLayout>, TemplateError> {
    let Some(f) = &p.fronts else {
        return Ok(None);
    };
    if f.sections
        .iter()
        .any(|s| matches!(s, Section::Drawer { .. }))
    {
        return Err(TemplateError::NotYetSupported { feature: "drawers" });
    }
    if f.handle.is_some() {
        return Err(TemplateError::NotYetSupported { feature: "handles" });
    }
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
    let slots = layout(zone_low, p.height, &f.sections, f.split, rules)?;
    for (index, slot) in slots.iter().enumerate() {
        let height = slot.high - slot.low;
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
    }
    Ok(Some(FrontsLayout {
        material,
        thickness,
        band,
        hinge,
        fronts: f.sections.iter().cloned().zip(slots).collect(),
    }))
}

/// The lowest door that fits `count` hinges: one `hinge_end_distance` from each end
/// and at least two pitches between hinges, so their plate holes stay apart.
fn min_hinged_height(count: u32, rules: &Rules) -> Length {
    rules.hinge_end_distance * 2 + rules.system32_pitch * 2 * i64::from(count.max(2) - 1)
}

/// Adds the fronts, bottom up, to a carcass `width` wide whose left and right sides
/// are `sides`.
pub(super) fn add(
    b: &mut Builder,
    layout: &FrontsLayout,
    width: Length,
    sides: [PartId; 2],
    rules: &Rules,
) {
    let half = rules.front_gap / 2;
    let y0 = -layout.thickness;
    let hinge = Joint::Hinge {
        hinge: layout.hinge.clone(),
    };
    for (section, slot) in &layout.fronts {
        let Section::Door { doors, .. } = section else {
            unreachable!("check refuses drawers");
        };
        let middle = width / 2;
        let [left, right] = sides;
        let leaves: Vec<(Length, Length, PartId)> = match doors {
            Doors::Left => vec![(half, width - half, left)],
            Doors::Right => vec![(half, width - half, right)],
            Doors::Pair => vec![
                (half, middle - half, left),
                (middle + half, width - half, right),
            ],
        };
        for (x0, x1, side) in leaves {
            let door = b.panel(
                Role::Door,
                &layout.material,
                Vec3::new(x0, y0, slot.low),
                Vec3::new(x1, Length::ZERO, slot.high),
                Axis::Y,
                Some(Axis::Z),
            );
            if let Some(band) = &layout.band {
                b.band_all_edges(door, band);
            }
            b.connect(side, door, hinge.clone());
        }
    }
}
