//! Holes in one part must not run into each other or into another connection's
//! groove, and blind holes drilled toward each other from opposite faces must leave
//! enough material between them.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Rules;
use joinwright_core::feature::{Feature, Groove, Hole};
use joinwright_core::geometry::{Axis, Vec3};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;

/// A hole named by its kind, connection and entry point, for messages.
fn describe(hole: &Hole) -> String {
    format!(
        "{:?} hole of connection {} entering at {}",
        hole.kind,
        hole.connection.0,
        at(hole.entry)
    )
}

fn at(point: Vec3) -> String {
    format!("({}, {}, {})", point.x, point.y, point.z)
}

pub(crate) fn check(piece: &Piece, rules: &Rules, out: &mut Vec<Issue>) {
    for part in &piece.parts {
        let label = part.label.as_str();
        let holes: Vec<&Hole> = part
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Hole(hole) => Some(hole),
                Feature::Groove(_) => None,
            })
            .collect();
        let grooves: Vec<&Groove> = part
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Groove(groove) => Some(groove),
                Feature::Hole(_) => None,
            })
            .collect();
        for (i, a) in holes.iter().enumerate() {
            for groove in &grooves {
                if groove.connection != a.connection && a.envelope().overlaps(&groove.region) {
                    out.push(Issue::error(
                        Code::HolesCollide,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, the {} runs into the groove of connection {}",
                            describe(a),
                            groove.connection.0
                        ),
                    ));
                }
            }
            for b in &holes[i + 1..] {
                if a.connection == b.connection {
                    continue;
                }
                if a.envelope().overlaps(&b.envelope()) {
                    out.push(Issue::error(
                        Code::HolesCollide,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, the {} runs into the {}",
                            describe(a),
                            describe(b)
                        ),
                    ));
                } else if meet(a, b, rules.min_material_behind_hole) {
                    out.push(Issue::error(
                        Code::HolesMeet,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, the {} and the {} are drilled from opposite faces and leave less than {} mm between them",
                            describe(a),
                            describe(b),
                            rules.min_material_behind_hole
                        ),
                    ));
                }
            }
        }
    }
}

/// Two blind holes on one line, drilled toward each other from opposite faces, whose
/// ends are closer than `behind`.
fn meet(a: &Hole, b: &Hole, behind: Length) -> bool {
    if a.through || b.through || a.direction != b.direction.opposite() {
        return false;
    }
    let axis = a.direction.axis();
    let (ea, eb) = (a.envelope(), b.envelope());
    let across = Axis::ALL
        .into_iter()
        .filter(|&other| other != axis)
        .all(|other| {
            ea.min.get(other) < eb.max.get(other) && eb.min.get(other) < ea.max.get(other)
        });
    if !across {
        return false;
    }
    let gap = if ea.max.get(axis) <= eb.min.get(axis) {
        eb.min.get(axis) - ea.max.get(axis)
    } else {
        ea.min.get(axis) - eb.max.get(axis)
    };
    gap < behind
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::connection::ConnectionId;
    use joinwright_core::feature::HoleKind;
    use joinwright_core::geometry::Direction;

    fn hole(x: i64, direction: Direction, depth: i64) -> Hole {
        Hole {
            connection: ConnectionId(0),
            kind: HoleKind::DowelFace,
            entry: Vec3::mm(x, 100, 100),
            direction,
            diameter: Length::mm(8),
            depth: Length::mm(depth),
            through: false,
        }
    }

    #[test]
    fn holes_from_opposite_faces_meet_when_too_little_is_left() {
        let behind = Length::mm(4);
        assert!(meet(
            &hole(0, Direction::PosX, 8),
            &hole(18, Direction::NegX, 8),
            behind
        ));
        assert!(!meet(
            &hole(0, Direction::PosX, 6),
            &hole(18, Direction::NegX, 6),
            behind
        ));
        assert!(!meet(
            &hole(0, Direction::PosX, 8),
            &hole(0, Direction::PosX, 8),
            behind
        ));
        let mut offset = hole(18, Direction::NegX, 8);
        offset.entry.y = Length::mm(120);
        assert!(!meet(&hole(0, Direction::PosX, 8), &offset, behind));
    }

    #[test]
    fn exactly_the_minimum_left_between_holes_is_enough() {
        // Two 7 mm holes from both faces of an 18 mm board leave exactly 4 mm.
        let (low, high) = (hole(0, Direction::PosX, 7), hole(18, Direction::NegX, 7));
        assert!(!meet(&low, &high, Length::mm(4)));
        assert!(meet(&low, &high, Length::from_um(4001)));
        let mut deeper = low.clone();
        deeper.depth = Length::from_um(7001);
        assert!(meet(&deeper, &high, Length::mm(4)));
    }

    #[test]
    fn the_higher_hole_may_come_first() {
        let behind = Length::mm(4);
        let (low, high) = (hole(0, Direction::PosX, 8), hole(18, Direction::NegX, 8));
        assert!(meet(&high, &low, behind));
        let (low, high) = (hole(0, Direction::PosX, 7), hole(18, Direction::NegX, 7));
        assert!(!meet(&high, &low, behind));
    }

    #[test]
    fn a_through_hole_never_meets_a_blind_one() {
        let behind = Length::mm(4);
        let mut through = hole(0, Direction::PosX, 8);
        through.through = true;
        let blind = hole(18, Direction::NegX, 8);
        assert!(!meet(&through, &blind, behind));
        assert!(!meet(&blind, &through, behind));
    }

    #[test]
    fn holes_that_only_touch_side_by_side_do_not_meet() {
        // 8 mm holes 8 mm apart only touch; a micrometer closer they share a line.
        let behind = Length::mm(4);
        let low = hole(0, Direction::PosX, 8);
        let mut beside = hole(18, Direction::NegX, 8);
        beside.entry.y = Length::mm(108);
        assert!(!meet(&low, &beside, behind));
        beside.entry.y = Length::from_um(107_999);
        assert!(meet(&low, &beside, behind));
    }
}
