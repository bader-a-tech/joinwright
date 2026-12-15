//! Parts must not share volume, except a panel sitting in a groove cut for it.

use crate::report::{Code, Issue};
use joinwright_core::connection::Connection;
use joinwright_core::feature::Feature;
use joinwright_core::geometry::Aabb;
use joinwright_core::part::Part;
use joinwright_core::piece::Piece;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    for (i, a) in piece.parts.iter().enumerate() {
        for b in &piece.parts[i + 1..] {
            let Some(shared) = a.bounds.intersection(&b.bounds) else {
                continue;
            };
            if !in_a_groove(piece, a, b, &shared) {
                out.push(Issue::error(
                    Code::Collision,
                    piece,
                    &[a.label.as_str(), b.label.as_str()],
                    format!("parts {} and {} overlap", a.label, b.label),
                ));
            }
        }
    }
}

/// True when the shared volume lies inside a groove in one of the parts, cut by a
/// connection between the two.
fn in_a_groove(piece: &Piece, a: &Part, b: &Part, shared: &Aabb) -> bool {
    let joins = |c: &&Connection| {
        (c.host == a.id && c.guest == b.id) || (c.host == b.id && c.guest == a.id)
    };
    let joined: Vec<_> = piece
        .connections
        .iter()
        .filter(joins)
        .map(|c| c.id)
        .collect();
    [a, b].iter().any(|part| {
        part.features.iter().any(|f| match f {
            Feature::Groove(groove) => {
                joined.contains(&groove.connection) && groove.region.contains(shared)
            }
            Feature::Hole(_) => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::connection::{ConnectionId, Joint};
    use joinwright_core::feature::Groove;
    use joinwright_core::geometry::{Axis, Vec3};
    use joinwright_core::material::MaterialId;
    use joinwright_core::part::{PartId, Role};
    use joinwright_core::piece::PieceId;
    use std::collections::BTreeMap;

    fn bx(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
        Aabb::from_corners(Vec3::mm(min.0, min.1, min.2), Vec3::mm(max.0, max.1, max.2))
    }

    fn part(id: u32, label: &str, bounds: Aabb, thickness_axis: Axis) -> Part {
        Part {
            id: PartId(id),
            label: label.to_string(),
            role: Role::Side,
            material: MaterialId::new("melamine-white-18"),
            bounds,
            thickness_axis,
            grain_axis: None,
            edge_banding: BTreeMap::new(),
            features: Vec::new(),
        }
    }

    fn groove(connection: u32, region: Aabb) -> Feature {
        Feature::Groove(Groove {
            connection: ConnectionId(connection),
            region,
        })
    }

    /// A side A, a back B whose edge sits 8 mm into A, and a shelf C well clear of
    /// both. Connection 0 joins A and B, connection 1 joins A and C.
    fn piece() -> Piece {
        let side = part(0, "A", bx((0, 0, 0), (18, 300, 100)), Axis::X);
        let back = part(1, "B", bx((10, 286, 0), (50, 290, 100)), Axis::Y);
        let shelf = part(2, "C", bx((18, 0, 40), (50, 200, 58)), Axis::Z);
        let joint = |id, host, guest| Connection {
            id: ConnectionId(id),
            host: PartId(host),
            guest: PartId(guest),
            joint: Joint::BackGroove,
        };
        Piece {
            id: PieceId(0),
            name: "Test".to_string(),
            parts: vec![side, back, shelf],
            connections: vec![joint(0, 0, 1), joint(1, 0, 2)],
            placement: None,
        }
    }

    /// The overlap between A and B.
    fn overlap() -> Aabb {
        bx((10, 286, 0), (18, 290, 100))
    }

    fn collisions(piece: &Piece) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        check(piece, &mut out);
        assert!(out.iter().all(|i| i.code == Code::Collision));
        out.into_iter().map(|i| i.parts).collect()
    }

    fn a_and_b() -> Vec<Vec<String>> {
        vec![vec!["A".to_string(), "B".to_string()]]
    }

    #[test]
    fn a_panel_with_no_groove_collides() {
        assert_eq!(collisions(&piece()), a_and_b());
    }

    #[test]
    fn a_groove_in_either_part_allows_the_overlap() {
        let mut in_side = piece();
        in_side.parts[0].features.push(groove(0, overlap()));
        assert_eq!(collisions(&in_side), Vec::<Vec<String>>::new());

        let mut in_back = piece();
        in_back.parts[1].features.push(groove(0, overlap()));
        assert_eq!(collisions(&in_back), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_groove_covering_only_part_of_the_overlap_collides() {
        let mut piece = piece();
        piece.parts[0]
            .features
            .push(groove(0, bx((10, 286, 0), (18, 290, 50))));
        assert_eq!(collisions(&piece), a_and_b());
    }

    #[test]
    fn a_groove_from_a_connection_to_another_part_collides() {
        let mut piece = piece();
        piece.parts[0].features.push(groove(1, overlap()));
        assert_eq!(collisions(&piece), a_and_b());
    }

    #[test]
    fn parts_that_only_touch_do_not_collide() {
        let mut piece = piece();
        piece.parts[1].bounds = bx((18, 286, 0), (50, 290, 100));
        assert_eq!(collisions(&piece), Vec::<Vec<String>>::new());
    }
}
