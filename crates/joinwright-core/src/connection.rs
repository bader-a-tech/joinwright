//! Connections between two parts.

use crate::hardware::HardwareId;
use crate::part::PartId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Joint {
    CamDowel { cam: HardwareId, dowel: HardwareId },
    Confirmat { screw: HardwareId },
    BackGroove,
    BackScrews { screw: HardwareId },
    ShelfPins { pin: HardwareId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub id: ConnectionId,
    /// The part whose face receives the joint, for example a side.
    pub host: PartId,
    /// The part whose edge meets the host's face, for example a top or shelf.
    pub guest: PartId,
    pub joint: Joint,
}
