//! Placed pieces whose boards run into each other in the room.

mod common;

use common::{bookcase, compiled};
use joinwright_check::{Code, Issue, Severity, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{Piece, PieceId, Placement};
use joinwright_core::units::Length;

/// The reference bookcase, 800 wide, 2000 high and 300 deep, called `name`, standing
/// where `placement` puts it.
fn bookcase_at(id: u32, name: &str, placement: Option<(i64, i64, i64, u8)>) -> Piece {
    Piece {
        id: PieceId(id),
        name: name.to_string(),
        placement: placement.map(|(x, y, z, rotation)| Placement {
            x: Length::mm(x),
            y: Length::mm(y),
            z: Length::mm(z),
            rotation,
        }),
        ..compiled(bookcase())
    }
}

fn overlaps(pieces: &[Piece]) -> Vec<Issue> {
    validate(pieces, &Catalog::builtin())
        .issues
        .into_iter()
        .filter(|issue| issue.code == Code::PiecesOverlap)
        .collect()
}

#[test]
fn pieces_touching_side_by_side_or_stacked_do_not_overlap() {
    let pieces = [
        bookcase_at(0, "Left", Some((0, 0, 0, 0))),
        bookcase_at(1, "Right", Some((800, 0, 0, 0))),
        bookcase_at(2, "Above", Some((0, 0, 2000, 0))),
        // Turned a quarter, its back on x -300 and its front on x 0, beside Left.
        bookcase_at(3, "Turned", Some((0, -800, 0, 1))),
    ];
    assert_eq!(overlaps(&pieces), vec![]);
}

#[test]
fn pieces_sharing_space_get_a_warning_naming_both_and_the_overlap() {
    let pieces = [
        bookcase_at(0, "Left", Some((0, 0, 0, 0))),
        bookcase_at(1, "Right", Some((750, 100, 0, 0))),
    ];
    let found = overlaps(&pieces);
    assert_eq!(found.len(), 1, "{found:?}");
    let issue = &found[0];
    assert_eq!(issue.severity, Severity::Warning);
    assert_eq!(issue.piece, "Left");
    assert_eq!(
        issue.message,
        "Left and Right overlap in the room by 50 x 200 x 2000 mm, from (750, 100, 0) to (800, 300, 2000): board B of Left runs into board C of Right, and 20 more pairs of boards do too; move one of them with place_piece so the two only touch"
    );
}

#[test]
fn only_placed_pieces_are_compared() {
    // Unplaced pieces stand in a row of their own, so they never overlap anything.
    let pieces = [
        bookcase_at(0, "Placed", Some((0, 0, 0, 0))),
        bookcase_at(1, "Unplaced", None),
        bookcase_at(2, "Also unplaced", None),
    ];
    assert_eq!(overlaps(&pieces), vec![]);
}
