//! A piece of furniture: its parts and how they connect.

use crate::connection::Connection;
use crate::geometry::{Aabb, Direction, Vec3};
use crate::part::{Part, PartId};
use crate::units::Length;
use serde::{Deserialize, Serialize};

/// The id of a piece in the project. The engine gives each new piece the next unused id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct PieceId(pub u32);

/// A piece of furniture. Part ids and labels are unique within a piece; templates
/// guarantee this, and loaded pieces are checked by the validators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub id: PieceId,
    pub name: String,
    pub parts: Vec<Part>,
    pub connections: Vec<Connection>,
    /// Where the piece stands in the room, or `None` to leave that to the viewer, which
    /// stands unplaced pieces in a row beside the placed ones. Templates build pieces
    /// without one; the engine copies it from the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
}

impl Piece {
    pub fn part(&self, id: PartId) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn part_by_label(&self, label: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.label == label)
    }

    /// The smallest box that holds every part, or `None` for an empty piece.
    pub fn bounds(&self) -> Option<Aabb> {
        let mut boxes = self.parts.iter().map(|p| p.bounds);
        let first = boxes.next()?;
        Some(boxes.fold(first, |acc, b| acc.union(&b)))
    }

    /// The smallest box in the room that holds every part, where the piece's placement
    /// puts it, or `None` for an empty piece. An unplaced piece is taken to stand at the
    /// room's origin here, unturned; a viewer really stands it in the row of unplaced
    /// pieces, where `joinwright_scene::layout` puts it, so use that for where it is drawn.
    pub fn world_bounds(&self) -> Option<Aabb> {
        let placement = self.placement.unwrap_or_default();
        self.bounds().map(|bounds| placement.aabb(&bounds))
    }
}

/// How far from the room's origin a piece may stand on any axis: 100 meters.
pub const PLACEMENT_LIMIT: Length = Length::mm(100_000);

/// Where a piece stands in the room and which way it faces.
///
/// A piece is built in its own frame: x runs to the right along its front from the
/// outside face of its left side, y runs from the front edge of the carcass toward the
/// back, and z runs up from the floor. Its origin is the floor point under the front
/// edge of its left side, the front left bottom corner of the carcass. Doors and
/// drawer fronts stand in front of that edge, at negative y, and a plinth or legs
/// stand on the floor at z 0.
///
/// The room uses the same axes. A placed piece is first turned `rotation` quarter turns
/// counterclockwise seen from above, about the vertical line through its origin, then
/// moved so its origin is at `x`, `y`, `z`. Its fronts face -y at rotation 0, +x at 1,
/// +y at 2 and -x at 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Where the piece's origin stands along the room's x axis, in millimeters.
    pub x: Length,
    /// Where the piece's origin stands along the room's y axis, in millimeters.
    pub y: Length,
    /// The height of the piece's origin above the room's floor, in millimeters: 0 for a
    /// piece on the floor, more for a wall unit.
    pub z: Length,
    /// Quarter turns counterclockwise seen from above, from 0 to 3: 0 leaves the fronts
    /// facing -y, 1 turns them to face +x, 2 to face +y and 3 to face -x.
    #[serde(default)]
    pub rotation: u8,
}

impl Placement {
    /// Where `point`, in the piece's frame, ends up in the room.
    pub fn point(&self, point: Vec3) -> Vec3 {
        let (mut x, mut y) = (point.x, point.y);
        for _ in 0..self.rotation % 4 {
            (x, y) = (-y, x);
        }
        Vec3::new(x + self.x, y + self.y, point.z + self.z)
    }

    /// Where a box in the piece's frame ends up in the room. Quarter turns keep boxes
    /// square to the axes, so this is exact.
    pub fn aabb(&self, bounds: &Aabb) -> Aabb {
        Aabb::from_corners(self.point(bounds.min), self.point(bounds.max))
    }

    /// Which way `direction`, in the piece's frame, points in the room.
    pub fn direction(&self, direction: Direction) -> Direction {
        let mut turned = direction;
        for _ in 0..self.rotation % 4 {
            turned = match turned {
                Direction::PosX => Direction::PosY,
                Direction::PosY => Direction::NegX,
                Direction::NegX => Direction::NegY,
                Direction::NegY => Direction::PosX,
                vertical => vertical,
            };
        }
        turned
    }

