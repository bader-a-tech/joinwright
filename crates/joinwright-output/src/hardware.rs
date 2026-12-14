//! The hardware list: every fitting a piece needs, counted from its drilled holes.

use crate::cutlist::csv_field;
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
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
        for part in &piece.parts {
            for feature in &part.features {
                let Feature::Hole(hole) = feature else {
                    continue;
                };
                let connection = piece
                    .connections
                    .iter()
                    .find(|c| c.id == hole.connection)
                    .ok_or_else(|| HardwareListError::MissingConnection {
                        piece: piece.name.clone(),
                        connection: hole.connection.0,
                    })?;
                if let Some(id) = fitting(&connection.joint, hole.kind) {
                    *counts.entry(id.clone()).or_default() += 1;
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

/// The fitting a hole stands for, when it is the one hole counted per fitting.
fn fitting(joint: &Joint, kind: HoleKind) -> Option<&HardwareId> {
    match (joint, kind) {
        (Joint::CamDowel { cam, .. }, HoleKind::CamHousing) => Some(cam),
        (Joint::CamDowel { dowel, .. }, HoleKind::DowelEdge) => Some(dowel),
        (Joint::Confirmat { screw }, HoleKind::ConfirmatPilot) => Some(screw),
        (Joint::BackScrews { screw }, HoleKind::ScrewPilot) => Some(screw),
        (Joint::ShelfPins { pin }, HoleKind::ShelfPin) => Some(pin),
        _ => None,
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
