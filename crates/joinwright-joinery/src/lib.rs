//! Joinery: turns each connection of a piece into exact holes and grooves.

mod connectors;
mod frame;
mod panels;
mod stations;

pub use frame::{FrameError, JointFrame, edge_to_face, facing};
pub use panels::{back_groove, shelf_pins};
pub use stations::{TooShort, dowels, stations};

pub use connectors::{JointContext, back_screws, cam_dowel, confirmat};

use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::part::PartId;
use joinwright_core::units::Length;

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
