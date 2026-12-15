//! Collects a piece's parts and connections in a fixed order, so labels are
//! deterministic.

use crate::connection::{Connection, ConnectionId, Joint};
use crate::geometry::{Aabb, Axis, Direction, Vec3};
use crate::label::label_for_index;
use crate::material::{EdgeBandId, MaterialId};
use crate::part::{Part, PartId, Role};
use crate::piece::{Piece, PieceId};
use std::collections::BTreeMap;

pub(super) struct Builder {
    id: PieceId,
    name: String,
    front_band: Option<EdgeBandId>,
    parts: Vec<Part>,
    connections: Vec<Connection>,
}

impl Builder {
    pub(super) fn new(id: PieceId, name: &str, front_band: Option<EdgeBandId>) -> Self {
        Builder {
            id,
            name: name.to_string(),
            front_band,
            parts: Vec::new(),
            connections: Vec::new(),
        }
    }

    /// Adds a panel spanning `a`, the minimum corner, to `b`, the maximum corner.
    /// The front edge band goes on the -Y edge, which exists unless the board's
    /// thickness runs along Y.
    pub(super) fn panel(
        &mut self,
        role: Role,
        material: &MaterialId,
        a: Vec3,
        b: Vec3,
        thickness_axis: Axis,
        grain_axis: Option<Axis>,
    ) -> PartId {
        assert!(
            a.x <= b.x && a.y <= b.y && a.z <= b.z,
            "{role:?} panel has reversed corners {a:?} and {b:?}"
        );
        let index = self.parts.len();
        let id = PartId(index as u32);
        let mut edge_banding = BTreeMap::new();
        if thickness_axis != Axis::Y
            && let Some(band) = &self.front_band
        {
            edge_banding.insert(Direction::NegY, band.clone());
        }
        self.parts.push(Part {
            id,
            label: label_for_index(index),
            role,
            material: material.clone(),
            bounds: Aabb::from_corners(a, b),
            thickness_axis,
            grain_axis,
            edge_banding,
            features: Vec::new(),
        });
        id
    }

    /// Bands every edge of `part` with `band`, replacing any banding it had. Fronts
    /// are banded this way, on all four edges.
    pub(super) fn band_all_edges(&mut self, part: PartId, band: &EdgeBandId) {
        let part = &mut self.parts[part.0 as usize];
        part.edge_banding = Direction::ALL
            .into_iter()
            .filter(|&direction| part.is_edge(direction))
            .map(|direction| (direction, band.clone()))
            .collect();
    }

    /// Takes every edge band off `part`. Drawer box parts are left plain.
    pub(super) fn unband(&mut self, part: PartId) {
        self.parts[part.0 as usize].edge_banding.clear();
    }

    pub(super) fn connect(&mut self, host: PartId, guest: PartId, joint: Joint) {
        let id = ConnectionId(self.connections.len() as u32);
        self.connections.push(Connection {
            id,
            host,
            guest,
            joint,
        });
    }

    pub(super) fn finish(self) -> Piece {
        Piece {
            id: self.id,
            name: self.name,
            parts: self.parts,
            connections: self.connections,
            placement: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::HardwareId;

    fn builder() -> Builder {
        Builder::new(PieceId(3), "Unit", Some(EdgeBandId::new("pvc-0.4")))
    }

    #[test]
    fn panels_get_letters_in_order_and_the_front_band() {
        let mut b = builder();
        let mat = MaterialId::new("melamine-white-18");
        let side = b.panel(
            Role::Side,
            &mat,
            Vec3::mm(0, 0, 0),
            Vec3::mm(18, 300, 700),
            Axis::X,
            Some(Axis::Z),
        );
        let back = b.panel(
            Role::Back,
            &MaterialId::new("hdf-3"),
            Vec3::mm(0, 297, 0),
            Vec3::mm(500, 300, 700),
            Axis::Y,
            None,
        );
        b.connect(
            back,
            side,
            Joint::BackScrews {
                screw: HardwareId::new("screw-3.5x16"),
            },
        );
        let piece = b.finish();
        assert_eq!((piece.id, piece.name.as_str()), (PieceId(3), "Unit"));
        assert_eq!(piece.parts[0].label, "A");
        assert_eq!(piece.parts[1].label, "B");
        assert_eq!(
            piece.parts[0].edge_banding,
            BTreeMap::from([(Direction::NegY, EdgeBandId::new("pvc-0.4"))])
        );
        assert!(piece.parts[1].edge_banding.is_empty());
        assert_eq!(piece.connections[0].id, ConnectionId(0));
        assert_eq!(
            (piece.connections[0].host, piece.connections[0].guest),
            (back, side)
        );
    }

    #[test]
    fn a_front_is_banded_on_all_four_edges() {
        let mut b = builder();
        let door = b.panel(
            Role::Side,
            &MaterialId::new("melamine-white-18"),
            Vec3::mm(0, -18, 0),
            Vec3::mm(500, 0, 700),
            Axis::Y,
            Some(Axis::Z),
        );
        let band = EdgeBandId::new("pvc-2");
        b.band_all_edges(door, &band);
        let piece = b.finish();
        let edges: Vec<Direction> = piece.parts[0].edge_banding.keys().copied().collect();
        assert_eq!(
            edges,
            vec![
                Direction::PosX,
                Direction::NegX,
                Direction::PosZ,
                Direction::NegZ
            ]
        );
        assert!(piece.parts[0].edge_banding.values().all(|b| b == &band));
    }
}
