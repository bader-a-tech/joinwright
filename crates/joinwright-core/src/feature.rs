//! Machining features: the holes and grooves joinery places on parts, in the piece frame.

use crate::connection::ConnectionId;
use crate::geometry::{Aabb, Axis, Direction, Vec3};
use crate::units::Length;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// The large bore in the guest's face that holds a cam.
    CamHousing,
    /// The hole in the host's face that a cam bolt screws into.
    CamBoltFace,
    /// The hole in the guest's edge that a cam bolt passes through.
    CamBoltEdge,
    DowelFace,
    DowelEdge,
    /// The hole right through the host for a confirmat screw.
    ConfirmatClearance,
    /// The pilot hole in the guest's edge for a confirmat screw.
    ConfirmatPilot,
    ShelfPin,
    /// The hole right through a back panel or a drawer box front for a screw.
    ScrewClearance,
    /// The pilot hole in a frame part's edge for a back screw, or in the back of a
    /// drawer front for the screws that hold it to its box.
    ScrewPilot,
    /// The cup of a hinge, sunk in the back face of a door.
    HingeCup,
    /// A screw hole for a hinge's mounting plate, in the inside face of a side.
    HingePlate,
    /// A screw hole for a runner, in the inside face of a carcass side.
    RunnerCarcass,
    /// A screw hole for a runner, in the outer face of a drawer box side.
    RunnerBox,
    /// A hole right through a front for a handle's bolt.
    HandleBolt,
    /// A pilot hole for a leg's screw, in the underside of a carcass bottom.
    LegScrew,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub connection: ConnectionId,
    pub kind: HoleKind,
    /// Center of the hole where the drill enters the board.
    pub entry: Vec3,
    /// The way the drill travels, into the board.
    pub direction: Direction,
    pub diameter: Length,
    pub depth: Length,
    /// True when the hole goes right through the board.
    pub through: bool,
}

impl Hole {
    /// The center of the hole's bottom, or its exit point for a through hole.
    pub fn end(&self) -> Vec3 {
        self.entry.moved(self.direction, self.depth)
    }

    /// The box the hole occupies: its depth along the drilling axis and its diameter across.
    pub fn envelope(&self) -> Aabb {
        let axis = self.direction.axis();
        let radius = self.diameter / 2;
        let (mut low, mut high) = (self.entry, self.end());
        for other in Axis::ALL {
            if other != axis {
                low = low.with(other, low.get(other) - radius);
                high = high.with(other, high.get(other) + radius);
            }
        }
        Aabb::from_corners(low, high)
    }
}

/// Material removed along a part, such as the groove a back panel slides into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groove {
    pub connection: ConnectionId,
    pub region: Aabb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "feature", rename_all = "snake_case")]
pub enum Feature {
    Hole(Hole),
    Groove(Groove),
}

impl Feature {
    /// The connection that made this feature.
    pub fn connection(&self) -> ConnectionId {
        match self {
            Feature::Hole(hole) => hole.connection,
            Feature::Groove(groove) => groove.connection,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bolt() -> Hole {
        Hole {
            connection: ConnectionId(0),
            kind: HoleKind::CamBoltFace,
            entry: Vec3::mm(18, 37, 9),
            direction: Direction::NegX,
            diameter: Length::mm(5),
            depth: Length::mm(11),
            through: false,
        }
    }

    #[test]
    fn a_hole_ends_one_depth_along_its_direction() {
        assert_eq!(bolt().end(), Vec3::mm(7, 37, 9));
    }

    #[test]
    fn a_hole_envelope_spans_its_depth_and_diameter() {
        assert_eq!(
            bolt().envelope(),
            Aabb::from_corners(
                Vec3::new(Length::mm(7), Length::tenth_mm(345), Length::tenth_mm(65)),
                Vec3::new(Length::mm(18), Length::tenth_mm(395), Length::tenth_mm(115)),
            )
        );
    }

    #[test]
    fn features_serialize_with_a_feature_tag() {
        let json = serde_json::to_value(Feature::Hole(bolt())).unwrap();
        assert_eq!(json["feature"], "hole");
        assert_eq!(json["kind"], "cam_bolt_face");
        assert_eq!(json["direction"], "neg_x");
        let back: Feature = serde_json::from_value(json).unwrap();
        assert_eq!(back, Feature::Hole(bolt()));
        assert_eq!(back.connection(), ConnectionId(0));
    }

    #[test]
    fn features_reject_unknown_keys() {
        let mut json = serde_json::to_value(Feature::Hole(bolt())).unwrap();
        json["dept"] = serde_json::json!("11");
        assert!(serde_json::from_value::<Feature>(json).is_err());
    }
}
