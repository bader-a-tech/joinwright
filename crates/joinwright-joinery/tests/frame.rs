mod common;

use common::{applied_back, bookcase, build, part};
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::template::TopBottomStyle;
use joinwright_core::units::Length;
use joinwright_joinery::{FrameError, JointFrame, edge_to_face, facing};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

#[test]
fn side_and_bottom_meet_edge_to_face() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "A"), part(&piece, "C")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::X,
            face: mm(18),
            into_host: Direction::NegX,
            guest_axis: Axis::Z,
            line_axis: Axis::Y,
            guest_center: mm(9),
            span: (mm(0), mm(300)),
        }
    );
}

#[test]
fn the_right_side_faces_the_other_way() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "B"), part(&piece, "C")).unwrap();
    assert_eq!((frame.face, frame.into_host), (mm(782), Direction::PosX));
}

#[test]
fn the_top_is_centered_near_the_top() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "A"), part(&piece, "D")).unwrap();
    assert_eq!(frame.guest_center, mm(1991));
}

#[test]
fn over_sides_makes_the_bottom_the_host() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params);
    let frame = edge_to_face(part(&piece, "C"), part(&piece, "A")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::Z,
            face: mm(18),
            into_host: Direction::NegZ,
            guest_axis: Axis::X,
            line_axis: Axis::Y,
            guest_center: mm(9),
            span: (mm(0), mm(300)),
        }
    );
}

#[test]
fn an_applied_back_is_the_host_of_its_screws() {
    let piece = build(&applied_back());
    let frame = edge_to_face(part(&piece, "E"), part(&piece, "A")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::Y,
            face: mm(297),
            into_host: Direction::PosY,
            guest_axis: Axis::X,
            line_axis: Axis::Z,
            guest_center: mm(9),
            span: (mm(0), mm(2000)),
        }
    );
}

#[test]
fn a_shelf_on_pins_faces_the_side_across_its_clearance() {
    let piece = build(&bookcase());
    let (side, shelf) = (part(&piece, "A"), part(&piece, "G"));
    let frame = facing(side, shelf).unwrap();
    assert_eq!(
        (frame.face, frame.into_host, frame.line_axis),
        (mm(18), Direction::NegX, Axis::Y)
    );
    assert_eq!(frame.span, (mm(0), mm(286)));
    assert_eq!(edge_to_face(side, shelf), Err(FrameError::NotTouching));
}

#[test]
fn rejects_parts_that_do_not_meet_edge_to_face() {
    let piece = build(&bookcase());
    assert_eq!(
        edge_to_face(part(&piece, "A"), part(&piece, "B")),
        Err(FrameError::FaceToFace)
    );
    assert_eq!(
        facing(part(&piece, "A"), part(&piece, "E")),
        Err(FrameError::Overlapping)
    );
}

#[test]
fn rejects_an_edge_that_runs_off_the_face() {
    let mut piece = build(&bookcase());
    piece.parts[0].bounds.max.y = mm(200);
    assert_eq!(
        edge_to_face(&piece.parts[0], part(&piece, "C")),
        Err(FrameError::EdgeOffFace)
    );
}
