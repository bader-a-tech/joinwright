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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: String,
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
            }
        }
        Ok(())
    }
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
        assert_eq!(catalog.version, "2026.11.0");
        assert_eq!(catalog.materials.len(), 3);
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
