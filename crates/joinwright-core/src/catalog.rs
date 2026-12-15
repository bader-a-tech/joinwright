//! The catalog of materials, edge bands, hardware and joinery rules.

use crate::hardware::{Hardware, HardwareId, HardwareKind};
use crate::material::{EdgeBand, EdgeBandId, Material, MaterialId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// The longest length anything may have: a catalog value, or a carcass's width,
/// height or depth. 10 m keeps every derived dimension far from overflow and bounds
/// the work of building and checking a piece, which grows with its size.
pub const MAX_LENGTH: Length = Length::mm(10_000);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub system32_pitch: Length,
    pub system32_front_setback: Length,
    /// Height of the first shelf pin hole above the top face of the bottom panel.
    pub pin_grid_start: Length,
    pub min_hole_edge_distance: Length,
    pub min_material_behind_hole: Length,
    pub back_groove_depth: Length,
    /// Groove width minus back panel thickness.
    pub back_groove_extra_width: Length,
    /// Distance from the back edge of the carcass to the back face of the groove.
    pub back_groove_setback: Length,
    /// Gap between the back panel edge and the bottom of the groove.
    pub back_panel_clearance: Length,
    /// Gap between an adjustable shelf end and each side.
    pub shelf_clearance: Length,
    pub max_connector_spacing: Length,
    /// Gap between two fronts. Each front stops half of it short of the carcass's
    /// outer edges, so neighbouring cabinets show the same gap.
    pub front_gap: Length,
    /// Distance from each end of a door to the middle of its end hinges.
    pub hinge_end_distance: Length,
    /// How many hinges a door needs, by door height, rising.
    pub hinge_counts: Vec<HingeCount>,
    /// Board for drawer box sides, fronts and backs.
    pub drawer_box_material: MaterialId,
    /// Thin board for drawer bottoms, held in grooves.
    pub drawer_bottom_material: MaterialId,
    /// Confirmat that joins a drawer box's sides to its front and back.
    pub drawer_box_screw: HardwareId,
    /// Screw that fixes a drawer front to its box from inside.
    pub drawer_front_screw: HardwareId,
    /// Gap between a drawer box and the panel below it.
    pub drawer_box_bottom_clearance: Length,
    /// How much lower a drawer box is than its front.
    pub drawer_box_top_clearance: Length,
    /// Room left behind a drawer runner, inside the carcass.
    pub drawer_rear_clearance: Length,
    /// Height of a drawer bottom's underside above the underside of its box.
    pub drawer_bottom_setback: Length,
    /// Each unsized drawer front is this percentage of the one above it.
    pub drawer_grading_percent: u32,
    /// Distance from a front's edge to the nearest handle hole.
    pub handle_edge_distance: Length,
    /// Drawer fronts up to this height have their handle centered top to bottom.
    pub handle_center_up_to: Length,
    /// Doors taller than this have their handle centered top to bottom.
    pub tall_door_from: Length,
    /// Default distance from the front of the carcass to the front of a plinth.
    pub plinth_setback: Length,
    pub min_plinth_height: Length,
    /// Distance from the edges of the bottom panel to the middle of a corner leg. It must
    /// keep the leg's screws clear of the connectors near the bottom's ends.
    pub leg_inset: Length,
    /// Carcasses wider than this get a leg under the middle of the front and back.
    pub leg_middle_from: Length,
    /// The narrowest or lowest front allowed.
    pub min_front_size: Length,
    /// The load a full shelf carries, in newtons per square meter, for sag estimates.
    pub shelf_load_n_per_m2: u32,
    /// A shelf may sag at most its span divided by this.
    pub max_sag_ratio: u32,
    /// The widest single door before a warning.
    pub max_door_width: Length,
    /// The widest drawer front before a warning.
    pub max_drawer_width: Length,
}

/// One row of the hinge table: doors up to `up_to` high get `count` hinges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeCount {
    pub up_to: Length,
    pub count: u32,
}

impl Rules {
    /// How many hinges a door `height` tall gets, from the first row of the hinge
    /// table that reaches it, or `None` for a door taller than the table goes.
    pub fn hinge_count(&self, height: Length) -> Option<u32> {
        self.hinge_counts
            .iter()
            .find(|row| height <= row.up_to)
            .map(|row| row.count)
    }

