//! A piece of furniture: its parts and how they connect.

use crate::connection::Connection;
use crate::geometry::Aabb;
use crate::part::{Part, PartId};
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
