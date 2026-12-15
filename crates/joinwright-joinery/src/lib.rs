//! Joinery: turns each connection of a piece into exact holes and grooves.

mod connectors;
mod fittings;
mod frame;
mod panels;
mod stations;

pub use fittings::{
    FrontScrewError, HandleError, HingeError, KeepOut, LegError, front_screws, handle, hinge, legs,
    runner,
};
pub use frame::{FrameError, JointFrame, edge_to_face, facing};
pub use panels::{back_groove, shelf_pins};
pub use stations::{TooShort, dowels, stations};

pub use connectors::{JointContext, back_screws, cam_dowel, confirmat};

use joinwright_core::catalog::{Catalog, Rules};
use joinwright_core::connection::{Connection, ConnectionId, Joint};
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Aabb, Direction, Vec3};
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::part::{Part, PartId};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use std::collections::BTreeMap;
use thiserror::Error;

/// A feature and the part it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub part: PartId,
    pub feature: Feature,
}

/// What to drill: the kind of hole, its size, and whether it goes right through.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bore {
    kind: HoleKind,
    diameter: Length,
    depth: Length,
    through: bool,
}

pub(crate) fn blind(kind: HoleKind, diameter: Length, depth: Length) -> Bore {
    Bore {
        kind,
        diameter,
        depth,
        through: false,
    }
}

pub(crate) fn through(kind: HoleKind, diameter: Length, depth: Length) -> Bore {
    Bore {
        kind,
        diameter,
        depth,
        through: true,
    }
}