    /// The tallest door the hinge table covers.
    pub fn tallest_hinged_door(&self) -> Length {
        self.hinge_counts
            .last()
            .map_or(Length::ZERO, |row| row.up_to)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: String,
    /// Earlier catalog versions whose projects still build the same with this one,
    /// because every entry they could use is unchanged.
    #[serde(default)]
    pub compatible_versions: Vec<String>,
    pub materials: Vec<Material>,
    pub edge_bands: Vec<EdgeBand>,
    pub hardware: Vec<Hardware>,
    pub rules: Rules,
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("catalog JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("catalog has two {category} with id {id:?}")]
    DuplicateId { category: &'static str, id: String },
    #[error("catalog entry {id:?}: {problem}")]
    Invalid { id: String, problem: String },
}

impl Catalog {
    pub fn from_json(text: &str) -> Result<Catalog, CatalogError> {
        let catalog: Catalog = serde_json::from_str(text)?;
        catalog.check_unique_ids()?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// The catalog that ships inside the binary.
    pub fn builtin() -> Catalog {
        Catalog::from_json(include_str!("../catalog/builtin.json"))
            .expect("the built-in catalog is valid")
    }

    pub fn material(&self, id: &MaterialId) -> Option<&Material> {
        self.materials.iter().find(|m| &m.id == id)
    }

    pub fn edge_band(&self, id: &EdgeBandId) -> Option<&EdgeBand> {
        self.edge_bands.iter().find(|e| &e.id == id)
    }

    pub fn hardware(&self, id: &HardwareId) -> Option<&Hardware> {
        self.hardware.iter().find(|h| &h.id == id)
    }

    /// True when a project designed with catalog `version` builds with this catalog:
    /// it is this catalog's version or one it lists as compatible.
    pub fn accepts_version(&self, version: &str) -> bool {
        self.version == version || self.compatible_versions.iter().any(|v| v == version)
    }

    fn check_unique_ids(&self) -> Result<(), CatalogError> {
        unique("materials", self.materials.iter().map(|m| m.id.0.as_str()))?;
        unique(
            "edge bands",
            self.edge_bands.iter().map(|e| e.id.0.as_str()),
        )?;
        unique(
            "hardware items",
            self.hardware.iter().map(|h| h.id.0.as_str()),
        )
    }

    /// Checks every value. `from_json` and `builtin` always call this; call it yourself after changing a catalog in code, because templates assume a validated catalog.
    pub fn validate(&self) -> Result<(), CatalogError> {
        let r = &self.rules;
        for (name, value) in [
            ("system32_pitch", r.system32_pitch),
            ("back_groove_depth", r.back_groove_depth),
            ("max_connector_spacing", r.max_connector_spacing),
        ] {
            require_positive("rules", name, value)?;
        }
        for (name, value) in [
            ("system32_front_setback", r.system32_front_setback),
            ("pin_grid_start", r.pin_grid_start),
            ("min_hole_edge_distance", r.min_hole_edge_distance),
            ("min_material_behind_hole", r.min_material_behind_hole),
            ("back_groove_extra_width", r.back_groove_extra_width),
            ("back_groove_setback", r.back_groove_setback),
            ("back_panel_clearance", r.back_panel_clearance),
            ("shelf_clearance", r.shelf_clearance),
        ] {
            require_non_negative("rules", name, value)?;
        }
        if r.back_panel_clearance >= r.back_groove_depth {
            return Err(invalid(
                "rules",
                "back_panel_clearance must be less than back_groove_depth".to_string(),
            ));
        }
        self.validate_front_rules()?;
        self.validate_compatible_versions()?;

        for m in &self.materials {
            let id = require_id(&m.id.0)?;
            for (name, value) in [
                ("thickness", m.thickness),
                ("sheet_length", m.sheet_length),
                ("sheet_width", m.sheet_width),
            ] {
                require_positive(id, name, value)?;
            }
            if m.elastic_modulus_mpa == 0 {
                return Err(invalid(
                    id,
                    "elastic_modulus_mpa must be greater than 0".to_string(),
                ));
            }
        }

        for e in &self.edge_bands {
            let id = require_id(&e.id.0)?;
            require_positive(id, "thickness", e.thickness)?;
        }

        for h in &self.hardware {
            let id = require_id(&h.id.0)?;
            match &h.kind {
                HardwareKind::CamLock(s) => {
                    for (name, value) in [
                        ("housing_diameter", s.housing_diameter),
                        ("housing_depth", s.housing_depth),
                        ("housing_setback", s.housing_setback),
                        ("bolt_face_hole_diameter", s.bolt_face_hole_diameter),
                        ("bolt_face_hole_depth", s.bolt_face_hole_depth),
                        ("bolt_edge_hole_diameter", s.bolt_edge_hole_diameter),
                        ("min_board_thickness", s.min_board_thickness),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    require_board_range(id, s.min_board_thickness, s.max_board_thickness)?;
                    let left = s.min_board_thickness - s.housing_depth;
                    if left < r.min_material_behind_hole {
                        return Err(invalid(
                            id,
                            format!(
                                "housing_depth {} leaves {left} mm in a {} mm board, below min_material_behind_hole {}",
                                s.housing_depth, s.min_board_thickness, r.min_material_behind_hole
                            ),
                        ));
                    }
                }
                HardwareKind::Dowel(s) => {
                    for (name, value) in [
                        ("diameter", s.diameter),
                        ("length", s.length),
                        ("face_hole_depth", s.face_hole_depth),
                        ("edge_hole_depth", s.edge_hole_depth),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    if s.face_hole_depth + s.edge_hole_depth < s.length {
                        return Err(invalid(
                            id,
                            "face_hole_depth plus edge_hole_depth is shorter than the dowel"
                                .to_string(),
                        ));
                    }
                }
                HardwareKind::Confirmat(s) => {
                    for (name, value) in [
                        ("face_hole_diameter", s.face_hole_diameter),
                        ("edge_hole_diameter", s.edge_hole_diameter),
                        ("screw_length", s.screw_length),
                        ("min_board_thickness", s.min_board_thickness),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    require_non_negative(id, "edge_hole_extra", s.edge_hole_extra)?;
                    require_board_range(id, s.min_board_thickness, s.max_board_thickness)?;
                }
                HardwareKind::ShelfPin(s) => {
                    require_positive(id, "hole_diameter", s.hole_diameter)?;
                    require_positive(id, "hole_depth", s.hole_depth)?;
                }
                HardwareKind::Screw(s) => {
                    require_positive(id, "diameter", s.diameter)?;
                    require_positive(id, "length", s.length)?;
                    require_positive(id, "pilot_diameter", s.pilot_diameter)?;
                }
                HardwareKind::Hinge(s) => {
                    for (name, value) in [
                        ("cup_diameter", s.cup_diameter),
                        ("cup_depth", s.cup_depth),
                        ("plate_setback", s.plate_setback),
                        ("plate_hole_spacing", s.plate_hole_spacing),
                        ("plate_hole_diameter", s.plate_hole_diameter),
                        ("plate_hole_depth", s.plate_hole_depth),
                        ("min_door_thickness", s.min_door_thickness),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    require_non_negative(id, "cup_edge_distance", s.cup_edge_distance)?;
                    let needed = s.cup_depth + r.min_material_behind_hole;
                    if needed > s.min_door_thickness {
                        return Err(invalid(
                            id,
                            format!(
                                "a cup {} mm deep needs a door at least {needed} mm thick to leave min_material_behind_hole {} behind it, but min_door_thickness is {}; raise min_door_thickness to {needed} or use a shallower cup",
                                s.cup_depth, r.min_material_behind_hole, s.min_door_thickness
                            ),
                        ));
                    }
                }
                HardwareKind::Runner(s) => {
                    for (name, value) in [
                        ("length", s.length),
                        ("hole_height", s.hole_height),
                        ("carcass_hole_diameter", s.carcass_hole_diameter),
                        ("carcass_hole_depth", s.carcass_hole_depth),
                        ("box_hole_diameter", s.box_hole_diameter),
                        ("box_hole_depth", s.box_hole_depth),
                        ("min_box_height", s.min_box_height),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    require_non_negative(id, "side_clearance", s.side_clearance)?;
                    require_holes(id, "carcass_holes", &s.carcass_holes, s.length)?;
                    require_holes(id, "box_holes", &s.box_holes, s.length)?;
                    let top = s.hole_height + s.carcass_hole_diameter / 2;
                    if top > s.min_box_height {
                        return Err(invalid(
                            id,
                            format!(
                                "carcass holes {} mm up and {} mm across reach {top} mm, above the lowest box of {} mm; raise min_box_height to {top} or lower hole_height",
                                s.hole_height, s.carcass_hole_diameter, s.min_box_height
                            ),
                        ));
                    }
                }
                HardwareKind::Handle(s) => {
                    for (name, value) in [
                        ("centers", s.centers),
                        ("hole_diameter", s.hole_diameter),
                        ("length", s.length),
                        ("projection", s.projection),
                    ] {
                        require_positive(id, name, value)?;
                    }
                    if s.length < s.centers {
                        return Err(invalid(
                            id,
                            format!(
                                "the handle is {} mm long, shorter than the {} mm between its holes; make length at least {}",
                                s.length, s.centers, s.centers
                            ),
                        ));
                    }
                }
                HardwareKind::Leg(s) => {
                    for (name, value) in [
                        ("height", s.height),
                        ("foot_diameter", s.foot_diameter),
                        ("screw_square", s.screw_square),
                        ("pilot_diameter", s.pilot_diameter),
                        ("pilot_depth", s.pilot_depth),
                    ] {
                        require_positive(id, name, value)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Checks the rules for fronts, drawers, handles, bases and proportions, and that
    /// the entries they name exist and are of the right kind.
    fn validate_front_rules(&self) -> Result<(), CatalogError> {
        let r = &self.rules;
        for (name, value) in [
            ("hinge_end_distance", r.hinge_end_distance),
            ("handle_center_up_to", r.handle_center_up_to),
            ("tall_door_from", r.tall_door_from),
            ("min_plinth_height", r.min_plinth_height),
            ("leg_middle_from", r.leg_middle_from),
            ("min_front_size", r.min_front_size),
            ("max_door_width", r.max_door_width),
            ("max_drawer_width", r.max_drawer_width),
        ] {
            require_positive("rules", name, value)?;
        }
        for (name, value) in [
            ("front_gap", r.front_gap),
            ("drawer_box_bottom_clearance", r.drawer_box_bottom_clearance),
            ("drawer_box_top_clearance", r.drawer_box_top_clearance),
            ("drawer_rear_clearance", r.drawer_rear_clearance),
            ("drawer_bottom_setback", r.drawer_bottom_setback),
            ("handle_edge_distance", r.handle_edge_distance),
            ("plinth_setback", r.plinth_setback),
            ("leg_inset", r.leg_inset),
        ] {
            require_non_negative("rules", name, value)?;
        }

        let Some(first) = r.hinge_counts.first() else {
            return Err(invalid(
                "rules",
                "hinge_counts is empty; give at least one row, such as up_to 900 with count 2"
                    .to_string(),
            ));
        };
        require_positive("rules", "hinge_counts up_to", first.up_to)?;
        for pair in r.hinge_counts.windows(2) {
            if pair[1].up_to <= pair[0].up_to {
                return Err(invalid(
                    "rules",
                    format!(
                        "hinge_counts must rise in up_to, but {} follows {}; sort the rows by door height",
                        pair[1].up_to, pair[0].up_to
                    ),
                ));
            }
            require_positive("rules", "hinge_counts up_to", pair[1].up_to)?;
        }
        if let Some(row) = r.hinge_counts.iter().find(|row| row.count < 2) {
            return Err(invalid(
                "rules",
                format!(
                    "hinge_counts gives {} hinge for doors up to {} mm; every door needs at least 2",
                    row.count, row.up_to
                ),
            ));
        }
        if let Some(row) = r
            .hinge_counts
            .iter()
            .find(|row| row.count > MAX_HINGES_PER_DOOR)
        {
            return Err(invalid(
                "rules",
                format!(
                    "hinge_counts gives {} hinges for doors up to {} mm; a door takes at most {MAX_HINGES_PER_DOOR}",
                    row.count, row.up_to
                ),
            ));
        }
        if let Some(pair) = r
            .hinge_counts
            .windows(2)
            .find(|pair| pair[1].count < pair[0].count)
        {
            return Err(invalid(
                "rules",
                format!(
                    "hinge_counts gives {} hinges for doors up to {} mm but only {} for taller doors up to {} mm; a taller door never takes fewer hinges",
                    pair[0].count, pair[0].up_to, pair[1].count, pair[1].up_to
                ),
            ));
        }

        for (name, value, min, max) in [
            ("drawer_grading_percent", r.drawer_grading_percent, 100, 300),
            ("shelf_load_n_per_m2", r.shelf_load_n_per_m2, 1, 100_000),
            ("max_sag_ratio", r.max_sag_ratio, 1, 10_000),
        ] {
            if !(min..=max).contains(&value) {
                return Err(invalid(
                    "rules",
                    format!("{name} is {value}; give a whole number from {min} to {max}"),
                ));
            }
        }

        for (name, id) in [
            ("drawer_box_material", &r.drawer_box_material),
            ("drawer_bottom_material", &r.drawer_bottom_material),
        ] {
            if self.material(id).is_none() {
                return Err(invalid(
                    "rules",
                    format!(
                        "{name} {:?} is not a material in the catalog; name one of its materials",
                        id.0
                    ),
                ));
            }
        }
        for (name, id, expected) in [
            ("drawer_box_screw", &r.drawer_box_screw, "confirmat"),
            ("drawer_front_screw", &r.drawer_front_screw, "screw"),
        ] {
            match self.hardware(id) {
                None => {
                    return Err(invalid(
                        "rules",
                        format!(
                            "{name} {:?} is not hardware in the catalog; name a {expected} from it",
                            id.0
                        ),
                    ));
                }
                Some(h) if h.kind.name() != expected => {
                    return Err(invalid(
                        "rules",
                        format!(
                            "{name} {:?} is a {}, but it must be a {expected}",
                            id.0,
                            h.kind.name()
                        ),
                    ));
                }
                Some(_) => {}
            }
        }

        // Both names were checked above, so the lookups succeed.
        let board = self
            .material(&r.drawer_box_material)
            .map_or(Length::ZERO, |m| m.thickness);
        if let Some(HardwareKind::Confirmat(screw)) =
            self.hardware(&r.drawer_box_screw).map(|h| &h.kind)
            && !(screw.min_board_thickness..=screw.max_board_thickness).contains(&board)
        {
            return Err(invalid(
                "rules",
                format!(
                    "drawer_box_screw {:?} takes boards {} to {} mm thick, but drawer_box_material {:?} is {board} mm; name a screw or a board that match",
                    r.drawer_box_screw.0,
                    screw.min_board_thickness,
                    screw.max_board_thickness,
                    r.drawer_box_material.0
                ),
            ));
        }
        let bottom = self
            .material(&r.drawer_bottom_material)
            .map_or(Length::ZERO, |m| m.thickness);
        let thickest = board - r.min_material_behind_hole;
        if bottom > thickest {
            return Err(invalid(
                "rules",
                format!(
                    "drawer_bottom_material {:?} is {bottom} mm thick, but its groove must leave min_material_behind_hole {} of the {board} mm drawer box board; use a bottom at most {thickest} mm thick",
                    r.drawer_bottom_material.0, r.min_material_behind_hole
                ),
            ));
        }
        Ok(())
    }

    /// Checks that every compatible version names another, real version.
    fn validate_compatible_versions(&self) -> Result<(), CatalogError> {
        for version in &self.compatible_versions {
            if version.trim().is_empty() {
                return Err(invalid(
                    "compatible_versions",
                    "an entry is empty; list earlier catalog versions such as \"2026.11.0\""
                        .to_string(),
                ));
            }
            if *version == self.version {
                return Err(invalid(
                    "compatible_versions",
                    format!(
                        "{version:?} is this catalog's own version; list only earlier versions"
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The most hinges the hinge table may give one door.
const MAX_HINGES_PER_DOOR: u32 = 16;

/// Checks a runner's hole positions: at least one, rising, all before the runner's end.
fn require_holes(
    id: &str,
    name: &str,
    holes: &[Length],
    length: Length,
) -> Result<(), CatalogError> {
    if holes.is_empty() {
        return Err(invalid(
            id,
            format!("{name} is empty; give at least one hole"),
        ));
    }
    for &hole in holes {
        if hole < Length::ZERO || hole >= length {
            return Err(invalid(
                id,
                format!(
                    "{name} has a hole at {hole} mm, outside the runner, which is {length} mm long; holes lie from 0 up to, but not at, {length}"
                ),
            ));
        }
    }
    if let Some(pair) = holes.windows(2).find(|pair| pair[1] <= pair[0]) {
        return Err(invalid(
            id,
            format!(
                "{name} must rise from the front, but {} follows {}; sort them",
                pair[1], pair[0]
            ),
        ));
    }
    Ok(())
}

fn unique<'a>(
    category: &'static str,
    ids: impl Iterator<Item = &'a str>,
) -> Result<(), CatalogError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(CatalogError::DuplicateId {
                category,
                id: id.to_string(),
            });
        }
    }
    Ok(())
}

fn invalid(id: &str, problem: String) -> CatalogError {
    CatalogError::Invalid {
        id: id.to_string(),
        problem,
    }
}

fn require_id(id: &str) -> Result<&str, CatalogError> {
    if id.is_empty() {
        Err(invalid(id, "id must not be empty".to_string()))
    } else {
        Ok(id)
    }
}

fn require_positive(id: &str, name: &str, value: Length) -> Result<(), CatalogError> {
    if value <= Length::ZERO {
        Err(invalid(
            id,
            format!("{name} must be greater than 0, got {value}"),
        ))
    } else if value > MAX_LENGTH {
        Err(invalid(
            id,
            format!("{name} must be at most {MAX_LENGTH} mm, got {value}"),
        ))
    } else {
        Ok(())
    }
}

fn require_non_negative(id: &str, name: &str, value: Length) -> Result<(), CatalogError> {
    if value < Length::ZERO {
        Err(invalid(
            id,
            format!("{name} must not be negative, got {value}"),
        ))
    } else if value > MAX_LENGTH {
        Err(invalid(
            id,
            format!("{name} must be at most {MAX_LENGTH} mm, got {value}"),
        ))
    } else {
        Ok(())
    }
}

fn require_board_range(id: &str, min: Length, max: Length) -> Result<(), CatalogError> {
    if min <= max {
        Ok(())
    } else {
        Err(invalid(
            id,
            format!("min_board_thickness {min} is greater than max_board_thickness {max}"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{HardwareId, HardwareKind};
    use crate::material::{EdgeBandId, Grain, MaterialId};
    use crate::units::Length;

    #[test]
    fn builtin_catalog_loads() {
        let catalog = Catalog::builtin();
        assert_eq!(catalog.version, "2026.12.0");
        assert_eq!(catalog.materials.len(), 4);
        assert_eq!(catalog.rules.system32_pitch, Length::mm(32));
    }

    #[test]
    fn looks_up_materials_edge_bands_and_hardware() {
        let catalog = Catalog::builtin();
        let melamine = catalog
            .material(&MaterialId::new("melamine-white-18"))
            .unwrap();
        assert_eq!(melamine.thickness, Length::mm(18));
        assert_eq!(melamine.grain, Grain::None);
        let band = catalog.edge_band(&EdgeBandId::new("pvc-0.4")).unwrap();
        assert_eq!(band.thickness, Length::from_um(400));
        let cam = catalog.hardware(&HardwareId::new("cam-15")).unwrap();
        match &cam.kind {
            HardwareKind::CamLock(spec) => assert_eq!(spec.housing_diameter, Length::mm(15)),
            other => panic!("expected a cam lock, got {other:?}"),
        }
        assert_eq!(cam.kind.name(), "cam_lock");
        assert!(catalog.material(&MaterialId::new("oak-40")).is_none());
    }

    #[test]
    fn round_trips_through_json() {
        let catalog = Catalog::builtin();
        let json = serde_json::to_string(&catalog).unwrap();
        assert_eq!(Catalog::from_json(&json).unwrap(), catalog);
    }

    #[test]
    fn rejects_duplicate_ids() {
        let mut catalog = Catalog::builtin();
        let copy = catalog.materials[0].clone();
        catalog.materials.push(copy);
        let json = serde_json::to_string(&catalog).unwrap();
        assert!(matches!(
            Catalog::from_json(&json),
            Err(CatalogError::DuplicateId { category: "materials", id }) if id == "melamine-white-18"
        ));
    }

    fn reload(change: impl FnOnce(&mut Catalog)) -> Result<Catalog, CatalogError> {
        let mut catalog = Catalog::builtin();
        change(&mut catalog);
        Catalog::from_json(&serde_json::to_string(&catalog).unwrap())
    }

    fn invalid_id(result: Result<Catalog, CatalogError>) -> String {
        match result {
            Err(CatalogError::Invalid { id, .. }) => id,
            other => panic!("expected an invalid entry, got {other:?}"),
        }
    }

    #[test]
    fn same_id_in_different_categories_is_allowed() {
        assert!(reload(|c| c.edge_bands[0].id = EdgeBandId::new("melamine-white-18")).is_ok());
    }

    #[test]
    fn rejects_values_that_would_break_templates() {
        assert_eq!(
            invalid_id(reload(|c| c.rules.system32_pitch = Length::ZERO)),
            "rules"
        );
        assert_eq!(
            invalid_id(reload(|c| c.rules.back_panel_clearance = Length::mm(8))),
            "rules"
        );
        assert_eq!(
            invalid_id(reload(|c| c.rules.shelf_clearance = Length::mm(-1))),
            "rules"
        );
        assert_eq!(
            invalid_id(reload(|c| c.materials[0].thickness = Length::ZERO)),
            "melamine-white-18"
        );
        assert_eq!(
            invalid_id(reload(|c| c.materials[0].id = MaterialId::new(""))),
            ""
        );
        assert_eq!(
            invalid_id(reload(|c| {
                if let HardwareKind::CamLock(s) = &mut c.hardware[0].kind {
                    s.min_board_thickness = Length::mm(20);
                }
            })),
            "cam-15"
        );
        assert_eq!(
            invalid_id(reload(|c| {
                if let HardwareKind::CamLock(s) = &mut c.hardware[0].kind {
                    s.housing_depth = Length::mm(14);
                }
            })),
            "cam-15"
        );
        assert_eq!(
            invalid_id(reload(|c| {
                if let HardwareKind::Dowel(s) = &mut c.hardware[1].kind {
                    s.face_hole_depth = Length::mm(5);
                }
            })),
            "dowel-8x30"
        );
    }

    #[test]
    fn rejects_lengths_over_ten_meters_and_unknown_spec_keys() {
        assert_eq!(
            invalid_id(reload(|c| c.rules.shelf_clearance = Length::mm(10_001))),
            "rules"
        );
        assert_eq!(
            invalid_id(reload(|c| c.materials[0].sheet_length = Length::mm(20_000))),
            "melamine-white-18"
        );
        let text = include_str!("../catalog/builtin.json");
        let extra = text.replace("\"hole_depth\"", "\"hole_dept\": \"1\", \"hole_depth\"");
        assert!(matches!(
            Catalog::from_json(&extra),
            Err(CatalogError::Json(_))
        ));
    }

    #[test]
    fn rejects_unknown_fields_and_kinds() {
        let text = include_str!("../catalog/builtin.json");
        let extra = text.replace("\"system32_pitch\"", "\"bogus\": \"1\", \"system32_pitch\"");
        assert!(matches!(
            Catalog::from_json(&extra),
            Err(CatalogError::Json(_))
        ));
        let misspelled = text.replace("\"cam_lock\"", "\"cam_lok\"");
        match Catalog::from_json(&misspelled) {
            Err(CatalogError::Json(e)) => assert!(e.to_string().contains("unknown variant"), "{e}"),
            other => panic!("expected a JSON error, got {other:?}"),
        }
    }

    #[test]
    fn kind_names_match_the_json_tag() {
        for hardware in Catalog::builtin().hardware {
            let json = serde_json::to_value(&hardware).unwrap();
            assert_eq!(json["kind"], hardware.kind.name(), "{}", hardware.id.0);
        }
    }
}
