//! Fittings and their drilling specifications.

use crate::units::Length;
use serde::{Deserialize, Serialize};

/// The id of a fitting in the catalog, such as "cam-15" or "shelf-pin-5".
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct HardwareId(pub String);

impl HardwareId {
    pub fn new(id: &str) -> Self {
        HardwareId(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CamLockSpec {
    pub housing_diameter: Length,
    pub housing_depth: Length,
    /// Distance from the guest's end edge to the center of the cam housing.
    pub housing_setback: Length,
    pub bolt_face_hole_diameter: Length,
    pub bolt_face_hole_depth: Length,
    pub bolt_edge_hole_diameter: Length,
    pub min_board_thickness: Length,
    pub max_board_thickness: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DowelSpec {
    pub diameter: Length,
    pub length: Length,
    pub face_hole_depth: Length,
    pub edge_hole_depth: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmatSpec {
    pub face_hole_diameter: Length,
    pub edge_hole_diameter: Length,
    pub screw_length: Length,
    /// Extra pilot depth beyond the screw tip.
    pub edge_hole_extra: Length,
    pub min_board_thickness: Length,
    pub max_board_thickness: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShelfPinSpec {
    pub hole_diameter: Length,
    pub hole_depth: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScrewSpec {
    pub diameter: Length,
    pub length: Length,
    pub pilot_diameter: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardwareKind {
    CamLock(CamLockSpec),
    Dowel(DowelSpec),
    Confirmat(ConfirmatSpec),
    ShelfPin(ShelfPinSpec),
    Screw(ScrewSpec),
}

impl HardwareKind {
    /// The same snake case name used in the catalog JSON.
    pub fn name(&self) -> &'static str {
        match self {
            HardwareKind::CamLock(_) => "cam_lock",
            HardwareKind::Dowel(_) => "dowel",
            HardwareKind::Confirmat(_) => "confirmat",
            HardwareKind::ShelfPin(_) => "shelf_pin",
            HardwareKind::Screw(_) => "screw",
        }
    }
}

/// A catalog fitting.
///
/// Unknown keys are rejected by each spec struct, even through the flattened kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    pub id: HardwareId,
    /// Translation key for the display name.
    pub name_key: String,
    #[serde(flatten)]
    pub kind: HardwareKind,
}
