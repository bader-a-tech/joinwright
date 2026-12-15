//! Placed pieces that run into each other in the room. Only placed pieces are
//! compared: a viewer stands the unplaced ones in a row of their own, clear of
//! everything, so where they stand says nothing about the room.
//!
//! Each board is compared as the box it fills in the room, so pieces that only touch,
//! such as units side by side or a wall unit standing on a base unit, don't overlap.
//! Handles and legs are fittings, not boards, and are not compared.

use crate::report::{Code, Issue};
use joinwright_core::geometry::{Aabb, Axis};
use joinwright_core::piece::Piece;

/// A placed piece with the box each of its boards fills in the room.
struct Placed<'a> {
    piece: &'a Piece,
    bounds: Aabb,
    boards: Vec<(&'a str, Aabb)>,
}

pub(crate) fn check(pieces: &[Piece], issues: &mut Vec<Issue>) {
    let placed: Vec<Placed> = pieces
        .iter()
        .filter_map(|piece| {
            let place = piece.placement?;
            Some(Placed {
                piece,
                bounds: piece.world_bounds()?,
                boards: piece
                    .parts
                    .iter()
                    .map(|part| (part.label.as_str(), place.aabb(&part.bounds)))
                    .collect(),
            })
        })
        .collect();
    for (index, first) in placed.iter().enumerate() {
        for second in &placed[index + 1..] {
            if first.bounds.overlaps(&second.bounds) {
                compare(first, second, issues);
            }
        }
    }
}

/// Warns once about two pieces if any of their boards share space, giving the box
/// around all the space they share and the first two boards that meet.
fn compare(first: &Placed, second: &Placed, issues: &mut Vec<Issue>) {
    let mut shared: Option<Aabb> = None;
    let mut meeting = None;
    let mut pairs = 0;
    for (label, board) in &first.boards {
        for (other_label, other) in &second.boards {
            let Some(common) = board.intersection(other) else {
                continue;
            };
            shared = Some(shared.map_or(common, |all| all.union(&common)));
            meeting.get_or_insert((*label, *other_label));
            pairs += 1;
        }
    }
    let (Some(region), Some((label, other_label))) = (shared, meeting) else {
        return;
    };
    let (a, b) = (&first.piece.name, &second.piece.name);
    let more = match pairs - 1 {
        0 => String::new(),
        1 => ", and 1 more pair of boards does too".to_string(),
        n => format!(", and {n} more pairs of boards do too"),
    };
    let size = region.size();
    issues.push(Issue::warning(
        Code::PiecesOverlap,
        first.piece,
        &[],
        format!(
            "{a} and {b} overlap in the room by {} x {} x {} mm, from ({}, {}, {}) to ({}, {}, {}): board {label} of {a} runs into board {other_label} of {b}{more}; move one of them with place_piece so the two only touch",
            size.get(Axis::X),
            size.get(Axis::Y),
            size.get(Axis::Z),
            region.min.x,
            region.min.y,
            region.min.z,
            region.max.x,
            region.max.y,
            region.max.z,
        ),
    ));
}
