//! Holes in one part must not run into each other or into another connection's
//! groove, and blind holes drilled toward each other from opposite faces must leave
//! enough material between them.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Rules;
use joinwright_core::feature::{Feature, Groove, Hole};
use joinwright_core::geometry::{Aabb, Axis, Vec3};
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
        let envelopes: Vec<Aabb> = holes.iter().map(|hole| hole.envelope()).collect();
        let mut pairs = near_pairs(&envelopes, rules.min_material_behind_hole)
            .into_iter()
            .peekable();
        for (i, &a) in holes.iter().enumerate() {
            for groove in &grooves {
                if groove.connection != a.connection && envelopes[i].overlaps(&groove.region) {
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
            while let Some((_, j)) = pairs.next_if(|&(first, _)| first == i) {
                let b = holes[j];
                if a.connection == b.connection {
                    continue;
                }
                if envelopes[i].overlaps(&envelopes[j]) {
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

/// Every pair `(i, j)`, `i < j`, of envelopes that could collide or meet, in the order
/// a loop over all pairs would visit them. A pair that collides overlaps on every axis,
/// and a pair that meets overlaps across its drill axis and is less than `behind` apart
/// along it, so on any one axis the two are less than `behind` apart. Sweeping along
/// the axis where the holes spread furthest finds those pairs without comparing every
/// pair: a side can have thousands of holes, and comparing all of them took seconds.
fn near_pairs(envelopes: &[Aabb], behind: Length) -> Vec<(usize, usize)> {
    let spread = |axis: Axis| {
        let starts = envelopes.iter().map(|e| e.min.get(axis));
        match (starts.clone().min(), starts.max()) {
            (Some(low), Some(high)) => high - low,
            _ => Length::ZERO,
        }
    };
    let axis = Axis::ALL
        .into_iter()
        .max_by_key(|&axis| spread(axis))
        .unwrap_or(Axis::X);
    let behind = behind.max(Length::ZERO);
    let mut order: Vec<usize> = (0..envelopes.len()).collect();
    order.sort_by_key(|&i| envelopes[i].min.get(axis));
    let mut pairs = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        let reach = envelopes[i].max.get(axis) + behind;
        for &j in &order[k + 1..] {
            if envelopes[j].min.get(axis) > reach {
                break;
            }
            pairs.push((i.min(j), i.max(j)));
        }
    }
    pairs.sort_unstable();
    pairs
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

    /// The sweep finds every pair that collides or meets: the same pairs a loop over
    /// all pairs would, on a crowded mix of holes drilled along every axis.
    #[test]
    fn the_sweep_misses_no_pair_that_collides_or_meets() {
        let behind = Length::mm(4);
        let directions = [
            Direction::PosX,
            Direction::NegX,
            Direction::PosY,
            Direction::NegY,
            Direction::PosZ,
            Direction::NegZ,
        ];
        let mut holes = Vec::new();
        let mut seed: i64 = 7;
        let mut next = |range: i64| {
            seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
            seed % range
        };
        for _ in 0..400 {
            let mut h = hole(next(200), directions[next(6) as usize], 4 + next(20));
            h.entry = Vec3::mm(next(120), next(120), next(120));
            h.diameter = Length::mm(2 + next(12));
            holes.push(h);
        }
        // Pairs drilled toward each other along each axis that leave too little between.
        for k in 0..30 {
            let (axis, at) = ([Axis::X, Axis::Y, Axis::Z][k % 3], 300 + 40 * k as i64);
            let toward = Direction::along(axis, true);
            let mut a = hole(0, toward, 8);
            a.entry = Vec3::mm(at, at, at).with(axis, Length::ZERO);
            let mut b = hole(0, toward.opposite(), 8);
            b.entry = Vec3::mm(at, at, at).with(axis, Length::mm(18));
            holes.extend([a, b]);
        }
        let envelopes: Vec<Aabb> = holes.iter().map(Hole::envelope).collect();
        let found = near_pairs(&envelopes, behind);
        let mut expected = Vec::new();
        for i in 0..holes.len() {
            for j in i + 1..holes.len() {
                if envelopes[i].overlaps(&envelopes[j]) || meet(&holes[i], &holes[j], behind) {
                    expected.push((i, j));
                }
            }
        }
        assert!(
            expected.len() > 100,
            "too few pairs to test: {}",
            expected.len()
        );
        let meeting = expected
            .iter()
            .filter(|&&(i, j)| !envelopes[i].overlaps(&envelopes[j]))
            .count();
        assert!(meeting >= 30, "too few meeting pairs to test: {meeting}");
        let missed: Vec<_> = expected.iter().filter(|p| !found.contains(p)).collect();
        assert!(missed.is_empty(), "missed {missed:?}");
        assert!(
            found.windows(2).all(|w| w[0] < w[1]),
            "pairs are in loop order"
        );
    }
}
