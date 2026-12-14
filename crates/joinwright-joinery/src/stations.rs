//! Where connectors go along a joint, on the 32 mm grid.

use joinwright_core::catalog::Rules;
use joinwright_core::units::Length;

/// A joint too short for even one connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooShort {
    pub length: Length,
    pub min: Length,
}

/// Connector stations along a joint from `start` to `end`. The first sits one setback
/// in from `start` and the others follow on the pitch grid. The last stays at least a
/// setback from `end`, and no gap is longer than the largest whole number of pitches
/// within `max_connector_spacing` (one pitch if the spacing is smaller than a pitch).
pub fn stations(start: Length, end: Length, rules: &Rules) -> Result<Vec<Length>, TooShort> {
    let setback = rules.system32_front_setback;
    let pitch = rules.system32_pitch.um();
    let first = start + setback;
    let limit = end - setback;
    if limit < first {
        return Err(TooShort {
            length: end - start,
            min: setback * 2,
        });
    }
    let steps = (limit - first).um() / pitch;
    if steps == 0 {
        return Ok(vec![first]);
    }
    let steps_per_gap = (rules.max_connector_spacing.um() / pitch).max(1);
    let gaps = steps / steps_per_gap + i64::from(steps % steps_per_gap != 0);
    let mut found: Vec<Length> = (0..=gaps)
        .map(|i| first + Length::from_um(pitch * ((2 * i * steps + gaps) / (2 * gaps))))
        .collect();
    found.dedup();
    Ok(found)
}

/// Dowel positions: one beside each station, a pitch toward the middle of the joint.
/// A dowel is kept only if it stays between the outer stations and a full pitch away
/// from every station and every other dowel.
pub fn dowels(stations: &[Length], pitch: Length) -> Vec<Length> {
    let (Some(&first), Some(&last)) = (stations.first(), stations.last()) else {
        return Vec::new();
    };
    let middle = first + (last - first) / 2;
    let apart = |a: Length, b: Length| a.max(b) - a.min(b) >= pitch;
    let mut found: Vec<Length> = Vec::new();
    for &station in stations {
        let dowel = if station <= middle {
            station + pitch
        } else {
            station - pitch
        };
        let clear =
            stations.iter().all(|&s| apart(dowel, s)) && found.iter().all(|&d| apart(dowel, d));
        if (first..=last).contains(&dowel) && clear {
            found.push(dowel);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::catalog::Catalog;

    fn mm(value: i64) -> Length {
        Length::mm(value)
    }

    fn mms(values: &[i64]) -> Vec<Length> {
        values.iter().map(|&value| mm(value)).collect()
    }

    fn run(start: i64, end: i64) -> Result<Vec<Length>, TooShort> {
        stations(mm(start), mm(end), &Catalog::builtin().rules)
    }

    #[test]
    fn a_carcass_depth_gets_two_stations() {
        assert_eq!(run(0, 300), Ok(mms(&[37, 261])));
        assert_eq!(run(0, 286), Ok(mms(&[37, 229])));
    }

    #[test]
    fn long_joints_are_spread_under_the_maximum_spacing() {
        assert_eq!(
            run(0, 2000),
            Ok(mms(&[37, 325, 581, 869, 1125, 1413, 1669, 1957]))
        );
        assert_eq!(run(18, 782), Ok(mms(&[55, 279, 503, 727])));
    }

    #[test]
    fn every_gap_is_on_the_grid_and_within_the_spacing() {
        for end in (74..3000).step_by(7) {
            let found = run(0, end).unwrap();
            assert_eq!(found[0], mm(37), "end {end}");
            assert!(*found.last().unwrap() <= mm(end - 37), "end {end}");
            for pair in found.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(gap > Length::ZERO && gap <= mm(300), "end {end}: gap {gap}");
                assert_eq!(gap.um() % 32_000, 0, "end {end}: gap {gap}");
            }
        }
    }

    #[test]
    fn short_joints_get_one_station_or_an_error() {
        assert_eq!(run(0, 100), Ok(mms(&[37])));
        assert_eq!(run(0, 74), Ok(mms(&[37])));
        assert_eq!(
            run(0, 73),
            Err(TooShort {
                length: mm(73),
                min: mm(74)
            })
        );
    }

    #[test]
    fn dowels_sit_a_pitch_inward_from_each_station() {
        let pitch = mm(32);
        assert_eq!(dowels(&mms(&[37, 261]), pitch), mms(&[69, 229]));
        assert_eq!(dowels(&mms(&[37, 229]), pitch), mms(&[69, 197]));
        assert_eq!(
            dowels(&mms(&[55, 279, 503, 727]), pitch),
            mms(&[87, 311, 471, 695])
        );
    }

    #[test]
    fn dowels_are_skipped_where_they_would_crowd_a_station() {
        let pitch = mm(32);
        assert_eq!(dowels(&mms(&[37]), pitch), Vec::<Length>::new());
        assert_eq!(dowels(&mms(&[37, 69]), pitch), Vec::<Length>::new());
        assert_eq!(dowels(&[], pitch), Vec::<Length>::new());
    }
}
