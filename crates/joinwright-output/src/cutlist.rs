//! Cut lists: the size every part is cut to, and its edge banding.

use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::material::{EdgeBandId, Grain, MaterialId};
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutListRow {
    pub label: String,
    pub piece: String,
    pub role: Role,
    pub material: MaterialId,
    /// Cut length: along the grain when the material has grain, otherwise the longer side.
    pub length: Length,
    /// Cut width, across the length.
    pub width: Length,
    pub thickness: Length,
    pub quantity: u32,
    /// True when the material has grain, so the length must run along it.
    pub grain: bool,
    /// Banded edges in workshop notation, for example `("L1", pvc-2)`.
    /// L1 and W1 are the edges on the low-coordinate side of their axis, L2 and W2 the high side.
    pub edge_banding: Vec<(String, EdgeBandId)>,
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
            part.edge_banding
                .get(direction)
                .map(|id| (name.to_string(), id.clone()))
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
            .map(|(edge, id)| format!("{edge}={}", id.0))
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
