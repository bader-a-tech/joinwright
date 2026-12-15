//! What a change did to the parts, matched by piece and label: added, removed, moved,
//! resized or modified in place.

use joinwright_core::geometry::Vec3;
use joinwright_core::part::Part;
use joinwright_core::piece::{Piece, PieceId};
use serde::Serialize;
use std::collections::BTreeMap;

/// What happened to one part. In JSON, `change` names the kind beside its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum ChangeKind {
    /// The part is new.
    Added,
    /// The part is gone.
    Removed,
    /// The part kept its size and moved by `by`.
    Moved { by: Vec3 },
    /// The part changed size from `from` to `to`. `moved_by` is how far its lowest
    /// corner moved, if it moved at all.
    Resized {
        from: Vec3,
        to: Vec3,
        moved_by: Option<Vec3>,
    },
    /// The part kept its place and size, but something else about it changed.
    Modified { aspects: Vec<Aspect> },
}

/// Something about a part other than its place and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Aspect {
    /// What the part is for, such as side, top or fixed shelf.
    Role,
    /// The catalog material it is cut from.
    Material,
    /// Which edges are banded, or with which edge band.
    EdgeBanding,
    /// The axis its grain runs along.
    GrainAxis,
    /// Its holes and grooves.
    Features,
}

/// One part that a change touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    /// The piece the part belongs to.
    pub piece: PieceId,
    /// The part's label within its piece.
    pub label: String,
    #[serde(flatten)]
    pub kind: ChangeKind,
}

type Index<'a> = BTreeMap<(PieceId, &'a str), &'a Part>;

fn index(pieces: &[Piece]) -> Index<'_> {
    pieces
        .iter()
        .flat_map(|piece| {
            piece
                .parts
                .iter()
                .map(move |part| ((piece.id, part.label.as_str()), part))
        })
        .collect()
}

fn change(piece: PieceId, part: &Part, kind: ChangeKind) -> Change {
    Change {
        piece,
        label: part.label.clone(),
        kind,
    }
}

/// How a part that exists before and after changed, if it did.
fn compare(was: &Part, now: &Part) -> Option<ChangeKind> {
    let (from, to) = (was.bounds.size(), now.bounds.size());
    let shift = now.bounds.min - was.bounds.min;
    let moved = (shift != Vec3::ZERO).then_some(shift);
    if from != to {
        return Some(ChangeKind::Resized {
            from,
            to,
            moved_by: moved,
        });
    }
    if let Some(by) = moved {
        return Some(ChangeKind::Moved { by });
    }
    let aspects: Vec<Aspect> = [
        (Aspect::Role, was.role != now.role),
        (Aspect::Material, was.material != now.material),
        (Aspect::EdgeBanding, was.edge_banding != now.edge_banding),
        (Aspect::GrainAxis, was.grain_axis != now.grain_axis),
        (Aspect::Features, was.features != now.features),
    ]
    .into_iter()
    .filter_map(|(aspect, differs)| differs.then_some(aspect))
    .collect();
    (!aspects.is_empty()).then_some(ChangeKind::Modified { aspects })
}

/// Every part that was added, moved, resized or modified, in the order of the pieces
/// and their parts after the change, then every part that was removed, in the order
/// they had before.
pub(crate) fn diff(before: &[Piece], after: &[Piece]) -> Vec<Change> {
    let (old, new) = (index(before), index(after));
    let mut changes = Vec::new();
    for piece in after {
        for part in &piece.parts {
            let kind = match old.get(&(piece.id, part.label.as_str())) {
                None => Some(ChangeKind::Added),
                Some(was) => compare(was, part),
            };
            if let Some(kind) = kind {
                changes.push(change(piece.id, part, kind));
            }
        }
    }
    for piece in before {
        for part in &piece.parts {
            if !new.contains_key(&(piece.id, part.label.as_str())) {
                changes.push(change(piece.id, part, ChangeKind::Removed));
            }
        }
    }
    changes
}

