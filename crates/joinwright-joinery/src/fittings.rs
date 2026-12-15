//! Fittings that hang on one part or join a front to the carcass: legs, hinges,
//! runners, front screws and handles.

use crate::{FrameError, Placed, blind, drill, through};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::connection::HandleAt;
use joinwright_core::feature::HoleKind;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::{HandleSpec, HingeSpec, LegSpec, RunnerSpec, ScrewSpec};
use joinwright_core::part::{Part, Role};
use joinwright_core::template::fronts::{FRONT_SCREW_INSET, MIDDLE_SCREW_FROM};
use joinwright_core::units::Length;

/// Where a set of legs can't go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegError {
    /// Legs stand under a horizontal panel only.
    NotHorizontal,
    /// Legs come in a front and a back row of at least two each.
    Count(usize),
}

/// The screw pilots of leg `index` of `count` under `bottom`, for connection
/// `connection`. The legs stand in a front and a back row, each `leg_inset` in from
/// the bottom's edges, with the legs of a row evenly spread from one end to the other.
/// Legs are counted along the front row first, left to right, then along the back row.
/// Each leg is fixed by four screws at the corners of its screw square, drilled up into
/// the bottom's underside.
pub fn legs(
    connection: ConnectionId,
    bottom: &Part,
    spec: &LegSpec,
    index: usize,
    count: usize,
    rules: &Rules,
) -> Result<Vec<Placed>, LegError> {
    if bottom.thickness_axis != Axis::Z {
        return Err(LegError::NotHorizontal);
    }
    if count < 4 || !count.is_multiple_of(2) {
        return Err(LegError::Count(count));
    }
    let per_row = count / 2;
    let b = &bottom.bounds;
    let inset = rules.leg_inset;
    let (x0, x1) = (b.min.x + inset, b.max.x - inset);
    let y = if index < per_row {
        b.min.y + inset
    } else {
        b.max.y - inset
    };
    let column = i64::try_from(index % per_row).expect("a row holds few legs");
    let gaps = i64::try_from(per_row - 1).expect("a row holds few legs");
    let x = x0 + Length::from_um((x1 - x0).um() * column / gaps);
    let half = spec.screw_square / 2;
    let bore = blind(HoleKind::LegScrew, spec.pilot_diameter, spec.pilot_depth);
    Ok([(-1, -1), (1, -1), (-1, 1), (1, 1)]
        .into_iter()
        .map(|(sx, sy)| {
            let entry = Vec3::new(x + half * sx, y + half * sy, b.min.z);
            drill(connection, bottom.id, entry, Direction::PosZ, bore)
        })
        .collect())
}

impl std::fmt::Display for LegError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LegError::NotHorizontal => {
                f.write_str("legs go under a horizontal panel; put them on the bottom")
            }
            LegError::Count(count) => write!(
                f,
                "it has {count} legs, but legs stand in a front and a back row of at least two each; give it 4, 6 or another even number"
            ),
        }
    }
}

/// Why a door can't hang on its hinges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HingeError {
    /// The door doesn't stand just in front of the side.
    NotInFront,
    /// The door is taller than the hinge table goes.
    TooTall { height: Length, max: Length },
    /// A hinge ideally at `ideal` finds no clear row, because of `panel`.
    Blocked { ideal: Length, panel: String },
}

/// A part joined to the side, whose holes the hinge plates must keep clear of.
pub struct KeepOut<'a> {
    pub label: &'a str,
    pub bounds: Aabb,
}

