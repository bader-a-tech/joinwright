//! Checks that a piece is well formed before anything measures it: sane sizes, unique
//! ids and labels, real references, banding only on edges, the right thickness, and
//! grain across the face.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Axis;
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use std::collections::BTreeSet;

/// No coordinate may lie further than 100 m from the origin, so sizes never overflow.
const MAX_COORDINATE: Length = Length::mm(100_000);
/// No part may be longer than 10 m on any axis.
const MAX_EXTENT: Length = Length::mm(10_000);

pub(crate) fn check(piece: &Piece, catalog: &Catalog, out: &mut Vec<Issue>) {
    let mut ids = BTreeSet::new();
    let mut labels = BTreeSet::new();
    for part in &piece.parts {
        let label = part.label.as_str();
        if !ids.insert(part.id) {
            out.push(Issue::error(
                Code::DuplicateId,
                piece,
                &[label],
                format!("part id {} is used twice", part.id.0),
            ));
        }
        if !labels.insert(label) {
            out.push(Issue::error(
                Code::DuplicateLabel,
                piece,
                &[label],
                format!("label {label} is used twice"),
            ));
        }
        let coordinates = [part.bounds.min, part.bounds.max];
        let sane = coordinates.iter().all(|corner| {
            Axis::ALL
                .iter()
                .all(|&a| corner.get(a) >= -MAX_COORDINATE && corner.get(a) <= MAX_COORDINATE)
        });
        if !sane {
            out.push(Issue::error(
                Code::PartSize,
                piece,
                &[label],
                format!("part {label} lies more than 100 m from the origin"),
            ));
            continue;
        }
        for axis in Axis::ALL {
            let extent = part.bounds.extent(axis);
            if extent <= Length::ZERO || extent > MAX_EXTENT {
                out.push(Issue::error(
                    Code::PartSize,
                    piece,
                    &[label],
                    format!("part {label} is {extent} mm along {axis:?}; it must be above 0 and at most 10000 mm"),
                ));
            }
        }
        for &direction in part.edge_banding.keys() {
            if !part.is_edge(direction) {
                out.push(Issue::error(
                    Code::BandOnFace,
                    piece,
                    &[label],
                    format!("part {label} has edge banding on a face ({direction:?}); only edges can be banded"),
                ));
            }
        }
        match catalog.material(&part.material) {
            None => out.push(Issue::error(
                Code::UnknownMaterial,
                piece,
                &[label],
                format!("part {label} uses unknown material {:?}", part.material.0),
            )),
            Some(material) if part.thickness() != material.thickness => out.push(Issue::error(
                Code::ThicknessMismatch,
                piece,
                &[label],
                format!(
                    "part {label} is {} mm thick, but {:?} is {} mm",
                    part.thickness(),
                    material.id.0,
                    material.thickness
                ),
            )),
            Some(_) => {}
        }
        let [a, b] = part.face_axes();
        if part.thickness() > part.bounds.extent(a) || part.thickness() > part.bounds.extent(b) {
            out.push(Issue::error(
                Code::ThicknessAxis,
                piece,
                &[label],
                format!("part {label}'s thickness axis is not its thinnest direction"),
            ));
        }
        if part.grain_axis == Some(part.thickness_axis) {
            out.push(Issue::error(
                Code::GrainAxis,
                piece,
                &[label],
                format!("part {label} has its grain running through its thickness"),
            ));
        }
    }
    for connection in &piece.connections {
        let (host, guest) = (piece.part(connection.host), piece.part(connection.guest));
        let known: Vec<&str> = [host, guest]
            .iter()
            .flatten()
            .map(|p| p.label.as_str())
            .collect();
        if host.is_none() || guest.is_none() {
            out.push(Issue::error(
                Code::MissingPart,
                piece,
                &known,
                format!(
                    "connection {} refers to a part that does not exist",
                    connection.id.0
                ),
            ));
        } else if connection.host == connection.guest {
            out.push(Issue::error(
                Code::SelfConnection,
                piece,
                &known[..1],
                format!("connection {} joins a part to itself", connection.id.0),
            ));
        }
    }
}
