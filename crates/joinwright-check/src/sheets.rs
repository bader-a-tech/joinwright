//! Every part must be cut from one sheet of its material. Grained parts keep their
//! length along the sheet's length; plain parts may turn.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::Piece;
use joinwright_output::cutlist::cut_list_row;

pub(crate) fn check(piece: &Piece, catalog: &Catalog, out: &mut Vec<Issue>) {
    for part in &piece.parts {
        // One part that cannot be listed must not hide problems in the others.
        let row = match cut_list_row(piece, part, catalog) {
            Ok(row) => row,
            Err(error) => {
                out.push(Issue::error(
                    Code::CutList,
                    piece,
                    &[part.label.as_str()],
                    error.to_string(),
                ));
                continue;
            }
        };
        let Some(material) = catalog.material(&row.material) else {
            continue;
        };
        let (sheet_length, sheet_width) = (material.sheet_length, material.sheet_width);
        let lengthwise = row.length <= sheet_length && row.width <= sheet_width;
        let turned = row.length <= sheet_width && row.width <= sheet_length;
        if !(lengthwise || (!row.grain && turned)) {
            out.push(Issue::error(
                Code::PanelExceedsSheet,
                piece,
                &[row.label.as_str()],
                format!(
                    "part {} is cut {} x {} mm, larger than the {} x {} mm sheet of {:?}",
                    row.label, row.length, row.width, sheet_length, sheet_width, material.id.0
                ),
            ));
        }
    }
}
