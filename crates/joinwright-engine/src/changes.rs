//! What a change did to the parts, matched by piece and label: added, removed, moved
//! or resized.

use joinwright_core::geometry::{Aabb, Vec3};
use joinwright_core::piece::{Piece, PieceId};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Moved { by: Vec3 },
    Resized { from: Vec3, to: Vec3 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub piece: PieceId,
    pub label: String,
    pub kind: ChangeKind,
}

type Index = BTreeMap<(PieceId, String), Aabb>;

fn index(pieces: &[Piece]) -> Index {
    pieces
        .iter()
        .flat_map(|piece| {
            piece
                .parts
                .iter()
                .map(move |part| ((piece.id, part.label.clone()), part.bounds))
        })
        .collect()
}

/// Every part that was added, removed, moved or resized, ordered by piece and label,
/// with removals last.
pub(crate) fn diff(before: &[Piece], after: &[Piece]) -> Vec<Change> {
    let (old, new) = (index(before), index(after));
    let mut changes = Vec::new();
    for ((piece, label), bounds) in &new {
        let kind = match old.get(&(*piece, label.clone())) {
            None => Some(ChangeKind::Added),
            Some(was) if was.size() != bounds.size() => Some(ChangeKind::Resized {
                from: was.size(),
                to: bounds.size(),
            }),
            Some(was) if was.min != bounds.min => Some(ChangeKind::Moved {
                by: bounds.min - was.min,
            }),
            Some(_) => None,
        };
        if let Some(kind) = kind {
            changes.push(Change {
                piece: *piece,
                label: label.clone(),
                kind,
            });
        }
    }
    for (piece, label) in old.keys() {
        if !new.contains_key(&(*piece, label.clone())) {
            changes.push(Change {
                piece: *piece,
                label: label.clone(),
                kind: ChangeKind::Removed,
            });
        }
    }
    changes
}
