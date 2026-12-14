//! Sheet materials and edge banding.

use crate::units::Length;
use serde::{Deserialize, Serialize};

/// The id of a sheet material in the catalog, such as "melamine-white-18".
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct MaterialId(pub String);

impl MaterialId {
    pub fn new(id: &str) -> Self {
        MaterialId(id.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Chipboard,
    Plywood,
    Hdf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    None,
    AlongSheetLength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: MaterialId,
    /// Translation key for the display name.
    pub name_key: String,
    pub kind: MaterialKind,
    pub thickness: Length,
    pub sheet_length: Length,
    pub sheet_width: Length,
    pub grain: Grain,
    /// Modulus of elasticity in megapascals, used for shelf sag estimates.
    pub elastic_modulus_mpa: u32,
    pub density_kg_m3: u32,
}

/// The id of an edge band in the catalog, such as "pvc-2".
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct EdgeBandId(pub String);

impl EdgeBandId {
    pub fn new(id: &str) -> Self {
        EdgeBandId(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeBand {
    pub id: EdgeBandId,
    pub name_key: String,
    pub thickness: Length,
}
