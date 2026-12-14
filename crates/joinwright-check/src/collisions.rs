//! Parts must not share volume, except a panel sitting in a groove cut for it.

use crate::report::{Code, Issue};
use joinwright_core::feature::Feature;
use joinwright_core::geometry::Aabb;
use joinwright_core::part::Part;
use joinwright_core::piece::Piece;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    for (i, a) in piece.parts.iter().enumerate() {
        for b in &piece.parts[i + 1..] {
            let Some(shared) = a.bounds.intersection(&b.bounds) else {
                continue;
            };
            if !in_a_groove(piece, a, b, &shared) {
                out.push(Issue::error(
                    Code::Collision,
                    piece,
                    &[a.label.as_str(), b.label.as_str()],
                    format!("parts {} and {} overlap", a.label, b.label),
                ));
            }
        }
    }
}

/// True when the shared volume lies inside a groove in one of the parts, cut by a
/// connection between the two.
fn in_a_groove(piece: &Piece, a: &Part, b: &Part, shared: &Aabb) -> bool {
    let joins = |c: &&joinwright_core::connection::Connection| {
        (c.host == a.id && c.guest == b.id) || (c.host == b.id && c.guest == a.id)
    };
    let joined: Vec<_> = piece
        .connections
        .iter()
        .filter(joins)
        .map(|c| c.id)
        .collect();
    [a, b].iter().any(|part| {
        part.features.iter().any(|f| match f {
            Feature::Groove(groove) => {
                joined.contains(&groove.connection) && groove.region.contains(shared)
            }
            Feature::Hole(_) => false,
        })
    })
}
