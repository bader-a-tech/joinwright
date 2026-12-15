//! Validators: check compiled pieces against the catalog and report every problem.

mod collisions;
mod connectivity;
mod holes;
mod overlap;
mod proportion;
mod report;
mod sheets;
mod structure;

pub use report::{Code, Issue, Report, Severity};

use joinwright_core::catalog::Catalog;
use joinwright_core::piece::Piece;

/// Checks compiled pieces. Later checks measure parts, so they run only on pieces
/// whose structure is sound, and the proportion warnings only on pieces with no
/// errors. Last, placed pieces whose boards share space in the room are warned about.
pub fn validate(pieces: &[Piece], catalog: &Catalog) -> Report {
    let mut issues = Vec::new();
    for piece in pieces {
        let before = issues.len();
        structure::check(piece, catalog, &mut issues);
        if issues.len() > before {
            continue;
        }
        sheets::check(piece, catalog, &mut issues);
        connectivity::check(piece, &mut issues);
        collisions::check(piece, &mut issues);
        holes::check(piece, &catalog.rules, &mut issues);
        if issues[before..]
            .iter()
            .all(|issue| issue.severity != Severity::Error)
        {
            proportion::check(piece, catalog, &mut issues);
        }
    }
    overlap::check(pieces, &mut issues);
    Report { issues }
}
