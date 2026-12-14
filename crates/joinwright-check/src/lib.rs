//! Validators: check compiled pieces against the catalog and report every problem.

mod report;
mod structure;

pub use report::{Code, Issue, Report, Severity};

use joinwright_core::catalog::Catalog;
use joinwright_core::piece::Piece;

/// Checks compiled pieces. Later checks measure parts, so they run only on pieces
/// whose structure is sound.
pub fn validate(pieces: &[Piece], catalog: &Catalog) -> Report {
    let mut issues = Vec::new();
    for piece in pieces {
        let before = issues.len();
        structure::check(piece, catalog, &mut issues);
        if issues.len() > before {
            continue;
        }
    }
    Report { issues }
}
