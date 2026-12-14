//! Every part must be joined, directly or through others, to the first part.

use crate::report::{Code, Issue};
use joinwright_core::piece::Piece;
use std::collections::BTreeSet;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    let Some(first) = piece.parts.first() else {
        return;
    };
    let mut reached = BTreeSet::from([first.id]);
    loop {
        let before = reached.len();
        for c in &piece.connections {
            if reached.contains(&c.host) || reached.contains(&c.guest) {
                reached.insert(c.host);
                reached.insert(c.guest);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    let loose: Vec<&str> = piece
        .parts
        .iter()
        .filter(|p| !reached.contains(&p.id))
        .map(|p| p.label.as_str())
        .collect();
    if !loose.is_empty() {
        out.push(Issue::error(
            Code::Unconnected,
            piece,
            &loose,
            format!(
                "parts {} are not joined to part {}",
                loose.join(", "),
                first.label
            ),
        ));
    }
}
