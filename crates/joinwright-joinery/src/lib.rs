//! Joinery: turns each connection of a piece into exact holes and grooves.

mod frame;
mod stations;

pub use frame::{FrameError, JointFrame, edge_to_face, facing};
pub use stations::{TooShort, dowels, stations};
