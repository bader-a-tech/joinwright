//! Golden test: every style of carcass compiles to exactly the parts, holes, grooves
//! and fittings it had before fronts and fittings came in. The fixtures under
//! `tests/golden/` were written by `write_golden_fixtures` from the code as it was, and
//! must never be regenerated to make a change pass: a difference here means an
//! existing design would build differently.

use joinwright_core::catalog::Catalog;
use joinwright_core::connection::{Connection, ConnectionId, Joint};
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::label::label_for_index;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::{Part, PartId, Role};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::{JoineryError, compile, group_centers};
use joinwright_output::hardware::hardware_list;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Every carcass the golden test pins, by fixture name.
fn carcasses() -> Vec<(String, CarcassParams)> {
    let mut out = Vec::new();
    for (top_name, top_bottom) in [
        ("between", TopBottomStyle::BetweenSides),
        ("over", TopBottomStyle::OverSides),
    ] {
        for (connector_name, connector) in [
            (
                "cam",
                Connector::CamDowel {
                    cam: HardwareId::new("cam-15"),
                    dowel: HardwareId::new("dowel-8x30"),
                },
            ),
            (
                "confirmat",
                Connector::Confirmat {
                    screw: HardwareId::new("confirmat-7x50"),
                },
            ),
        ] {
            for (back_name, back) in [
                ("open", BackStyle::Open),
                (
                    "grooved",
                    BackStyle::Grooved {
                        material: MaterialId::new("hdf-3"),
                    },
                ),
                (
                    "applied",
                    BackStyle::Applied {
                        material: MaterialId::new("hdf-3"),
                        screw: HardwareId::new("screw-3.5x16"),
                    },
                ),
            ] {
                out.push((
                    format!("{top_name}-{connector_name}-{back_name}"),
                    CarcassParams {
                        width: Length::mm(700),
                        height: Length::mm(1000),
                        depth: Length::mm(420),
                        material: MaterialId::new("melamine-white-18"),
                        top_bottom,
                        back,
                        connector: connector.clone(),
                        front_edge_band: Some(EdgeBandId::new("pvc-2")),
                        fixed_shelves: vec![Length::mm(500)],
                        adjustable_shelves: vec![Length::mm(250), Length::mm(760)],
                        shelf_pin: HardwareId::new("shelf-pin-5"),
                        base: None,
                        fronts: None,
                    },
                ));
            }
        }
    }
    out
}

/// The compiled piece and its hardware list, as JSON.
fn golden(name: &str, params: &CarcassParams) -> Value {
    let catalog = Catalog::builtin();
    let built = Template::Carcass(params.clone())
        .build(PieceId(0), name, &catalog)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let piece = compile(&built, &catalog).unwrap_or_else(|e| panic!("{name}: {e}"));
    let hardware = hardware_list(std::slice::from_ref(&piece), &catalog).unwrap();
    json!({ "piece": piece, "hardware": hardware })
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(format!("{name}.json"))
}