    /// Why this placement can't be used, or `None` if it can: a position more than
    /// [`PLACEMENT_LIMIT`] from the room's origin, or a rotation past 3.
    pub fn problem(&self) -> Option<String> {
        for (axis, value) in [("x", self.x), ("y", self.y), ("z", self.z)] {
            if value > PLACEMENT_LIMIT || value < -PLACEMENT_LIMIT {
                return Some(format!(
                    "{axis} is {value} mm, more than the {PLACEMENT_LIMIT} mm (100 m) a piece may stand from the room's origin; give a position between {} and {PLACEMENT_LIMIT}",
                    -PLACEMENT_LIMIT
                ));
            }
        }
        if self.rotation > 3 {
            return Some(format!(
                "rotation is {}, but it counts quarter turns from 0 to 3: 0 for none, 1 for 90 degrees counterclockwise seen from above, 2 for 180 and 3 for 270",
                self.rotation
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{Connection, ConnectionId, Joint};
    use crate::geometry::{Aabb, Axis, Direction, Vec3};
    use crate::hardware::HardwareId;
    use crate::material::{EdgeBandId, MaterialId};
    use crate::part::{Part, PartId, Role};
    use crate::units::Length;
    use std::collections::BTreeMap;

    fn part(id: u32, label: &str, role: Role, min: Vec3, max: Vec3, thickness_axis: Axis) -> Part {
        Part {
            id: PartId(id),
            label: label.to_string(),
            role,
            material: MaterialId::new("melamine-white-18"),
            bounds: Aabb::from_corners(min, max),
            thickness_axis,
            grain_axis: None,
            edge_banding: BTreeMap::new(),
            features: Vec::new(),
        }
    }

    fn two_part_piece() -> Piece {
        Piece {
            id: PieceId(0),
            name: "Test".to_string(),
            parts: vec![
                part(
                    0,
                    "A",
                    Role::Side,
                    Vec3::mm(0, 0, 0),
                    Vec3::mm(18, 300, 700),
                    Axis::X,
                ),
                part(
                    1,
                    "B",
                    Role::Bottom,
                    Vec3::mm(18, 0, 0),
                    Vec3::mm(500, 300, 18),
                    Axis::Z,
                ),
            ],
            connections: vec![Connection {
                id: ConnectionId(0),
                host: PartId(0),
                guest: PartId(1),
                joint: Joint::Confirmat {
                    screw: HardwareId::new("confirmat-7x50"),
                },
            }],
            placement: None,
        }
    }

    #[test]
    fn finds_parts_by_id_and_label() {
        let piece = two_part_piece();
        assert_eq!(piece.part(PartId(1)).unwrap().label, "B");
        assert_eq!(piece.part_by_label("A").unwrap().role, Role::Side);
        assert!(piece.part_by_label("Z").is_none());
    }

    #[test]
    fn bounds_cover_every_part() {
        let piece = two_part_piece();
        assert_eq!(
            piece.bounds(),
            Some(Aabb::from_corners(
                Vec3::mm(0, 0, 0),
                Vec3::mm(500, 300, 700)
            ))
        );
    }

    #[test]
    fn part_helpers() {
        let side = &two_part_piece().parts[0];
        assert_eq!(side.thickness(), Length::mm(18));
        assert_eq!(side.face_axes(), [Axis::Y, Axis::Z]);
        assert_eq!(Role::FixedShelf.as_str(), "fixed_shelf");
        assert_eq!(
            serde_json::to_string(&Role::FixedShelf).unwrap(),
            "\"fixed_shelf\""
        );
    }

    #[test]
    fn edge_banding_serializes_with_direction_keys() {
        let mut side = two_part_piece().parts[0].clone();
        side.edge_banding
            .insert(Direction::NegY, EdgeBandId::new("pvc-2"));
        let json = serde_json::to_value(&side).unwrap();
        assert_eq!(json["edge_banding"]["neg_y"], "pvc-2");
    }

    #[test]
    fn edges_exclude_the_thickness_faces() {
        let side = &two_part_piece().parts[0];
        assert!(side.is_edge(Direction::NegY));
        assert!(side.is_edge(Direction::PosZ));
        assert!(!side.is_edge(Direction::PosX));
        assert!(!side.is_edge(Direction::NegX));
    }

    #[test]
    fn empty_piece_has_no_bounds() {
        let piece = Piece {
            id: PieceId(1),
            name: "Empty".to_string(),
            parts: vec![],
            connections: vec![],
            placement: None,
        };
        assert_eq!(piece.bounds(), None);
    }

    #[test]
    fn piece_round_trips_through_json() {
        let mut piece = two_part_piece();
        piece.parts[0]
            .edge_banding
            .insert(Direction::NegY, EdgeBandId::new("pvc-2"));
        let json = serde_json::to_string(&piece).unwrap();
        let back: Piece = serde_json::from_str(&json).unwrap();
        assert_eq!(back, piece);
    }

    #[test]
    fn a_piece_without_a_placement_reads_and_writes_as_before() {
        let piece = two_part_piece();
        let json = serde_json::to_value(&piece).unwrap();
        assert!(json.get("placement").is_none(), "{json}");
        let back: Piece = serde_json::from_value(json).unwrap();
        assert_eq!(back.placement, None);
    }

    #[test]
    fn a_placement_round_trips_through_json() {
        let mut piece = two_part_piece();
        piece.placement = Some(Placement {
            x: Length::mm(1200),
            y: Length::tenth_mm(-5),
            z: Length::mm(1450),
            rotation: 3,
        });
        let json = serde_json::to_value(&piece).unwrap();
        assert_eq!(
            json["placement"],
            serde_json::json!({ "x": "1200", "y": "-0.5", "z": "1450", "rotation": 3 })
        );
        let back: Piece = serde_json::from_value(json).unwrap();
        assert_eq!(back, piece);
        // Rotation may be left out, and lengths may be numbers.
        let short: Placement =
            serde_json::from_value(serde_json::json!({ "x": 10, "y": 0, "z": 0 })).unwrap();
        assert_eq!(short.rotation, 0);
        assert_eq!(short.x, Length::mm(10));
    }

    /// The point 600 to the right, 560 back and 100 up, in a piece standing at
    /// (1000, 2000, 50), for each rotation.
    #[test]
    fn a_placement_turns_about_the_origin_then_moves() {
        let at = |rotation| Placement {
            x: Length::mm(1000),
            y: Length::mm(2000),
            z: Length::mm(50),
            rotation,
        };
        let point = Vec3::mm(600, 560, 100);
        assert_eq!(at(0).point(point), Vec3::mm(1600, 2560, 150));
        assert_eq!(at(1).point(point), Vec3::mm(440, 2600, 150));
        assert_eq!(at(2).point(point), Vec3::mm(400, 1440, 150));
        assert_eq!(at(3).point(point), Vec3::mm(1560, 1400, 150));
        // The fronts face -y unturned, and turn to +x, +y and -x.
        let facing: Vec<Direction> = (0..4).map(|r| at(r).direction(Direction::NegY)).collect();
        assert_eq!(
            facing,
            vec![
                Direction::NegY,
                Direction::PosX,
                Direction::PosY,
                Direction::NegX
            ]
        );
        assert_eq!(at(1).direction(Direction::PosZ), Direction::PosZ);
        assert_eq!(at(1).direction(Direction::PosX), Direction::PosY);
    }

    #[test]
    fn world_bounds_follow_the_placement() {
        let mut piece = two_part_piece();
        assert_eq!(piece.world_bounds(), piece.bounds());
        piece.placement = Some(Placement {
            x: Length::mm(300),
            y: Length::mm(0),
            z: Length::mm(0),
            rotation: 1,
        });
        // 500 wide and 300 deep, turned a quarter: 300 along x, 500 along y.
        assert_eq!(
            piece.world_bounds(),
            Some(Aabb::from_corners(
                Vec3::mm(0, 0, 0),
                Vec3::mm(300, 500, 700)
            ))
        );
    }

    #[test]
    fn a_placement_far_away_or_overturned_has_a_problem() {
        let fine = Placement {
            x: PLACEMENT_LIMIT,
            y: -PLACEMENT_LIMIT,
            z: Length::ZERO,
            rotation: 3,
        };
        assert_eq!(fine.problem(), None);
        let far = Placement {
            z: PLACEMENT_LIMIT + Length::from_um(1),
            ..fine
        };
        assert_eq!(
            far.problem().unwrap(),
            "z is 100000.001 mm, more than the 100000 mm (100 m) a piece may stand from the room's origin; give a position between -100000 and 100000"
        );
        let turned = Placement {
            rotation: 4,
            ..fine
        };
        assert_eq!(
            turned.problem().unwrap(),
            "rotation is 4, but it counts quarter turns from 0 to 3: 0 for none, 1 for 90 degrees counterclockwise seen from above, 2 for 180 and 3 for 270"
        );
    }

    #[test]
    fn unit_joints_serialize_as_a_bare_tag() {
        assert_eq!(
            serde_json::to_value(Joint::BackGroove).unwrap(),
            serde_json::json!({ "type": "back_groove" })
        );
    }

    #[test]
    fn role_names_match_serde() {
        for role in [
            Role::Side,
            Role::Bottom,
            Role::Top,
            Role::Back,
            Role::FixedShelf,
            Role::AdjustableShelf,
            Role::Plinth,
            Role::Door,
            Role::DrawerFront,
            Role::DrawerSide,
            Role::DrawerBoxFront,
            Role::DrawerBoxBack,
            Role::DrawerBottom,
        ] {
            assert_eq!(serde_json::to_value(role).unwrap(), role.as_str());
        }
    }

    #[test]
    fn joints_serialize_with_a_type_tag() {
        let joint = Joint::CamDowel {
            cam: HardwareId::new("cam-15"),
            dowel: HardwareId::new("dowel-8x30"),
        };
        let json = serde_json::to_value(&joint).unwrap();
        assert_eq!(json["type"], "cam_dowel");
        assert_eq!(json["cam"], "cam-15");
    }
}
