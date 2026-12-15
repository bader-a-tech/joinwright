//! Fittings that hang on one part or join a front to the carcass: legs, hinges,
//! runners, front screws and handles.

use crate::{Placed, blind, drill};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::HoleKind;
use joinwright_core::geometry::{Axis, Direction, Vec3};
use joinwright_core::hardware::LegSpec;
use joinwright_core::part::Part;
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
