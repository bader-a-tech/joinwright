//! Cut lists: the size every part is cut to, and its edge banding.

use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::material::{EdgeBandId, Grain, MaterialId};
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use serde::Serialize;
use thiserror::Error;

/// One banded edge of a cut part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BandedEdge {
    /// The edge in workshop notation. L1 and L2 are the long edges that run along the
    /// length, W1 and W2 the edges that run along the width. L1 and W1 lie on the
    /// low-coordinate side of the part in the design, L2 and W2 on the high side.
    pub edge: String,
    /// The catalog edge band applied to it, such as "pvc-2".
    pub band: EdgeBandId,
}

/// One part to cut, with its cut size and banding. Lengths are millimeters and
/// serialize as decimal strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CutListRow {
    /// The part's label within its piece, such as "A".
    pub label: String,
    /// The name of the piece the part belongs to.
    pub piece: String,
    /// What the part is for, such as side or fixed shelf.
    pub role: Role,
    /// The catalog material it is cut from.
    pub material: MaterialId,
    /// Cut length: along the grain when the material has grain, otherwise the longer
    /// side. Edge banding is already taken off.
    pub length: Length,
    /// Cut width, across the length. Edge banding is already taken off.
    pub width: Length,
    /// Board thickness.
    pub thickness: Length,
    /// How many to cut. Each part has its own row, so this is 1.
    pub quantity: u32,
    /// True when the material has grain, so the length must run along it.
    pub grain: bool,
    /// Banded edges, in the order L1, L2, W1, W2.
    pub edge_banding: Vec<BandedEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CutListError {
    #[error("part {label} uses unknown material {material:?}")]
    UnknownMaterial { label: String, material: String },
    #[error("part {label} uses unknown edge band {band:?}")]
    UnknownEdgeBand { label: String, band: String },
    #[error("part {label} has edge banding on a face ({direction:?}); only edges can be banded")]
    BandOnFace { label: String, direction: Direction },
    #[error("part {label} is cut from grained material but has no grain axis along its face")]
    GrainAxis { label: String },
    #[error("part {label} is too small for its edge banding")]
    BandTooThick { label: String },
}

/// Builds one row per part. Sizes are cut sizes: the finished size minus edge banding.
pub fn cut_list(pieces: &[Piece], catalog: &Catalog) -> Result<Vec<CutListRow>, CutListError> {
    let mut rows = Vec::new();
    for piece in pieces {
        for part in &piece.parts {
            rows.push(cut_list_row(piece, part, catalog)?);
        }
    }
    Ok(rows)
}

/// Builds the cut list row for one part of `piece`.
pub fn cut_list_row(
    piece: &Piece,
    part: &Part,
    catalog: &Catalog,
) -> Result<CutListRow, CutListError> {
    let material =
        catalog
            .material(&part.material)
            .ok_or_else(|| CutListError::UnknownMaterial {
                label: part.label.clone(),
                material: part.material.0.clone(),
            })?;
    if let Some(&direction) = part.edge_banding.keys().find(|d| !part.is_edge(**d)) {
        return Err(CutListError::BandOnFace {
            label: part.label.clone(),
            direction,
        });
    }
    let has_grain = material.grain != Grain::None;
    let [a, b] = part.face_axes();
    let (length_axis, width_axis) = if has_grain {
        match part.grain_axis {
            Some(g) if g == a => (a, b),
            Some(g) if g == b => (b, a),
            _ => {
                return Err(CutListError::GrainAxis {
                    label: part.label.clone(),
                });
            }
        }
    } else if part.bounds.extent(a) >= part.bounds.extent(b) {
        (a, b)
    } else {
        (b, a)
    };

    let band_thickness = |direction: Direction| -> Result<Length, CutListError> {
        match part.edge_banding.get(&direction) {
            None => Ok(Length::ZERO),
            Some(id) => catalog.edge_band(id).map(|e| e.thickness).ok_or_else(|| {
                CutListError::UnknownEdgeBand {
                    label: part.label.clone(),
                    band: id.0.clone(),
                }
            }),
        }
    };
    let cut = |axis: Axis| -> Result<Length, CutListError> {
        Ok(part.bounds.extent(axis)
            - band_thickness(Direction::along(axis, true))?
            - band_thickness(Direction::along(axis, false))?)
    };

    let edges = [
        ("L1", Direction::along(width_axis, false)),
        ("L2", Direction::along(width_axis, true)),
        ("W1", Direction::along(length_axis, false)),
        ("W2", Direction::along(length_axis, true)),
    ];
    let edge_banding = edges
        .iter()
        .filter_map(|(name, direction)| {
            part.edge_banding.get(direction).map(|id| BandedEdge {
                edge: name.to_string(),
                band: id.clone(),
            })
        })
        .collect();

    let length = cut(length_axis)?;
    let width = cut(width_axis)?;
    if length <= Length::ZERO || width <= Length::ZERO {
        return Err(CutListError::BandTooThick {
            label: part.label.clone(),
        });
    }

    Ok(CutListRow {
        label: part.label.clone(),
        piece: piece.name.clone(),
        role: part.role,
        material: part.material.clone(),
        length,
        width,
        thickness: part.thickness(),
        quantity: 1,
        grain: has_grain,
        edge_banding,
    })
}

/// Writes rows as CSV with millimeter values, ready for a panel saw optimizer.
pub fn to_csv(rows: &[CutListRow]) -> String {
    let mut out = String::from(
        "label,piece,role,material,length_mm,width_mm,thickness_mm,quantity,grain,edge_banding\n",
    );
    for row in rows {
        let banding = row
            .edge_banding
            .iter()
            .map(|banded| format!("{}={}", banded.edge, banded.band.0))
            .collect::<Vec<_>>()
            .join(";");
        let fields = [
            csv_field(&row.label),
            csv_field(&row.piece),
            row.role.as_str().to_string(),
            csv_field(&row.material.0),
            row.length.to_string(),
            row.width.to_string(),
            row.thickness.to_string(),
            row.quantity.to_string(),
            if row.grain { "yes" } else { "no" }.to_string(),
            csv_field(&banding),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

/// Quotes a text cell when needed, and neutralizes text a spreadsheet would run as a
/// formula by prefixing a single quote (the OWASP guidance for CSV injection).
pub(crate) fn csv_field(text: &str) -> String {
    let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_serialize_for_clients() {
        let row = CutListRow {
            label: "A".to_string(),
            piece: "Bookcase".to_string(),
            role: Role::FixedShelf,
            material: MaterialId::new("melamine-white-18"),
            length: Length::tenth_mm(7620),
            width: Length::mm(296),
            thickness: Length::mm(18),
            quantity: 1,
            grain: false,
            edge_banding: vec![BandedEdge {
                edge: "L1".to_string(),
                band: EdgeBandId::new("pvc-2"),
            }],
        };
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            serde_json::json!({
                "label": "A",
                "piece": "Bookcase",
                "role": "fixed_shelf",
                "material": "melamine-white-18",
                "length": "762",
                "width": "296",
                "thickness": "18",
                "quantity": 1,
                "grain": false,
                "edge_banding": [{ "edge": "L1", "band": "pvc-2" }]
            })
        );
    }
}
