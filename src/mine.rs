//! Magnitude of completeness (docs/madencilik.md §1).
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mc {
    Insufficient,
    Unstable,
    Value { mc: f64, method: &'static str },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Completeness {
    pub n: usize,
    /// Event counts by magnitude bin, in tenths.
    pub bins: BTreeMap<i32, usize>,
    pub mc: Mc,
}

/// Takes magnitudes of a single known type from one region and period.
pub fn completeness(magnitudes: impl Iterator<Item = f64>) -> Completeness {
    let mut bins = BTreeMap::new();
    for m in magnitudes {
        // Bins are [m-0.05, m+0.05).
        *bins.entry((m * 10.0 + 0.5).floor() as i32).or_insert(0) += 1;
    }
    let n = bins.values().sum();
    let mc = match n {
        0..30 => Mc::Insufficient,
        30..50 => {
            // On a tie max_by_key keeps the last, i.e. the largest magnitude, as in ZMAP7.
            let (mode, _) = bins.iter().max_by_key(|(_, &count)| count).unwrap();
            Mc::Value {
                mc: f64::from(mode + 2) / 10.0,
                method: "MAXC+0,2",
            }
        }
        _ => stability(&bins).map_or(Mc::Unstable, |bin| Mc::Value {
            mc: f64::from(bin) / 10.0,
            method: "MBS",
        }),
    };
    Completeness { n, bins, mc }
}

/// First threshold whose b differs from the mean b of six thresholds by at most its sigma.
fn stability(bins: &BTreeMap<i32, usize>) -> Option<i32> {
    let (min, max) = (*bins.keys().next()?, *bins.keys().next_back()?);
    (min..=max - 5).find(|&bin| {
        let window: Option<Vec<_>> = (bin..=bin + 5).map(|t| b_value(bins, t)).collect();
        window.is_some_and(|window| {
            let mean = window.iter().map(|(b, _)| b).sum::<f64>() / 6.0;
            (mean - window[0].0).abs() <= window[0].1
        })
    })
}

/// Aki-Utsu b and Shi-Bolt sigma at or above a bin; needs at least five events.
fn b_value(bins: &BTreeMap<i32, usize>, threshold: i32) -> Option<(f64, f64)> {
    let above = || {
        bins.range(threshold..)
            .map(|(&bin, &count)| (f64::from(bin) / 10.0, count as f64))
    };
    let n: f64 = above().map(|(_, count)| count).sum();
    if n < 5.0 {
        return None;
    }
    let mean = above().map(|(m, count)| m * count).sum::<f64>() / n;
    let b = std::f64::consts::LOG10_E / (mean - (f64::from(threshold) / 10.0 - 0.05));
    let squares: f64 = above().map(|(m, count)| count * (m - mean).powi(2)).sum();
    let sigma = std::f64::consts::LN_10 * b * b * (squares / (n * (n - 1.0))).sqrt();
    Some((b, sigma))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(text: &str) -> Completeness {
        completeness(
            text.lines()
                .skip(1)
                .map(|line| line.split(',').nth(8).unwrap().parse().unwrap()),
        )
    }

    #[test]
    fn matches_independent_reference_within_synthetic_tolerance() {
        for (data, expected, truth) in [
            (
                include_str!("../tests/fixtures/mining/case_a_b1_0.csv"),
                include_str!("../tests/fixtures/mining/case_a_b1_0_expected.json"),
                2.5,
            ),
            (
                include_str!("../tests/fixtures/mining/case_b_b0_8.csv"),
                include_str!("../tests/fixtures/mining/case_b_b0_8_expected.json"),
                3.0,
            ),
        ] {
            let expected: serde_json::Value = serde_json::from_str(expected).unwrap();
            let mbs = &expected["mc"]["mbs"];
            let result = csv(data);
            let Mc::Value { mc, method: "MBS" } = result.mc else {
                panic!("{:?}", result.mc)
            };
            assert_eq!(mc, mbs["mc"].as_f64().unwrap());
            assert!((mc - truth).abs() <= 0.2 + 1e-9);
            let (b, sigma) = b_value(&result.bins, (mc * 10.0).round() as i32).unwrap();
            assert!((b - mbs["b_at_mc"].as_f64().unwrap()).abs() < 1e-6);
            assert!((sigma - mbs["sigma_b_at_mc"].as_f64().unwrap()).abs() < 1e-6);
        }
        let few = csv(include_str!(
            "../tests/fixtures/mining/case_e_insufficient.csv"
        ));
        assert_eq!((few.n, few.mc), (25, Mc::Insufficient));
    }

    #[test]
    fn real_sequence_matches_reference_and_rewinds_to_the_same_result() {
        let mut events = crate::ingest::parse_batch(
            &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..],
        )
        .unwrap()
        .events;
        events.sort_by_key(|event| event.origin_time_ms);
        let at = |cursor| {
            let range = crate::timeline::range(&events, (i64::MIN, cursor));
            let ids: Vec<_> = events[range.clone()].iter().map(|e| e.id.clone()).collect();
            let mb = events[range]
                .iter()
                .filter(|e| e.mag_type.as_deref() == Some("mb"));
            (ids, completeness(mb.filter_map(|e| e.magnitude)))
        };
        let middle = events[150].origin_time_ms;
        let before = at(middle);
        let (ids, all) = at(i64::MAX);
        assert_eq!((ids.len(), all.n), (316, 259));
        assert_eq!(
            all.mc,
            Mc::Value {
                mc: 4.3,
                method: "MBS"
            }
        );
        assert_ne!(before.0, ids);
        assert_eq!(at(middle), before);
    }

    #[test]
    fn sample_limits_choose_the_method() {
        // Synthetic, evenly repeated magnitudes 3.0-3.9; every bin ties or nearly ties.
        let run = |n| completeness((0..n).map(|i| 3.0 + f64::from(i % 10) / 10.0)).mc;
        assert_eq!(run(29), Mc::Insufficient);
        let maxc = |mc| Mc::Value {
            mc,
            method: "MAXC+0,2",
        };
        assert_eq!(run(30), maxc(4.1));
        assert_eq!(run(49), maxc(4.0));
        assert!(!matches!(
            run(50),
            Mc::Insufficient
                | Mc::Value {
                    method: "MAXC+0,2",
                    ..
                }
        ));
        // One magnitude has no six-point window.
        assert_eq!(completeness((0..50).map(|_| 4.0)).mc, Mc::Unstable);
    }
}
