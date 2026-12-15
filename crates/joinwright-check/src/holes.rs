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

    /// The check as it was before the sweep: every hole against every groove, then
    /// against every later hole. The sweep must give exactly these issues, in order.
    fn brute_force(piece: &Piece, rules: &Rules) -> Vec<Issue> {
        let mut out = Vec::new();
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
        out
    }

    /// A part crowded with holes spread furthest along `wide`, drilled along every
    /// axis for a mix of connections, with a groove, and two pairs drilled toward each
    /// other along `wide`: one leaving exactly `behind` between them, which is enough,
    /// and one leaving a micrometer less, which is not.
    fn crowded(wide: Axis, seed: i64, behind: Length) -> Piece {
        use joinwright_core::material::MaterialId;
        use joinwright_core::part::{Part, PartId, Role};
        use joinwright_core::piece::PieceId;
        let directions = [
            Direction::PosX,
            Direction::NegX,
            Direction::PosY,
            Direction::NegY,
            Direction::PosZ,
            Direction::NegZ,
        ];
        let mut state = seed;
        let mut next = |range: i64| {
            state = (state * 1_103_515_245 + 12_345) % 2_147_483_648;
            state % range
        };
        let mut features = Vec::new();
        for _ in 0..500 {
            let mut h = hole(0, directions[next(6) as usize], 4 + next(20));
            h.connection = ConnectionId(next(6) as u32);
            h.entry = Vec3::mm(next(60), next(60), next(60)).with(wide, Length::mm(next(900)));
            h.diameter = Length::mm(2 + next(12));
            features.push(Feature::Hole(h));
        }
        features.push(Feature::Groove(Groove {
            connection: ConnectionId(9),
            region: Aabb::from_corners(Vec3::mm(0, 0, 0), Vec3::mm(60, 60, 60)).union(
                &Aabb::from_corners(Vec3::ZERO, Vec3::mm(10, 10, 10).with(wide, Length::mm(900))),
            ),
        }));
        let toward = Direction::along(wide, true);
        for (start, gap) in [(1000, behind), (1100, behind - Length::from_um(1))] {
            let mut low = hole(0, toward, 8);
            low.connection = ConnectionId(7);
            low.entry = Vec3::mm(30, 30, 30).with(wide, Length::mm(start));
            let mut high = hole(0, toward.opposite(), 8);
            high.connection = ConnectionId(8);
            high.entry = low.end().moved(toward, gap + Length::mm(8));
            features.extend([Feature::Hole(low), Feature::Hole(high)]);
        }
        Piece {
            id: PieceId(0),
            name: "Crowded".to_string(),
            parts: vec![Part {
                id: PartId(0),
                label: "A".to_string(),
                role: Role::Side,
                material: MaterialId::new("melamine-white-18"),
                bounds: Aabb::from_corners(Vec3::ZERO, Vec3::mm(1200, 1200, 1200)),
                thickness_axis: Axis::X,
                grain_axis: None,
                edge_banding: std::collections::BTreeMap::new(),
                features,
            }],
            connections: Vec::new(),
            placement: None,
        }
    }

    /// The sweep gives exactly the issues the loop over every pair gave, in the same
    /// order, whichever axis the holes spread along.
    #[test]
    fn the_sweep_gives_the_same_issues_as_comparing_every_pair() {
        let rules = joinwright_core::catalog::Catalog::builtin().rules;
        let behind = rules.min_material_behind_hole;
        for (wide, seed) in [(Axis::X, 7), (Axis::Y, 11), (Axis::Z, 13)] {
            let piece = crowded(wide, seed, behind);
            let mut swept = Vec::new();
            check(&piece, &rules, &mut swept);
            let expected = brute_force(&piece, &rules);
            assert_eq!(swept, expected, "{wide:?}");

            let count = |code: Code| expected.iter().filter(|i| i.code == code).count();
            assert!(
                count(Code::HolesCollide) > 100,
                "{wide:?}: too few collisions to test"
            );
            assert!(count(Code::HolesMeet) >= 1, "{wide:?}: no meeting pair");
            // Exactly `behind` apart is enough; a micrometer less is not.
            let at = |start: i64| {
                let entry = Vec3::mm(30, 30, 30).with(wide, Length::mm(start));
                format!("entering at ({}, {}, {})", entry.x, entry.y, entry.z)
            };
            let meets_from = |start: i64| {
                expected
                    .iter()
                    .any(|i| i.code == Code::HolesMeet && i.message.contains(&at(start)))
            };
            assert!(!meets_from(1000), "{wide:?}");
            assert!(meets_from(1100), "{wide:?}");
        }
    }
}
