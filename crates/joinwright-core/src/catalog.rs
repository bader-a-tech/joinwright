//! The catalog of materials, edge bands, hardware and joinery rules.

use crate::hardware::{Hardware, HardwareId};
use crate::material::{EdgeBand, EdgeBandId, Material, MaterialId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    #[error("catalog has duplicate id {0:?}")]
    DuplicateId(String),
}

impl Catalog {
    pub fn from_json(text: &str) -> Result<Catalog, CatalogError> {
        let catalog: Catalog = serde_json::from_str(text)?;
        catalog.check_unique_ids()?;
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
        let mut seen = BTreeSet::new();
        let ids = self
            .materials
            .iter()
            .map(|m| m.id.0.as_str())
            .chain(self.edge_bands.iter().map(|e| e.id.0.as_str()))
            .chain(self.hardware.iter().map(|h| h.id.0.as_str()));
        for id in ids {
            if !seen.insert(id) {
                return Err(CatalogError::DuplicateId(id.to_string()));
            }
        }
        Ok(())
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
            Err(CatalogError::DuplicateId(id)) if id == "melamine-white-18"
        ));
    }
}