/// The cups in `door` and the plate holes in `side` for connection `connection`.
///
/// The door gets as many hinges as the hinge table gives its height, the end ones
/// `hinge_end_distance` from its ends and the others evenly between. Each cup sits in
/// the door's back face, its near edge `cup_edge_distance` in from the hinged edge.
/// Each mounting plate is screwed to the side's inside face `plate_setback` back from
/// its front edge, with its two holes `plate_hole_spacing` apart, centered on the cup.
///
/// The plate holes keep clear of every part in `keep_out` from one pitch below it to
/// one pitch above it, where the part's own holes are. A hinge in the way steps a
/// pitch at a time toward the middle of the door, but no further than the middle; a
/// hinge right at the middle tries a pitch below, then a pitch above, then two below,
/// and so on, staying within the end hinges' rows. Hinges also stay two pitches apart.
pub fn hinge(
    connection: ConnectionId,
    side: &Part,
    door: &Part,
    spec: &HingeSpec,
    rules: &Rules,
    keep_out: &[KeepOut<'_>],
) -> Result<Vec<Placed>, HingeError> {
    if door.bounds.max.y != side.bounds.min.y {
        return Err(HingeError::NotInFront);
    }
    let (low, high) = (door.bounds.min.z, door.bounds.max.z);
    let height = high - low;
    let count = rules.hinge_count(height).ok_or(HingeError::TooTall {
        height,
        max: rules.tallest_hinged_door(),
    })?;
    let pitch = rules.system32_pitch;
    let end = rules.hinge_end_distance;
    let middle = low + height / 2;
    let (first, last) = (low + end, high - end);
    let gaps = i64::from(count.max(2) - 1);

    let plate_y = side.bounds.min.y + spec.plate_setback;
    let radius = spec.plate_hole_diameter / 2;
    let half_spacing = spec.plate_hole_spacing / 2;
    // The first part in the way of a hinge at `z`, if any.
    let blocker = |z: Length| {
        keep_out.iter().find(|part| {
            let b = &part.bounds;
            let across = plate_y - radius < b.max.y && b.min.y < plate_y + radius;
            let (from, to) = (b.min.z - pitch, b.max.z + pitch);
            across
                && [z - half_spacing, z + half_spacing]
                    .iter()
                    .any(|&hole| hole - radius < to && from < hole + radius)
        })
    };

    let mut rows: Vec<(Length, Length, Option<&str>)> = Vec::new();
    for i in 0..i64::from(count) {
        let ideal = first + Length::from_um((last - first).um() * i / gaps);
        let Some(in_way) = blocker(ideal) else {
            rows.push((ideal, ideal, None));
            continue;
        };
        let blocked = || HingeError::Blocked {
            ideal,
            panel: in_way.label.to_string(),
        };
        let row = candidates(ideal, middle, first, last, pitch)
            .find(|&z| blocker(z).is_none())
            .ok_or_else(blocked)?;
        rows.push((row, ideal, Some(in_way.label)));
    }
    for pair in rows.windows(2) {
        let [(a, ideal_a, by_a), (b, ideal_b, by_b)] = [pair[0], pair[1]];
        if b - a < pitch * 2 {
            let (ideal, panel) = if by_b.is_some() {
                (ideal_b, by_b)
            } else {
                (ideal_a, by_a)
            };
            return Err(HingeError::Blocked {
                ideal,
                panel: panel.unwrap_or(door.label.as_str()).to_string(),
            });
        }
    }

    let hinged_left = center_x(side) < center_x(door);
    let reach = spec.cup_edge_distance + spec.cup_diameter / 2;
    let (cup_x, face_x, into_side) = if hinged_left {
        (
            door.bounds.min.x + reach,
            side.bounds.max.x,
            Direction::NegX,
        )
    } else {
        (
            door.bounds.max.x - reach,
            side.bounds.min.x,
            Direction::PosX,
        )
    };
    let cup = blind(HoleKind::HingeCup, spec.cup_diameter, spec.cup_depth);
    let plate = blind(
        HoleKind::HingePlate,
        spec.plate_hole_diameter,
        spec.plate_hole_depth,
    );
    let mut placed = Vec::new();
    for (z, _, _) in rows {
        let back = Vec3::new(cup_x, door.bounds.max.y, z);
        placed.push(drill(connection, door.id, back, Direction::NegY, cup));
        for hole in [z - half_spacing, z + half_spacing] {
            let entry = Vec3::new(face_x, plate_y, hole);
            placed.push(drill(connection, side.id, entry, into_side, plate));
        }
    }
    Ok(placed)
}

/// The rows a hinge ideally at `ideal` may move to, nearest first: toward `middle`
/// and no further, or for a hinge right at the middle, alternately below and above,
/// between `first` and `last`.
fn candidates(
    ideal: Length,
    middle: Length,
    first: Length,
    last: Length,
    pitch: Length,
) -> impl Iterator<Item = Length> {
    (1..).map_while(move |k: i64| {
        let z = if ideal < middle {
            ideal + pitch * k
        } else if ideal > middle {
            ideal - pitch * k
        } else if k % 2 == 1 {
            ideal - pitch * ((k + 1) / 2)
        } else {
            ideal + pitch * (k / 2)
        };
        let within = if ideal < middle {
            z <= middle
        } else if ideal > middle {
            z >= middle
        } else {
            first <= z && z <= last
        };
        within.then_some(z)
    })
}

pub(crate) fn center_x(part: &Part) -> Length {
    part.bounds.min.x + part.bounds.extent(Axis::X) / 2
}

impl std::fmt::Display for HingeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HingeError::NotInFront => f.write_str(
                "the door must stand just in front of the side it hangs on, its back face on the side's front edge",
            ),
            HingeError::TooTall { height, max } => write!(
                f,
                "the door is {height} mm high, taller than the {max} mm the hinge table goes to; split it into two doors"
            ),
            HingeError::Blocked { ideal, panel } => write!(
                f,
                "the hinge at {ideal} mm finds no clear row: part {panel} is in the way of every row from there to the middle of the door; move that part or change the door's height"
            ),
        }
    }
}