/// A whole design replaced by another: every old part removed, then every new part
/// added, each in piece and part order.
pub(crate) fn replaced(before: &[Piece], after: &[Piece]) -> Vec<Change> {
    let removed = before.iter().flat_map(|piece| {
        piece
            .parts
            .iter()
            .map(|part| change(piece.id, part, ChangeKind::Removed))
    });
    let added = after.iter().flat_map(|piece| {
        piece
            .parts
            .iter()
            .map(|part| change(piece.id, part, ChangeKind::Added))
    });
    removed.chain(added).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::geometry::{Aabb, Axis};
    use joinwright_core::material::MaterialId;
    use joinwright_core::part::{PartId, Role};

    fn part(id: u32, label: &str, min: Vec3, max: Vec3) -> Part {
        Part {
            id: PartId(id),
            label: label.to_string(),
            role: Role::Side,
            material: MaterialId::new("melamine-white-18"),
            bounds: Aabb::from_corners(min, max),
            thickness_axis: Axis::X,
            grain_axis: None,
            edge_banding: BTreeMap::new(),
            features: Vec::new(),
        }
    }

    fn piece(parts: Vec<Part>) -> Piece {
        Piece {
            id: PieceId(0),
            name: "Test".to_string(),
            parts,
            connections: Vec::new(),
            placement: None,
        }
    }

    #[test]
    fn a_part_that_grows_and_shifts_reports_both() {
        let before = piece(vec![part(
            0,
            "A",
            Vec3::mm(0, 0, 0),
            Vec3::mm(18, 300, 700),
        )]);
        let after = piece(vec![part(
            0,
            "A",
            Vec3::mm(0, 0, 10),
            Vec3::mm(18, 300, 800),
        )]);
        assert_eq!(
            diff(&[before], &[after]),
            [Change {
                piece: PieceId(0),
                label: "A".to_string(),
                kind: ChangeKind::Resized {
                    from: Vec3::mm(18, 300, 700),
                    to: Vec3::mm(18, 300, 790),
                    moved_by: Some(Vec3::mm(0, 0, 10)),
                },
            }]
        );
    }

    #[test]
    fn changes_follow_part_order_not_label_order() {
        let a = part(0, "B", Vec3::mm(0, 0, 0), Vec3::mm(18, 300, 700));
        let b = part(1, "AA", Vec3::mm(100, 0, 0), Vec3::mm(118, 300, 700));
        let changes = diff(&[], &[piece(vec![a, b])]);
        let labels: Vec<&str> = changes.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["B", "AA"]);
    }

    #[test]
    fn applied_changes_serialize_for_clients() {
        let change = Change {
            piece: PieceId(0),
            label: "F".into(),
            kind: ChangeKind::Moved {
                by: Vec3::mm(0, 0, 64),
            },
        };
        assert_eq!(
            serde_json::to_value(&change).unwrap(),
            serde_json::json!({ "piece": 0, "label": "F", "change": "moved", "by": { "x": "0", "y": "0", "z": "64" } })
        );
        let modified = Change {
            piece: PieceId(2),
            label: "A".into(),
            kind: ChangeKind::Modified {
                aspects: vec![Aspect::EdgeBanding, Aspect::GrainAxis],
            },
        };
        assert_eq!(
            serde_json::to_value(&modified).unwrap(),
            serde_json::json!({ "piece": 2, "label": "A", "change": "modified", "aspects": ["edge_banding", "grain_axis"] })
        );
        let added = Change {
            piece: PieceId(1),
            label: "B".into(),
            kind: ChangeKind::Added,
        };
        assert_eq!(
            serde_json::to_value(&added).unwrap(),
            serde_json::json!({ "piece": 1, "label": "B", "change": "added" })
        );
    }

    #[test]
    fn a_part_changed_in_place_is_modified() {
        let before = part(0, "A", Vec3::mm(0, 0, 0), Vec3::mm(18, 300, 700));
        let mut after = before.clone();
        after.role = Role::Back;
        after.grain_axis = Some(Axis::Z);
        assert_eq!(
            compare(&before, &after),
            Some(ChangeKind::Modified {
                aspects: vec![Aspect::Role, Aspect::GrainAxis]
            })
        );
        assert_eq!(compare(&before, &before), None);
    }
}
