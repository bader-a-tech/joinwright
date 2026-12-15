//! Checks that a piece is well formed before anything measures it: sane sizes, unique
//! ids and labels, real references, banding only on edges, the right thickness, and
//! grain across the face.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::{Feature, Hole};
use joinwright_core::geometry::{Axis, Vec3};
use joinwright_core::part::{Part, PartId};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use std::collections::{BTreeMap, BTreeSet};

/// No coordinate may lie further than 100 m from the origin, so sizes never overflow.
const MAX_COORDINATE: Length = Length::mm(100_000);
/// No part may be longer than 10 m on any axis.
const MAX_EXTENT: Length = Length::mm(10_000);

/// The part's size along `axis`, or `None` when the corners are so far apart that the
/// size does not fit in a length. Out of range parts are still checked, so nothing
/// here may overflow.
fn span(part: &Part, axis: Axis) -> Option<Length> {
    part.bounds
        .max
        .get(axis)
        .um()
        .checked_sub(part.bounds.min.get(axis).um())
        .map(Length::from_um)
}

fn coordinate_in_range(um: i64) -> bool {
    (-MAX_COORDINATE.um()..=MAX_COORDINATE.um()).contains(&um)
}

fn point_in_range(point: Vec3) -> bool {
    Axis::ALL
        .iter()
        .all(|&axis| coordinate_in_range(point.get(axis).um()))
}

/// Why a hole cannot be measured safely, if it can't. Later checks build its
/// envelope, so every point it reaches must lie in range. Nothing here may overflow.
fn hole_problem(hole: &Hole) -> Option<String> {
    if hole.depth <= Length::ZERO || hole.diameter <= Length::ZERO {
        return Some(format!(
            "has no depth or diameter ({} mm deep, {} mm wide)",
            hole.depth, hole.diameter
        ));
    }
    let far = format!("reaches more than {MAX_COORDINATE} mm from the origin");
    if !point_in_range(hole.entry) {
        return Some(far);
    }
    let axis = hole.direction.axis();
    let start = hole.entry.get(axis).um();
    let end = if hole.direction.is_positive() {
        start.checked_add(hole.depth.um())
    } else {
        start.checked_sub(hole.depth.um())
    };
    if !end.is_some_and(coordinate_in_range) {
        return Some(far);
    }
    let radius = hole.diameter.um() / 2;
    let across = Axis::ALL
        .into_iter()
        .filter(|&other| other != axis)
        .all(|other| {
            let center = hole.entry.get(other).um();
            [center.checked_sub(radius), center.checked_add(radius)]
                .into_iter()
                .all(|edge| edge.is_some_and(coordinate_in_range))
        });
    if !across {
        return Some(far);
    }
    None
}

fn check_features(piece: &Piece, part: &Part, out: &mut Vec<Issue>) {
    let label = part.label.as_str();
    for feature in &part.features {
        let problem = match feature {
            Feature::Hole(hole) => hole_problem(hole).map(|why| {
                format!(
                    "part {label} has a {:?} hole from connection {} that {why}",
                    hole.kind, hole.connection.0
                )
            }),
            Feature::Groove(groove) => {
                let sane = point_in_range(groove.region.min) && point_in_range(groove.region.max);
                (!sane).then(|| {
                    format!(
                        "part {label} has a groove from connection {} that reaches more than {MAX_COORDINATE} mm from the origin",
                        groove.connection.0
                    )
                })
            }
        };
        if let Some(message) = problem {
            out.push(Issue::error(
                Code::FeatureOutOfRange,
                piece,
                &[label],
                message,
            ));
        }
    }
}

pub(crate) fn check(piece: &Piece, catalog: &Catalog, out: &mut Vec<Issue>) {
    let mut ids: BTreeMap<PartId, &str> = BTreeMap::new();
    let mut labels = BTreeSet::new();
    for part in &piece.parts {
        let label = part.label.as_str();
        if let Some(&first) = ids.get(&part.id) {
            out.push(Issue::error(
                Code::DuplicateId,
                piece,
                &[first, label],
                format!("part id {} is used twice", part.id.0),
            ));
        } else {
            ids.insert(part.id, label);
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
                format!("part {label} lies more than {MAX_COORDINATE} mm from the origin"),
            ));
        } else {
            for axis in Axis::ALL {
                let extent = part.bounds.extent(axis);
                if extent <= Length::ZERO {
                    out.push(Issue::error(
                        Code::PartSize,
                        piece,
                        &[label],
                        format!("part {label} is empty or inverted along {axis:?} ({extent} mm)"),
                    ));
                } else if extent > MAX_EXTENT {
                    out.push(Issue::error(
                        Code::PartSize,
                        piece,
                        &[label],
                        format!(
                            "part {label} is longer than {MAX_EXTENT} mm along {axis:?} ({extent} mm)"
                        ),
                    ));
                }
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
            Some(material) => match span(part, part.thickness_axis) {
                Some(thickness) if thickness == material.thickness => {}
                Some(thickness) => out.push(Issue::error(
                    Code::ThicknessMismatch,
                    piece,
                    &[label],
                    format!(
                        "part {label} is {thickness} mm thick, but {:?} is {} mm",
                        material.id.0, material.thickness
                    ),
                )),
                None => out.push(Issue::error(
                    Code::ThicknessMismatch,
                    piece,
                    &[label],
                    format!(
                        "part {label} is too thick to measure, but {:?} is {} mm",
                        material.id.0, material.thickness
                    ),
                )),
            },
        }
        let [a, b] = part.face_axes();
        if sane
            && (part.thickness() > part.bounds.extent(a)
                || part.thickness() > part.bounds.extent(b))
        {
            out.push(Issue::error(
                Code::ThicknessAxis,
                piece,
                &[label],
                format!("part {label}'s thickness axis is not its thinnest direction"),
            ));
        }
        check_features(piece, part, out);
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
        } else if connection.joint.is_single_part() {
            if connection.host != connection.guest {
                out.push(Issue::error(
                    Code::SinglePartJoint,
                    piece,
                    &known,
                    format!(
                        "connection {} is a {} joint, which belongs to one part, but it names parts {} and {}; name the same part as host and guest",
                        connection.id.0,
                        connection.joint.name(),
                        known[0],
                        known[1]
                    ),
                ));
            }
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