/// The runner screw holes for connection `connection`: in `carcass`'s inside face and
/// in `drawer`'s outer face, the box side it carries. Hole positions are measured back
/// from the front of the box side, at `hole_height` above its underside.
pub fn runner(
    connection: ConnectionId,
    carcass: &Part,
    drawer: &Part,
    spec: &RunnerSpec,
) -> Result<Vec<Placed>, FrameError> {
    let on_left = center_x(carcass) < center_x(drawer);
    let apart = if on_left {
        carcass.bounds.max.x <= drawer.bounds.min.x
    } else {
        drawer.bounds.max.x <= carcass.bounds.min.x
    };
    if !apart {
        return Err(FrameError::Overlapping);
    }
    let (carcass_face, into_carcass, box_face, into_box) = if on_left {
        (
            carcass.bounds.max.x,
            Direction::NegX,
            drawer.bounds.min.x,
            Direction::PosX,
        )
    } else {
        (
            carcass.bounds.min.x,
            Direction::PosX,
            drawer.bounds.max.x,
            Direction::NegX,
        )
    };
    let front = drawer.bounds.min.y;
    let z = drawer.bounds.min.z + spec.hole_height;
    let carcass_bore = blind(
        HoleKind::RunnerCarcass,
        spec.carcass_hole_diameter,
        spec.carcass_hole_depth,
    );
    let box_bore = blind(
        HoleKind::RunnerBox,
        spec.box_hole_diameter,
        spec.box_hole_depth,
    );
    let mut placed = Vec::new();
    for &y in &spec.carcass_holes {
        let entry = Vec3::new(carcass_face, front + y, z);
        placed.push(drill(
            connection,
            carcass.id,
            entry,
            into_carcass,
            carcass_bore,
        ));
    }
    for &y in &spec.box_holes {
        let entry = Vec3::new(box_face, front + y, z);
        placed.push(drill(connection, drawer.id, entry, into_box, box_bore));
    }
    Ok(placed)
}

/// Why a drawer front can't be screwed to its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontScrewError {
    /// The drawer front's back face doesn't lie on the box front.
    NotTouching,
    /// The screw doesn't reach through the box front.
    TooShort,
}

