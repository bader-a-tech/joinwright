//! Holes in one part must not run into each other, and blind holes drilled toward
//! each other from opposite faces must leave enough material between them.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Rules;
use joinwright_core::feature::{Feature, Hole};
use joinwright_core::geometry::Axis;
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;

pub(crate) fn check(piece: &Piece, rules: &Rules, out: &mut Vec<Issue>) {
    for part in &piece.parts {
        let holes: Vec<&Hole> = part
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Hole(hole) => Some(hole),
                Feature::Groove(_) => None,
            })
            .collect();
        for (i, a) in holes.iter().enumerate() {
            for b in &holes[i + 1..] {
                if a.connection == b.connection {
                    continue;
                }
                let label = part.label.as_str();
                if a.envelope().overlaps(&b.envelope()) {
                    out.push(Issue::error(
                        Code::HolesCollide,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, a {:?} hole runs into a {:?} hole",
                            a.kind, b.kind
                        ),
                    ));
                } else if meet(a, b, rules.min_material_behind_hole) {
                    out.push(Issue::error(
                        Code::HolesMeet,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, a {:?} hole and a {:?} hole drilled from opposite faces leave less than {} mm between them",
                            a.kind, b.kind, rules.min_material_behind_hole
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
    use joinwright_core::geometry::{Direction, Vec3};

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
}