/// A hole in `part`, entering at `entry` and drilled along `direction`.
pub(crate) fn drill(
    connection: ConnectionId,
    part: PartId,
    entry: Vec3,
    direction: Direction,
    bore: Bore,
) -> Placed {
    Placed {
        part,
        feature: Feature::Hole(Hole {
            connection,
            kind: bore.kind,
            entry,
            direction,
            diameter: bore.diameter,
            depth: bore.depth,
            through: bore.through,
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum JoineryError {
    #[error("connection {} refers to a part that does not exist", .connection.0)]
    MissingPart { connection: ConnectionId },
    #[error("connection {}: unknown hardware {id:?}", .connection.0)]
    UnknownHardware {
        connection: ConnectionId,
        id: String,
    },
    #[error("connection {}: hardware {id:?} is not a {expected}", .connection.0)]
    WrongHardwareKind {
        connection: ConnectionId,
        id: String,
        expected: &'static str,
    },
    #[error("connection {}: parts {host} and {guest} do not meet as the joint needs ({problem:?})", .connection.0)]
    BadFrame {
        connection: ConnectionId,
        host: String,
        guest: String,
        problem: FrameError,
    },
    #[error("connection {}: the joint is {length} mm long, but needs at least {min} mm", .connection.0)]
    JointTooShort {
        connection: ConnectionId,
        length: Length,
        min: Length,
    },
    #[error("connection {}: back {back} does not reach into part {host}", .connection.0)]
    NoGroove {
        connection: ConnectionId,
        host: String,
        back: String,
    },
    #[error("connection {}: a {depth} mm feature in part {label} leaves less than {min_behind} mm of its {available} mm", .connection.0)]
    TooDeep {
        connection: ConnectionId,
        label: String,
        depth: Length,
        available: Length,
        min_behind: Length,
    },
    #[error("connection {}: the screw is too short to reach through part {label}", .connection.0)]
    ScrewTooShort {
        connection: ConnectionId,
        label: String,
    },
    #[error("connection {}: a feature leaves part {label}", .connection.0)]
    LeavesPart {
        connection: ConnectionId,
        label: String,
    },
    #[error("connection {}: part {label} can't stand on these legs: {problem}", .connection.0)]
    BadLegs {
        connection: ConnectionId,
        label: String,
        problem: LegError,
    },
    #[error("connection {}: front {label} can't take its handle: {problem}", .connection.0)]
    BadHandle {
        connection: ConnectionId,
        label: String,
        problem: HandleError,
    },
    #[error("connection {}: door {door} is {height} mm high, taller than the {max} mm the hinge table goes to; split it into two doors", .connection.0)]
    DoorTooTall {
        connection: ConnectionId,
        door: String,
        height: Length,
        max: Length,
    },
    #[error("connection {}: the hinge of door {door} ideally at {ideal} mm finds no clear row, because part {panel} is in the way; move {panel} or change the door's height", .connection.0)]
    HingeBlocked {
        connection: ConnectionId,
        door: String,
        panel: String,
        ideal: Length,
    },
}

/// Regenerates every part's holes and grooves from the piece's connections. Existing
/// features are replaced, so compiling twice gives the same piece.
pub fn compile(piece: &Piece, catalog: &Catalog) -> Result<Piece, JoineryError> {
    let centers = group_centers(piece);
    let mut placed = Vec::new();
    for connection in &piece.connections {
        placed.extend(place(piece, connection, catalog, &centers)?);
    }
    let mut compiled = piece.clone();
    for part in &mut compiled.parts {
        part.features.clear();
    }
    for p in placed {
        let part = compiled
            .parts
            .iter_mut()
            .find(|part| part.id == p.part)
            .expect("features are placed on parts of the piece");
        part.features.push(p.feature);
    }
    Ok(compiled)
}

fn center_of(bounds: &Aabb) -> Vec3 {
    let size = bounds.size();
    bounds.min + Vec3::new(size.x / 2, size.y / 2, size.z / 2)
}

/// True for the joints that hold a box together: a carcass or a drawer box, with its
/// back or bottom and its shelves. Fronts, runners and fittings hang on a box without
/// making it bigger.
fn is_structural(joint: &Joint) -> bool {
    match joint {
        Joint::CamDowel { .. }
        | Joint::Confirmat { .. }
        | Joint::BackGroove
        | Joint::BackScrews { .. }
        | Joint::ShelfPins { .. } => true,
        Joint::Hinge { .. }
        | Joint::Runner { .. }
        | Joint::FrontScrews { .. }
        | Joint::Handle { .. }
        | Joint::Leg { .. } => false,
    }
}

/// The middle of each part's structural group: the parts joined to it, directly or
/// through others, by the joints that hold a box together, and the middle of the box
/// around them all. Joinery measures "toward the inside" from here, so a cam housing
/// or a groove faces the middle of its own box, and adding fronts, a base or a part
/// outside the box never moves it.
pub fn group_centers(piece: &Piece) -> BTreeMap<PartId, Vec3> {
    let index: BTreeMap<PartId, usize> = piece
        .parts
        .iter()
        .enumerate()
        .map(|(i, part)| (part.id, i))
        .collect();
    let mut parent: Vec<usize> = (0..piece.parts.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for connection in piece.connections.iter().filter(|c| is_structural(&c.joint)) {
        if let (Some(&a), Some(&b)) = (index.get(&connection.host), index.get(&connection.guest)) {
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut bounds: BTreeMap<usize, Aabb> = BTreeMap::new();
    for (i, part) in piece.parts.iter().enumerate() {
        bounds
            .entry(root(&mut parent, i))
            .and_modify(|b| *b = b.union(&part.bounds))
            .or_insert(part.bounds);
    }
    piece
        .parts
        .iter()
        .enumerate()
        .map(|(i, part)| (part.id, center_of(&bounds[&root(&mut parent, i)])))
        .collect()
}

fn place(
    piece: &Piece,
    connection: &Connection,
    catalog: &Catalog,
    centers: &BTreeMap<PartId, Vec3>,
) -> Result<Vec<Placed>, JoineryError> {
    let id = connection.id;
    let missing = || JoineryError::MissingPart { connection: id };
    let host = piece.part(connection.host).ok_or_else(missing)?;
    let guest = piece.part(connection.guest).ok_or_else(missing)?;
    let center = centers
        .get(&host.id)
        .copied()
        .unwrap_or_else(|| center_of(&host.bounds));
    let rules = &catalog.rules;
    let bad_frame = |problem| JoineryError::BadFrame {
        connection: id,
        host: host.label.clone(),
        guest: guest.label.clone(),
        problem,
    };
    let too_short = |short: TooShort| JoineryError::JointTooShort {
        connection: id,
        length: short.length,
        min: short.min,
    };
    let screw_too_short = || JoineryError::ScrewTooShort {
        connection: id,
        label: host.label.clone(),
    };

    let placed = match &connection.joint {
        Joint::CamDowel { cam, dowel } => {
            let HardwareKind::CamLock(cam_spec) = hardware(catalog, id, cam)? else {
                return Err(wrong_kind(id, cam, "cam_lock"));
            };
            let HardwareKind::Dowel(dowel_spec) = hardware(catalog, id, dowel)? else {
                return Err(wrong_kind(id, dowel, "dowel"));
            };
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            cam_dowel(
                &joint(id, host, guest, frame, rules, center),
                cam_spec,
                dowel_spec,
                &at,
            )
        }
        Joint::Confirmat { screw } => {
            let HardwareKind::Confirmat(spec) = hardware(catalog, id, screw)? else {
                return Err(wrong_kind(id, screw, "confirmat"));
            };
            if spec.screw_length <= host.thickness() {
                return Err(screw_too_short());
            }
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            confirmat(&joint(id, host, guest, frame, rules, center), spec, &at)
        }
        Joint::BackScrews { screw } => {
            let HardwareKind::Screw(spec) = hardware(catalog, id, screw)? else {
                return Err(wrong_kind(id, screw, "screw"));
            };
            if spec.length <= host.thickness() {
                return Err(screw_too_short());
            }
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            back_screws(&joint(id, host, guest, frame, rules, center), spec, &at)
        }
        Joint::ShelfPins { pin } => {
            let HardwareKind::ShelfPin(spec) = hardware(catalog, id, pin)? else {
                return Err(wrong_kind(id, pin, "shelf_pin"));
            };
            let frame = facing(host, guest).map_err(bad_frame)?;
            shelf_pins(&joint(id, host, guest, frame, rules, center), spec).map_err(too_short)?
        }
        Joint::BackGroove => {
            let groove = back_groove(id, host, guest, rules, center).ok_or_else(|| {
                JoineryError::NoGroove {
                    connection: id,
                    host: host.label.clone(),
                    back: guest.label.clone(),
                }
            })?;
            vec![groove]
        }
        Joint::Hinge { hinge } => {
            let HardwareKind::Hinge(spec) = hardware(catalog, id, hinge)? else {
                return Err(wrong_kind(id, hinge, "hinge"));
            };
            let keep_out: Vec<KeepOut<'_>> = piece
                .connections
                .iter()
                .filter(|c| !matches!(c.joint, Joint::Hinge { .. }))
                .filter_map(|c| {
                    let other = match (c.host == host.id, c.guest == host.id) {
                        (true, false) => c.guest,
                        (false, true) => c.host,
                        _ => return None,
                    };
                    piece.part(other).map(|part| KeepOut {
                        label: &part.label,
                        bounds: part.bounds,
                    })
                })
                .collect();
            fittings::hinge(id, host, guest, spec, rules, &keep_out).map_err(|e| match e {
                HingeError::NotInFront => bad_frame(FrameError::NotTouching),
                HingeError::TooTall { height, max } => JoineryError::DoorTooTall {
                    connection: id,
                    door: guest.label.clone(),
                    height,
                    max,
                },
                HingeError::Blocked { ideal, panel } => JoineryError::HingeBlocked {
                    connection: id,
                    door: guest.label.clone(),
                    panel,
                    ideal,
                },
            })?
        }
        Joint::Leg { leg } => {
            let HardwareKind::Leg(spec) = hardware(catalog, id, leg)? else {
                return Err(wrong_kind(id, leg, "leg"));
            };
            let set: Vec<ConnectionId> = piece
                .connections
                .iter()
                .filter(|c| matches!(c.joint, Joint::Leg { .. }) && c.host == host.id)
                .map(|c| c.id)
                .collect();
            let index = set
                .iter()
                .position(|&c| c == id)
                .expect("the connection is one of its part's legs");
            fittings::legs(id, host, spec, index, set.len(), rules).map_err(|problem| {
                JoineryError::BadLegs {
                    connection: id,
                    label: host.label.clone(),
                    problem,
                }
            })?
        }
        Joint::Runner { runner } => {
            let HardwareKind::Runner(spec) = hardware(catalog, id, runner)? else {
                return Err(wrong_kind(id, runner, "runner"));
            };
            fittings::runner(id, host, guest, spec).map_err(bad_frame)?
        }
        Joint::FrontScrews { screw } => {
            let HardwareKind::Screw(spec) = hardware(catalog, id, screw)? else {
                return Err(wrong_kind(id, screw, "screw"));
            };
            fittings::front_screws(id, host, guest, spec).map_err(|e| match e {
                FrontScrewError::NotTouching => bad_frame(FrameError::NotTouching),
                FrontScrewError::TooShort => screw_too_short(),
            })?
        }
        Joint::Handle { handle, at } => {
            let HardwareKind::Handle(spec) = hardware(catalog, id, handle)? else {
                return Err(wrong_kind(id, handle, "handle"));
            };
            let hinged_left = piece
                .connections
                .iter()
                .find(|c| matches!(c.joint, Joint::Hinge { .. }) && c.guest == host.id)
                .and_then(|c| piece.part(c.host))
                .map(|side| fittings::center_x(side) < fittings::center_x(host));
            fittings::handle(id, host, spec, *at, hinged_left, rules).map_err(|problem| {
                JoineryError::BadHandle {
                    connection: id,
                    label: host.label.clone(),
                    problem,
                }
            })?
        }
    };
    for p in &placed {
        check_feature(id, piece, p, rules)?;
    }
    Ok(placed)
}

fn joint<'a>(
    connection: ConnectionId,
    host: &'a Part,
    guest: &'a Part,
    frame: JointFrame,
    rules: &'a Rules,
    group_center: Vec3,
) -> JointContext<'a> {
    JointContext {
        connection,
        host,
        guest,
        frame,
        rules,
        group_center,
    }
}

fn hardware<'a>(
    catalog: &'a Catalog,
    connection: ConnectionId,
    id: &HardwareId,
) -> Result<&'a HardwareKind, JoineryError> {
    catalog
        .hardware(id)
        .map(|h| &h.kind)
        .ok_or_else(|| JoineryError::UnknownHardware {
            connection,
            id: id.0.clone(),
        })
}

fn wrong_kind(connection: ConnectionId, id: &HardwareId, expected: &'static str) -> JoineryError {
    JoineryError::WrongHardwareKind {
        connection,
        id: id.0.clone(),
        expected,
    }
}

/// Rejects a hole or groove that leaves its part, or a blind one that leaves less than
/// `min_material_behind_hole`.
fn check_feature(
    connection: ConnectionId,
    piece: &Piece,
    placed: &Placed,
    rules: &Rules,
) -> Result<(), JoineryError> {
    let part = piece
        .part(placed.part)
        .expect("features are placed on parts of the piece");
    let inside = match &placed.feature {
        Feature::Hole(hole) => part.bounds.contains(&hole.envelope()),
        Feature::Groove(groove) => part.bounds.contains(&groove.region),
    };
    if !inside {
        return Err(JoineryError::LeavesPart {
            connection,
            label: part.label.clone(),
        });
    }
    let (depth, available) = match &placed.feature {
        Feature::Hole(hole) if hole.through => return Ok(()),
        Feature::Hole(hole) => (hole.depth, part.bounds.extent(hole.direction.axis())),
        Feature::Groove(groove) => (groove.region.extent(part.thickness_axis), part.thickness()),
    };
    if depth + rules.min_material_behind_hole > available {
        return Err(JoineryError::TooDeep {
            connection,
            label: part.label.clone(),
            depth,
            available,
            min_behind: rules.min_material_behind_hole,
        });
    }
    Ok(())
}
