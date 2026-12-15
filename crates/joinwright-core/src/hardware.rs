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

/// A cup hinge: a cup sunk in the back face of a door and a mounting plate screwed to
/// the inside face of the side it hangs from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeSpec {
    pub cup_diameter: Length,
    pub cup_depth: Length,
    /// Distance from the door's hinged edge to the near edge of the cup.
    pub cup_edge_distance: Length,
    /// Distance from the front edge of the side to the line of the plate's holes.
    pub plate_setback: Length,
    /// Distance between the plate's two holes, along the side's height.
    pub plate_hole_spacing: Length,
    pub plate_hole_diameter: Length,
    pub plate_hole_depth: Length,
    /// The thinnest door the cup fits in.
    pub min_door_thickness: Length,
}

/// A side mounted drawer runner. Hole positions are measured from the front end of the
/// runner, and `hole_height` is above the underside of the drawer box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerSpec {
    pub length: Length,
    /// The gap the runner takes between the box side and the carcass side.
    pub side_clearance: Length,
    /// Screw holes in the carcass side, rising from the front.
    pub carcass_holes: Vec<Length>,
    /// Screw holes in the box side, rising from the front.
    pub box_holes: Vec<Length>,
    pub hole_height: Length,
    pub carcass_hole_diameter: Length,
    pub carcass_hole_depth: Length,
    pub box_hole_diameter: Length,
    pub box_hole_depth: Length,
    /// The lowest drawer box the runner fits.
    pub min_box_height: Length,
}

/// A handle bolted through a front from behind. The bolt must be no longer than the
/// front's thickness plus the depth of the handle's threaded holes, or it bottoms out
/// before the handle is tight; choose bolts to suit the fronts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandleSpec {
    /// Distance between the two bolt holes.
    pub centers: Length,
    pub hole_diameter: Length,
    /// Overall length of the handle.
    pub length: Length,
    /// How far the handle stands in front of the front.
    pub projection: Length,
}

/// A leg screwed under a carcass with four screws at the corners of a square
/// `screw_square` wide, centered on the leg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegSpec {
    pub height: Length,
    pub foot_diameter: Length,
    pub screw_square: Length,
    pub pilot_diameter: Length,
    pub pilot_depth: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardwareKind {
    CamLock(CamLockSpec),
    Dowel(DowelSpec),
    Confirmat(ConfirmatSpec),
    ShelfPin(ShelfPinSpec),
    Screw(ScrewSpec),
    Hinge(HingeSpec),
    Runner(RunnerSpec),
    Handle(HandleSpec),
    Leg(LegSpec),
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
            HardwareKind::Hinge(_) => "hinge",
            HardwareKind::Runner(_) => "runner",
            HardwareKind::Handle(_) => "handle",
            HardwareKind::Leg(_) => "leg",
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
