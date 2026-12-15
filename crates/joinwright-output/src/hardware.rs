//! The hardware list: every fitting a piece needs, counted per connection from the
//! holes it drilled.

use crate::cutlist::csv_field;
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::{ConnectionId, Joint};
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::hardware::HardwareId;
use joinwright_core::piece::Piece;
use serde::Serialize;
use std::collections::BTreeMap;
use thiserror::Error;

/// One kind of fitting and how many the design needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HardwareRow {
    /// The catalog id of the fitting, such as "cam-15".
    pub hardware: HardwareId,
    /// Translation key for the display name.
    pub name_key: String,
    /// How many the design needs, counted from the holes drilled for them.
    pub quantity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HardwareListError {
    #[error("piece {piece:?} has a hole for connection {connection}, which does not exist")]
    MissingConnection { piece: String, connection: u32 },
    #[error("hardware {0:?} is not in the catalog")]
    UnknownHardware(String),
}

/// Counts the fittings in compiled pieces, sorted by hardware id. Pieces that were not
/// compiled have no holes, so they count nothing.
pub fn hardware_list(
    pieces: &[Piece],
    catalog: &Catalog,
) -> Result<Vec<HardwareRow>, HardwareListError> {
    let mut counts: BTreeMap<HardwareId, u32> = BTreeMap::new();
    for piece in pieces {
        let mut holes: BTreeMap<ConnectionId, Vec<HoleKind>> = BTreeMap::new();
        for part in &piece.parts {
            for feature in &part.features {
                let Feature::Hole(hole) = feature else {
                    continue;
                };
                if !piece.connections.iter().any(|c| c.id == hole.connection) {
                    return Err(HardwareListError::MissingConnection {
                        piece: piece.name.clone(),
                        connection: hole.connection.0,
                    });
                }
                holes.entry(hole.connection).or_default().push(hole.kind);
            }
        }
        for connection in &piece.connections {
            let drilled = holes.get(&connection.id).map_or(&[][..], Vec::as_slice);
            for (id, quantity) in fittings(&connection.joint, drilled) {
                if quantity > 0 {
                    *counts.entry(id.clone()).or_default() += quantity;
                }
            }
        }
    }
    counts
        .into_iter()
        .map(|(hardware, quantity)| {
            let name_key = catalog
                .hardware(&hardware)
                .ok_or_else(|| HardwareListError::UnknownHardware(hardware.0.clone()))?
                .name_key
                .clone();
            Ok(HardwareRow {
                hardware,
                name_key,
                quantity,
            })
        })
        .collect()
}

/// The fittings one connection needs, counted from the kinds of the holes it drilled.
/// Screws, pins, cams, dowels and hinges are one per hole of a kind; a runner, a
/// handle or a leg is one per connection that drilled anything, so a piece that was
/// not compiled counts nothing.
fn fittings<'a>(joint: &'a Joint, holes: &[HoleKind]) -> Vec<(&'a HardwareId, u32)> {
    let count = |kind: HoleKind| holes.iter().filter(|&&k| k == kind).count() as u32;
    let once = u32::from(!holes.is_empty());
    match joint {
        Joint::CamDowel { cam, dowel } => vec![
            (cam, count(HoleKind::CamHousing)),
            (dowel, count(HoleKind::DowelEdge)),
        ],
        Joint::Confirmat { screw } => vec![(screw, count(HoleKind::ConfirmatPilot))],
        Joint::BackGroove => Vec::new(),
        Joint::BackScrews { screw } => vec![(screw, count(HoleKind::ScrewPilot))],
        Joint::ShelfPins { pin } => vec![(pin, count(HoleKind::ShelfPin))],
        Joint::Hinge { hinge } => vec![(hinge, count(HoleKind::HingeCup))],
        Joint::Runner { runner } => vec![(runner, once)],
        Joint::FrontScrews { screw } => vec![(screw, count(HoleKind::ScrewPilot))],
        Joint::Handle { handle, .. } => vec![(handle, once)],
        Joint::Leg { leg } => vec![(leg, once)],
    }
}

/// Writes the hardware list as CSV.
pub fn to_csv(rows: &[HardwareRow]) -> String {
    let mut out = String::from("hardware,name_key,quantity\n");
    for row in rows {
        out.push_str(&format!(
            "{},{},{}\n",
            csv_field(&row.hardware.0),
            csv_field(&row.name_key),
            row.quantity
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_serialize_for_clients() {
        let row = HardwareRow {
            hardware: HardwareId::new("cam-15"),
            name_key: "hardware-cam-15".to_string(),
            quantity: 8,
        };
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            serde_json::json!({ "hardware": "cam-15", "name_key": "hardware-cam-15", "quantity": 8 })
        );
    }
}