/// The screws that hold `front`, the drawer front, to `box_front` for connection
/// `connection`, driven from inside the box: a clearance hole right through the box
/// front and a pilot into the drawer front's back face. Two screws go
/// [`FRONT_SCREW_INSET`] in from the ends of the box front at its mid height, and a
/// third in the middle when the box front is longer than [`MIDDLE_SCREW_FROM`].
pub fn front_screws(
    connection: ConnectionId,
    box_front: &Part,
    front: &Part,
    spec: &ScrewSpec,
) -> Result<Vec<Placed>, FrontScrewError> {
    if front.bounds.max.y != box_front.bounds.min.y {
        return Err(FrontScrewError::NotTouching);
    }
    let thickness = box_front.bounds.extent(Axis::Y);
    if spec.length <= thickness {
        return Err(FrontScrewError::TooShort);
    }
    let b = &box_front.bounds;
    let z = b.min.z + b.extent(Axis::Z) / 2;
    let mut xs = vec![b.min.x + FRONT_SCREW_INSET, b.max.x - FRONT_SCREW_INSET];
    if b.extent(Axis::X) > MIDDLE_SCREW_FROM {
        xs.insert(1, center_x(box_front));
    }
    let clearance = through(HoleKind::ScrewClearance, spec.diameter, thickness);
    let pilot = blind(
        HoleKind::ScrewPilot,
        spec.pilot_diameter,
        spec.length - thickness,
    );
    let mut placed = Vec::new();
    for x in xs {
        let inside = Vec3::new(x, b.max.y, z);
        placed.push(drill(
            connection,
            box_front.id,
            inside,
            Direction::NegY,
            clearance,
        ));
        let back = Vec3::new(x, front.bounds.max.y, z);
        placed.push(drill(connection, front.id, back, Direction::NegY, pilot));
    }
    Ok(placed)
}

/// Why a handle can't go on a front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleError {
    /// The part is not a door or a drawer front.
    NotAFront,
    /// The door has no hinges, so there is no edge away from them.
    NoHinges,
    /// The front is shorter along the handle than the handle and its two margins.
    TooSmall { length: Length, min: Length },
}

impl std::fmt::Display for HandleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HandleError::NotAFront => write!(f, "a handle goes only on a door or drawer front"),
            HandleError::NoHinges => write!(
                f,
                "the door has no hinges, so it has no edge away from them for the handle"
            ),
            HandleError::TooSmall { length, min } => write!(
                f,
                "the front is {length} mm along the handle, which needs {min} mm with its margins"
            ),
        }
    }
}

/// The bolt holes for the handle of connection `connection` on `front`, drilled right
/// through from the back face. A drawer handle lies across the middle of its front, or
/// `handle_edge_distance` below the top edge of a front taller than
/// `handle_center_up_to`. A door handle stands `handle_edge_distance` in from the edge
/// away from the hinges, which hang from `hinged_left` or the right; its top hole is
/// that far below the top (or its lower hole that far above the bottom when `at` says
/// so), and it is centered on a door taller than `tall_door_from`.
pub fn handle(
    connection: ConnectionId,
    front: &Part,
    spec: &HandleSpec,
    at: HandleAt,
    hinged_left: Option<bool>,
    rules: &Rules,
) -> Result<Vec<Placed>, HandleError> {
    let b = &front.bounds;
    let edge = rules.handle_edge_distance;
    let half = spec.centers / 2;
    let along = |axis: Axis| b.extent(axis);
    let middle = |axis: Axis| b.min.get(axis) + b.extent(axis) / 2;
    let check = |length: Length| {
        let min = spec.centers + edge * 2;
        if length < min {
            Err(HandleError::TooSmall { length, min })
        } else {
            Ok(())
        }
    };
    let holes: [(Length, Length); 2] = match front.role {
        Role::DrawerFront => {
            check(along(Axis::X))?;
            let z = if along(Axis::Z) <= rules.handle_center_up_to {
                middle(Axis::Z)
            } else {
                b.max.z - edge
            };
            let x = middle(Axis::X);
            [(x - half, z), (x + half, z)]
        }
        Role::Door => {
            check(along(Axis::Z))?;
            let x = match hinged_left.ok_or(HandleError::NoHinges)? {
                true => b.max.x - edge,
                false => b.min.x + edge,
            };
            let lower = if along(Axis::Z) > rules.tall_door_from {
                middle(Axis::Z) - half
            } else {
                match at {
                    HandleAt::Top => b.max.z - edge - spec.centers,
                    HandleAt::Bottom => b.min.z + edge,
                }
            };
            [(x, lower), (x, lower + spec.centers)]
        }
        _ => return Err(HandleError::NotAFront),
    };
    let bore = through(HoleKind::HandleBolt, spec.hole_diameter, along(Axis::Y));
    Ok(holes
        .into_iter()
        .map(|(x, z)| {
            let back = Vec3::new(x, b.max.y, z);
            drill(connection, front.id, back, Direction::NegY, bore)
        })
        .collect())
}