#[test]
fn every_carcass_compiles_exactly_as_before() {
    for (name, params) in carcasses() {
        let path = fixture(&name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let expected: Value = serde_json::from_str(&text).unwrap();
        assert!(
            golden(&name, &params) == expected,
            "{name} no longer compiles as it did; compare it with {}",
            path.display()
        );
    }
}

/// Writes the fixtures. Run it only to pin new carcasses, never to make a change pass:
/// `cargo test -p joinwright-joinery --test golden -- --ignored`.
#[test]
#[ignore]
fn write_golden_fixtures() {
    for (name, params) in carcasses() {
        let path = fixture(&name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = serde_json::to_string_pretty(&golden(&name, &params)).unwrap();
        std::fs::write(&path, text + "\n").unwrap();
    }
}

/// A board 18 mm thick far to the left of, in front of and above every carcass, so the
/// middle of the whole piece moves a long way from the middle of the carcass.
fn loose_board(piece: &Piece) -> Part {
    let index = piece.parts.len();
    Part {
        id: PartId(index as u32),
        label: label_for_index(index),
        role: Role::FixedShelf,
        material: MaterialId::new("melamine-white-18"),
        bounds: Aabb::from_corners(Vec3::mm(-3000, -4000, 5000), Vec3::mm(-2982, -3600, 6000)),
        thickness_axis: Axis::X,
        grain_axis: None,
        edge_banding: BTreeMap::new(),
        features: Vec::new(),
    }
}

fn built(name: &str, params: &CarcassParams) -> Piece {
    Template::Carcass(params.clone())
        .build(PieceId(0), name, &Catalog::builtin())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn a_board_outside_the_carcass_moves_no_feature() {
    let catalog = Catalog::builtin();
    for (name, params) in carcasses() {
        let mut piece = built(&name, &params);
        let carcass_parts = piece.parts.len();
        piece.parts.push(loose_board(&piece));
        let compiled = compile(&piece, &catalog).unwrap_or_else(|e| panic!("{name}: {e}"));
        let expected: Value =
            serde_json::from_str(&std::fs::read_to_string(fixture(&name)).unwrap()).unwrap();
        assert!(
            serde_json::to_value(&compiled.parts[..carcass_parts]).unwrap()
                == expected["piece"]["parts"],
            "{name}: the board outside moved a feature of the carcass"
        );
        assert!(compiled.parts[carcass_parts].features.is_empty());
    }
}

#[test]
fn a_group_follows_only_the_joints_that_hold_the_box_together() {
    let (name, params) = &carcasses()[1];
    let mut piece = built(name, params);
    let carcass_center = center_of(&piece.bounds().unwrap());
    let board = loose_board(&piece);
    let board_center = center_of(&board.bounds);
    let board_id = board.id;
    piece.parts.push(board);
    let next = piece.connections.len() as u32;
    piece.connections.push(Connection {
        id: ConnectionId(next),
        host: board_id,
        guest: board_id,
        joint: Joint::Handle {
            handle: HardwareId::new("handle-bar-128"),
        },
    });
    piece.connections.push(Connection {
        id: ConnectionId(next + 1),
        host: PartId(0),
        guest: board_id,
        joint: Joint::Hinge {
            hinge: HardwareId::new("hinge-110"),
        },
    });

    let centers = group_centers(&piece);
    assert_eq!(centers.len(), piece.parts.len());
    for part in &piece.parts {
        let expected = if part.id == board_id {
            board_center
        } else {
            carcass_center
        };
        assert_eq!(centers[&part.id], expected, "part {}", part.label);
    }
}

#[test]
fn the_new_joints_are_not_compiled_yet() {
    let (name, params) = &carcasses()[0];
    for (joint, tag) in [
        (
            Joint::Runner {
                runner: HardwareId::new("runner-ball-500"),
            },
            "runner",
        ),
        (
            Joint::FrontScrews {
                screw: HardwareId::new("screw-3.5x25"),
            },
            "front_screws",
        ),
        (
            Joint::Handle {
                handle: HardwareId::new("handle-bar-128"),
            },
            "handle",
        ),
    ] {
        let mut piece = built(name, params);
        let id = ConnectionId(piece.connections.len() as u32);
        piece.connections.push(Connection {
            id,
            host: PartId(0),
            guest: PartId(0),
            joint,
        });
        let error = compile(&piece, &Catalog::builtin()).unwrap_err();
        assert_eq!(
            error,
            JoineryError::NotYetSupported {
                connection: id,
                joint: tag
            }
        );
        assert!(error.to_string().contains(tag), "{error}");
    }
}

fn center_of(bounds: &Aabb) -> Vec3 {
    let size = bounds.size();
    bounds.min + Vec3::new(size.x / 2, size.y / 2, size.z / 2)
}

#[test]
fn runners_front_screws_and_legs_do_not_join_groups() {
    let (name, params) = &carcasses()[1];
    let mut piece = built(name, params);
    let carcass_center = center_of(&piece.bounds().unwrap());
    let board = loose_board(&piece);
    let board_center = center_of(&board.bounds);
    let board_id = board.id;
    piece.parts.push(board);
    let next = piece.connections.len() as u32;
    for (i, (host, joint)) in [
        (
            PartId(0),
            Joint::Runner {
                runner: HardwareId::new("runner-ball-500"),
            },
        ),
        (
            PartId(2),
            Joint::FrontScrews {
                screw: HardwareId::new("screw-3.5x25"),
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        piece.connections.push(Connection {
            id: ConnectionId(next + i as u32),
            host,
            guest: board_id,
            joint,
        });
    }
    // A leg joins the board to itself, and one under the bottom joins nothing new.
    for (i, part) in [board_id, PartId(2)].into_iter().enumerate() {
        piece.connections.push(Connection {
            id: ConnectionId(next + 2 + i as u32),
            host: part,
            guest: part,
            joint: Joint::Leg {
                leg: HardwareId::new("leg-adjustable-100"),
            },
        });
    }

    let centers = group_centers(&piece);
    for part in &piece.parts {
        let expected = if part.id == board_id {
            board_center
        } else {
            carcass_center
        };
        assert_eq!(centers[&part.id], expected, "part {}", part.label);
    }
}
