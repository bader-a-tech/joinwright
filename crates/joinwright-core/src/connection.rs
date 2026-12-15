//! Connections between two parts.

use crate::hardware::HardwareId;
use crate::part::PartId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub u32);

/// Which end of a door its handle goes near.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HandleAt {
    /// Near the top, for base units.
    #[default]
    Top,
    /// Near the bottom, for wall units.
    Bottom,
}

impl HandleAt {
    fn is_top(&self) -> bool {
        *self == HandleAt::Top
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Joint {
    CamDowel {
        cam: HardwareId,
        dowel: HardwareId,
    },
    Confirmat {
        screw: HardwareId,
    },
    BackGroove,
    BackScrews {
        screw: HardwareId,
    },
    ShelfPins {
        pin: HardwareId,
    },
    /// A door (the guest) on cup hinges from a side (the host).
    Hinge {
        hinge: HardwareId,
    },
    /// A drawer box side (the guest) on a runner fixed to a carcass side (the host).
    Runner {
        runner: HardwareId,
    },
    /// A drawer box front (the host) screwed from inside to the drawer front (the guest).
    FrontScrews {
        screw: HardwareId,
    },
    /// A handle on a front. The front is both host and guest. A drawer handle lies
    /// across the front; a door handle stands up beside the edge away from the hinges,
    /// near the end `at` names.
    Handle {
        handle: HardwareId,
        #[serde(default, skip_serializing_if = "HandleAt::is_top")]
        at: HandleAt,
    },
    /// A leg under a carcass bottom. The bottom is both host and guest.
    Leg {
        leg: HardwareId,
    },
}

impl Joint {
    /// True for a fitting that belongs to one part, such as a handle or a leg. Its
    /// connection names that part as both host and guest.
    pub fn is_single_part(&self) -> bool {
        matches!(self, Joint::Handle { .. } | Joint::Leg { .. })
    }

    /// The same snake case name used in JSON, such as "cam_dowel".
    pub fn name(&self) -> &'static str {
        match self {
            Joint::CamDowel { .. } => "cam_dowel",
            Joint::Confirmat { .. } => "confirmat",
            Joint::BackGroove => "back_groove",
            Joint::BackScrews { .. } => "back_screws",
            Joint::ShelfPins { .. } => "shelf_pins",
            Joint::Hinge { .. } => "hinge",
            Joint::Runner { .. } => "runner",
            Joint::FrontScrews { .. } => "front_screws",
            Joint::Handle { .. } => "handle",
            Joint::Leg { .. } => "leg",
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> HardwareId {
        HardwareId::new(text)
    }

    #[test]
    fn handles_and_legs_are_single_part_joints() {
        let single = [
            Joint::Handle {
                handle: id("handle-bar-128"),
                at: Default::default(),
            },
            Joint::Leg {
                leg: id("leg-adjustable-100"),
            },
        ];
        let between_two = [
            Joint::CamDowel {
                cam: id("cam-15"),
                dowel: id("dowel-8x30"),
            },
            Joint::Confirmat {
                screw: id("confirmat-7x50"),
            },
            Joint::BackGroove,
            Joint::BackScrews {
                screw: id("screw-3.5x16"),
            },
            Joint::ShelfPins {
                pin: id("shelf-pin-5"),
            },
            Joint::Hinge {
                hinge: id("hinge-110"),
            },
            Joint::Runner {
                runner: id("runner-ball-500"),
            },
            Joint::FrontScrews {
                screw: id("screw-3.5x25"),
            },
        ];
        assert!(single.iter().all(Joint::is_single_part));
        assert!(!between_two.iter().any(Joint::is_single_part));
    }

    #[test]
    fn new_joints_serialize_with_snake_case_types() {
        for (joint, tag, key, value) in [
            (
                Joint::Hinge {
                    hinge: id("hinge-110"),
                },
                "hinge",
                "hinge",
                "hinge-110",
            ),
            (
                Joint::Runner {
                    runner: id("runner-ball-500"),
                },
                "runner",
                "runner",
                "runner-ball-500",
            ),
            (
                Joint::FrontScrews {
                    screw: id("screw-3.5x25"),
                },
                "front_screws",
                "screw",
                "screw-3.5x25",
            ),
            (
                Joint::Handle {
                    handle: id("handle-bar-128"),
                    at: Default::default(),
                },
                "handle",
                "handle",
                "handle-bar-128",
            ),
            (
                Joint::Leg {
                    leg: id("leg-adjustable-100"),
                },
                "leg",
                "leg",
                "leg-adjustable-100",
            ),
        ] {
            let json = serde_json::to_value(&joint).unwrap();
            assert_eq!(json["type"], tag);
            assert_eq!(joint.name(), tag);
            assert_eq!(json[key], value);
            assert_eq!(serde_json::from_value::<Joint>(json).unwrap(), joint);
        }
    }
}
