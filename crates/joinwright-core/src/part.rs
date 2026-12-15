//! Parts of a piece of furniture.

use crate::feature::Feature;
use crate::geometry::{Aabb, Axis, Direction};
use crate::material::{EdgeBandId, MaterialId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PartId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Side,
    Bottom,
    Top,
    Back,
    FixedShelf,
    AdjustableShelf,
    /// The board under the front of a carcass, between the sides, that hides the space
    /// under the bottom.
    Plinth,
    /// A door hung on cup hinges in front of the carcass.
    Door,
    /// The front of a drawer.
    DrawerFront,
    /// A side of a drawer box, which carries the runner.
    DrawerSide,
    /// The front of a drawer box, between its sides, behind the drawer front.
    DrawerBoxFront,
    /// The back of a drawer box, between its sides.
    DrawerBoxBack,
    /// The bottom of a drawer box, in grooves in the four box parts.
    DrawerBottom,
}

impl Role {
    /// The same snake case name used in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Side => "side",
            Role::Bottom => "bottom",
            Role::Top => "top",
            Role::Back => "back",
            Role::FixedShelf => "fixed_shelf",
            Role::AdjustableShelf => "adjustable_shelf",
            Role::Plinth => "plinth",
            Role::Door => "door",
            Role::DrawerFront => "drawer_front",
            Role::DrawerSide => "drawer_side",
            Role::DrawerBoxFront => "drawer_box_front",
            Role::DrawerBoxBack => "drawer_box_back",
            Role::DrawerBottom => "drawer_bottom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: PartId,
    /// Stable letter label shared by the app, the label sheet and the booklet.
    pub label: String,
    pub role: Role,
    pub material: MaterialId,
    /// Finished size and position in the piece frame, edge banding included.
    pub bounds: Aabb,
    pub thickness_axis: Axis,
    /// The axis the grain should run along, when the material has grain.
    pub grain_axis: Option<Axis>,
    /// Edge banding keyed by the outward direction of the banded edge. Only edges can
    /// be banded: a direction along `thickness_axis` points out of a face and is
    /// invalid (see [`Part::is_edge`]).
    #[serde(default)]
    pub edge_banding: BTreeMap<Direction, EdgeBandId>,
    /// Holes and grooves placed by joinery. They are derived, so project files never
    /// store them, and compiling a piece replaces them.
    #[serde(default)]
    pub features: Vec<Feature>,
}

impl Part {
    pub fn thickness(&self) -> Length {
        self.bounds.extent(self.thickness_axis)
    }

    /// The two axes that span the board's face, in X, Y, Z order.
    pub fn face_axes(&self) -> [Axis; 2] {
        match self.thickness_axis {
            Axis::X => [Axis::Y, Axis::Z],
            Axis::Y => [Axis::X, Axis::Z],
            Axis::Z => [Axis::X, Axis::Y],
        }
    }

    /// True when `direction` points out of one of the board's edges rather than one of
    /// its two faces. Edge banding is only valid on edges.
    pub fn is_edge(&self, direction: Direction) -> bool {
        direction.axis() != self.thickness_axis
    }
}
