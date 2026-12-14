//! Every part must be joined, directly or through others, to the rest of the piece.
//! The largest group of joined parts counts as the piece; on a tie, the group holding
//! the earliest part does. Every part outside it is reported.

use crate::report::{Code, Issue};
use joinwright_core::part::PartId;
use joinwright_core::piece::Piece;
use std::collections::BTreeSet;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    // Groups of joined parts, in the order of their earliest part.
    let mut groups: Vec<BTreeSet<PartId>> = Vec::new();
    for part in &piece.parts {
        if groups.iter().any(|group| group.contains(&part.id)) {
            continue;
        }
        groups.push(group_of(piece, part.id));
    }
    let mut main: Option<&BTreeSet<PartId>> = None;
    for group in &groups {
        if main.is_none_or(|m| group.len() > m.len()) {
            main = Some(group);
        }
    }
    let Some(main) = main else {
        return;
    };
    let loose: Vec<&str> = piece
        .parts
        .iter()
        .filter(|p| !main.contains(&p.id))
        .map(|p| p.label.as_str())
        .collect();
    let message = match loose.as_slice() {
        [] => return,
        [one] => format!("part {one} is not joined to the rest of the piece"),
        many => format!(
            "parts {} are not joined to the rest of the piece",
            many.join(", ")
        ),
    };
    out.push(Issue::error(Code::Unconnected, piece, &loose, message));
}

/// Every part joined to `start`, directly or through others.
fn group_of(piece: &Piece, start: PartId) -> BTreeSet<PartId> {
    let mut reached = BTreeSet::from([start]);
    loop {
        let before = reached.len();
        for c in &piece.connections {
            if reached.contains(&c.host) || reached.contains(&c.guest) {
                reached.insert(c.host);
                reached.insert(c.guest);
            }
        }
        if reached.len() == before {
            return reached;
        }
    }
}
