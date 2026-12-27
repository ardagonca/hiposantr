//! Completeness, b-value and clustering (docs/madencilik.md §§1, 2, 4).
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
    let mc = estimate(&bins, n);
    Completeness { n, bins, mc }
}

fn estimate(bins: &BTreeMap<i32, usize>, n: usize) -> Mc {
    match n {
        0..30 => Mc::Insufficient,
        30..50 => {
            // On a tie max_by_key keeps the last, i.e. the largest magnitude, as in ZMAP7.
            let (mode, _) = bins.iter().max_by_key(|(_, &count)| count).unwrap();
            Mc::Value {
                mc: f64::from(mode + 2) / 10.0,
                method: "MAXC+0,2",
            }
        }
        _ => stability(bins).map_or(Mc::Unstable, |bin| Mc::Value {
            mc: f64::from(bin) / 10.0,
            method: "MBS",
        }),
    }
}

/// Standard deviation of Mc over 300 resampled catalogs, as in the Python reference,
/// with the number of resamples that gave an Mc. None when cancelled.
pub fn mc_error(
    bins: &BTreeMap<i32, usize>,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Option<f64>, usize)> {
    let sample: Vec<i32> = bins
        .iter()
        .flat_map(|(&bin, &count)| std::iter::repeat_n(bin, count))
        .collect();
    // SplitMix64 with a fixed seed, so the same data always shows the same error.
    let mut state = 20_260_206_u64;
    let mut random = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut values = Vec::new();
    for _ in 0..300 {
        if cancelled() {
            return None;
        }
        let mut resampled = BTreeMap::new();
        for _ in 0..sample.len() {
            let i = (u128::from(random()) * sample.len() as u128) >> 64;
            *resampled.entry(sample[i as usize]).or_insert(0) += 1;
        }
        if let Mc::Value { mc, .. } = estimate(&resampled, sample.len()) {
            values.push(mc);
        }
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let squares: f64 = values.iter().map(|mc| (mc - mean).powi(2)).sum();
    let error = (values.len() > 1).then(|| (squares / (n - 1.0)).sqrt());
    Some((error, values.len()))
}

/// First threshold whose b differs from the mean b of six thresholds by at most its sigma.
fn stability(bins: &BTreeMap<i32, usize>) -> Option<i32> {
    let (min, max) = (*bins.keys().next()?, *bins.keys().next_back()?);
    (min..=max - 5).find(|&bin| {
        let window: Option<Vec<_>> = (bin..=bin + 5)
            .map(|t| b_value(bins, t).map(|b| (b.b, b.sigma)))
            .collect();
        window.is_some_and(|window| {
            let mean = window.iter().map(|(b, _)| b).sum::<f64>() / 6.0;
            (mean - window[0].0).abs() <= window[0].1
        })
    })
}

/// How far a b-value can be trusted, by sample size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    Rough,
    Standard,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BValue {
    pub b: f64,
    pub sigma: f64,
    pub n: usize,
}

impl BValue {
    /// Sample class; None means too few events to show b.
    pub fn class(&self) -> Option<Class> {
        match self.n {
            0..50 => None,
            50..100 => Some(Class::Rough),
            100..500 => Some(Class::Standard),
            _ => Some(Class::High),
        }
    }
}

/// Aki-Utsu b and Shi-Bolt sigma at or above a bin; needs at least five events.
pub fn b_value(bins: &BTreeMap<i32, usize>, threshold: i32) -> Option<BValue> {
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
    Some(BValue {
        b,
        sigma,
        n: n as usize,
    })
}

/// Epicentre in kilometres on a plane, time in Julian years.
#[derive(Clone, Copy, Debug)]
pub struct Quake {
    pub year: f64,
    pub x: f64,
    pub y: f64,
    pub mag: f64,
}

/// Labels for time-sorted events. Parents are always earlier, so with a fixed b
/// every prefix of these lists equals the result for that prefix alone.
#[derive(Clone, Debug, Default)]
pub struct Clusters {
    /// Zaliapin-Ben-Zion nearest earlier neighbour and log10 of its distance.
    pub nearest: Vec<Option<(usize, f64)>>,
    /// Gardner-Knopoff mainshock that captured the event.
    pub gk: Vec<Option<usize>>,
}

/// None when cancelled.
pub fn clusters(quakes: &[Quake], b: f64, cancelled: &dyn Fn() -> bool) -> Option<Clusters> {
    Some(Clusters {
        nearest: nearest(quakes, b, cancelled)?,
        gk: gardner_knopoff(quakes, cancelled)?,
    })
}

// shortcut: compares all pairs, add a spatial index if a sample passes about 100 thousand events.
fn nearest(
    quakes: &[Quake],
    b: f64,
    cancelled: &dyn Fn() -> bool,
) -> Option<Vec<Option<(usize, f64)>>> {
    let weights: Vec<f64> = quakes.iter().map(|q| 10_f64.powf(-b * q.mag)).collect();
    let mut result = Vec::with_capacity(quakes.len());
    for child in quakes {
        if cancelled() {
            return None;
        }
        let earlier = quakes.partition_point(|q| q.year < child.year);
        let mut best: Option<(usize, f64)> = None;
        for i in (0..earlier).rev() {
            let parent = &quakes[i];
            let squared = ((child.x - parent.x).powi(2) + (child.y - parent.y).powi(2)).max(1e-6);
            let scale = (child.year - parent.year) * weights[i];
            // r^1.5 bounds r^1.6 from below beyond 1 km and avoids most powf calls.
            let bound = if squared >= 1.0 {
                scale * (squared * squared.sqrt()).sqrt()
            } else {
                0.0
            };
            if best.is_some_and(|(_, eta)| bound > eta) {
                continue;
            }
            let eta = scale * squared.powf(0.8);
            if best.is_none_or(|(_, other)| eta <= other) {
                best = Some((i, eta));
            }
        }
        result.push(best.map(|(i, eta)| (i, eta.log10())));
    }
    Some(result)
}

fn gardner_knopoff(quakes: &[Quake], cancelled: &dyn Fn() -> bool) -> Option<Vec<Option<usize>>> {
    let mut order: Vec<usize> = (0..quakes.len()).collect();
    // The sort is stable, so equal magnitudes stay in time order.
    order.sort_by(|&a, &b| quakes[b].mag.total_cmp(&quakes[a].mag));
    let mut captured = vec![None; quakes.len()];
    for main in order {
        if cancelled() {
            return None;
        }
        if captured[main].is_some() {
            continue;
        }
        let Quake { year, x, y, mag } = quakes[main];
        let radius = 10_f64.powf(0.1238 * mag + 0.983);
        let days = 10_f64.powf(if mag < 6.5 {
            0.5409 * mag - 0.547
        } else {
            0.032 * mag + 2.7389
        });
        let first = quakes.partition_point(|q| q.year < year);
        for (i, q) in quakes.iter().enumerate().skip(first) {
            if (q.year - year) * 365.25 > days {
                break;
            }
            if q.mag < mag && captured[i].is_none() && (q.x - x).hypot(q.y - y) <= radius {
                captured[i] = Some(main);
            }
        }
    }
    Some(captured)
}

/// Half-unit histogram of log10 eta for display.
pub fn eta_bins(etas: impl Iterator<Item = f64>) -> BTreeMap<i32, usize> {
    let mut bins = BTreeMap::new();
    for eta in etas {
        *bins.entry((eta * 2.0).floor() as i32).or_insert(0) += 1;
    }
    bins
}

/// Threshold between clustered and background log10 eta: where the two parts of a Gaussian
/// mixture are equally likely (Hicks 2011; Zaliapin and Ben-Zion 2013, supporting information D).
/// None unless the fitted density really has a valley between its two parts.
pub fn threshold(etas: impl Iterator<Item = f64>) -> Option<f64> {
    // Fine bins make the fit independent of the number of events.
    const WIDTH: f64 = 0.05;
    let mut bins = BTreeMap::new();
    for eta in etas {
        *bins.entry((eta / WIDTH).floor() as i32).or_insert(0.0) += 1.0;
    }
    let data: Vec<(f64, f64)> = bins
        .into_iter()
        .map(|(bin, count)| ((f64::from(bin) + 0.5) * WIDTH, count))
        .collect();
    let total: f64 = data.iter().map(|(_, count)| count).sum();
    // Weight, mean and variance of a part, given each bin's share in it.
    let part = |share: &dyn Fn(usize) -> f64| {
        let sum = |value: &dyn Fn(f64) -> f64| -> f64 {
            let each = data.iter().enumerate();
            each.map(|(i, (x, count))| share(i) * count * value(*x))
                .sum()
        };
        let weight = sum(&|_| 1.0);
        let mean = sum(&|x| x) / weight;
        let variance = sum(&|x| (x - mean).powi(2)) / weight;
        (weight / total, mean, variance.max(WIDTH * WIDTH))
    };
    let density = |(weight, mean, variance): (f64, f64, f64), x: f64| {
        weight * (-(x - mean).powi(2) / (2.0 * variance)).exp() / variance.sqrt()
    };
    // Start from the lower and upper half of the events.
    let mut below = 0.0;
    let half = data.iter().position(|(_, count)| {
        below += count;
        below >= total / 2.0
    })?;
    let mut low = part(&|i| f64::from(u8::from(i <= half)));
    let mut high = part(&|i| f64::from(u8::from(i > half)));
    for _ in 0..1000 {
        let shares: Vec<f64> = data
            .iter()
            .map(|(x, _)| density(low, *x) / (density(low, *x) + density(high, *x)))
            .collect();
        let previous = (low.1, high.1);
        low = part(&|i| shares[i]);
        high = part(&|i| 1.0 - shares[i]);
        if (low.1 - previous.0).abs() + (high.1 - previous.1).abs() < 1e-7 {
            break;
        }
    }
    let at = |step: usize| low.1 + (high.1 - low.1) * step as f64 / 400.0;
    let mixture: Vec<f64> = (0..=400)
        .map(|step| density(low, at(step)) + density(high, at(step)))
        .collect();
    let lowest = (0..=400).min_by(|&a, &b| mixture[a].total_cmp(&mixture[b]))?;
    // NaN from an empty part fails this test too.
    let valley = low.1 < high.1
        && mixture[lowest] < mixture[0].min(mixture[400])
        && mixture.iter().all(|value| value.is_finite());
    let crossing = (0..=400).find(|&step| density(low, at(step)) <= density(high, at(step)))?;
    valley.then(|| at(crossing))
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
            let BValue { b, sigma, n } = b_value(&result.bins, (mc * 10.0).round() as i32).unwrap();
            assert_eq!(n as u64, mbs["n_at_mc"].as_u64().unwrap());
            assert!((b - mbs["b_at_mc"].as_f64().unwrap()).abs() < 1e-6);
            assert!((sigma - mbs["sigma_b_at_mc"].as_f64().unwrap()).abs() < 1e-6);
            // Different random streams, so the two bootstrap errors only agree closely.
            let reference = &expected["second_check"]["bootstrap"]["mc_mbs"];
            let (error, valid) = mc_error(&result.bins, &|| false).unwrap();
            println!("Mc hata payı {error:?}, geçerli {valid}/300, referans {reference}");
            assert!((error.unwrap() - reference["std"].as_f64().unwrap()).abs() < 0.05);
            assert!(valid.abs_diff(reference["n_valid"].as_u64().unwrap() as usize) <= 6);
            assert_eq!(mc_error(&result.bins, &|| true), None);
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

    fn quakes(text: &str) -> Vec<Quake> {
        let rows = text.lines().skip(1).map(|line| {
            let field: Vec<&str> = line.split(',').collect();
            let number = |i: usize| field[i].parse().unwrap();
            Quake {
                year: number(2),
                x: number(3),
                y: number(4),
                mag: number(8),
            }
        });
        rows.collect()
    }

    #[test]
    fn clusters_match_the_all_pairs_reference() {
        let sample = quakes(include_str!(
            "../tests/fixtures/mining/case_c_bg_aftershock.csv"
        ));
        let expected: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/mining/case_c_bg_aftershock_expected.json"
        ))
        .unwrap();
        let bins = completeness(sample.iter().map(|q| q.mag)).bins;
        let b = b_value(&bins, 25).unwrap().b;
        let result = clusters(&sample, b, &|| false).unwrap();
        let limit = threshold(result.nearest.iter().flatten().map(|(_, eta)| *eta)).unwrap();
        let id = |i: usize| format!("c_{:04}", i + 1);
        for (i, row) in expected["events_ground_truth_and_expected"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(
                result.gk[i].map(id).as_deref(),
                row["gk_parent_id"].as_str()
            );
            let Some((parent, eta)) = result.nearest[i] else {
                assert!(row["zbz_parent_id"].is_null());
                continue;
            };
            assert_eq!(Some(id(parent).as_str()), row["zbz_parent_id"].as_str());
            assert!((eta - row["zbz_log10_eta"].as_f64().unwrap()).abs() < 1e-6);
            assert_eq!(eta < limit, row["zbz_clustered"].as_bool().unwrap());
        }

        let sample = quakes(include_str!(
            "../tests/fixtures/mining/case_d_hand_check.csv"
        ));
        let expected: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/mining/case_d_hand_check_expected.json"
        ))
        .unwrap();
        let result = clusters(&sample, 1.0, &|| false).unwrap();
        for (i, row) in expected["zbz_nearest_neighbours"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let eta = result.nearest[i].map(|(_, eta)| eta);
            assert_eq!(eta.is_some(), row["log10_eta"].is_number());
            if let Some(eta) = eta {
                assert!((eta - row["log10_eta"].as_f64().unwrap()).abs() < 1e-7);
            }
        }
        // By hand: M6.8 captures d_03, M5.2 captures d_06.
        assert_eq!(result.gk, [None, None, Some(1), None, None, Some(4)]);
        assert!(clusters(&sample, 1.0, &|| true).is_none());
    }

    #[test]
    fn every_prefix_equals_an_independent_calculation() {
        let mut sample = quakes(include_str!(
            "../tests/fixtures/mining/case_c_bg_aftershock.csv"
        ));
        // Simultaneous events cannot be each other's parents.
        sample[60].year = sample[59].year;
        let all = clusters(&sample, 0.9, &|| false).unwrap();
        for n in [0, 1, 59, 61, 90, 120] {
            let alone = clusters(&sample[..n], 0.9, &|| false).unwrap();
            assert_eq!(alone.nearest, all.nearest[..n]);
            assert_eq!(alone.gk, all.gk[..n]);
        }
    }

    #[test]
    fn threshold_needs_two_separate_modes() {
        let limit = |counts: &[usize]| {
            let mut etas = Vec::new();
            for (i, &count) in counts.iter().enumerate() {
                let step = |k| (i as f64 + (k as f64 + 0.5) / count as f64) / 2.0;
                etas.extend((0..count).map(step));
            }
            threshold(etas.into_iter())
        };
        assert_eq!(limit(&[]), None);
        assert_eq!(limit(&[2, 14, 34, 34, 14, 2]), None);
        let between = limit(&[1, 9, 20, 9, 1, 0, 0, 1, 9, 20, 9, 1]).unwrap();
        assert!((2.4..3.6).contains(&between), "{between}");
        // Catalogs without any clustering must not be split.
        for text in [
            include_str!("../tests/fixtures/mining/case_a_b1_0.csv"),
            include_str!("../tests/fixtures/mining/case_b_b0_8.csv"),
        ] {
            let labels = clusters(&quakes(text), 1.0, &|| false).unwrap();
            let etas = labels.nearest.iter().flatten().map(|(_, eta)| *eta);
            assert_eq!(threshold(etas), None);
        }
    }

    #[test]
    fn sample_classes_change_at_their_limits() {
        let class = |n| {
            let value = BValue {
                b: 1.0,
                sigma: 0.1,
                n,
            };
            value.class()
        };
        assert_eq!(
            [class(49), class(50), class(99)],
            [None, Some(Class::Rough), Some(Class::Rough)]
        );
        assert_eq!(
            [class(100), class(499), class(500)],
            [
                Some(Class::Standard),
                Some(Class::Standard),
                Some(Class::High)
            ]
        );
    }

    #[test]
    fn etas_periods_recover_mc_b_and_clusters() {
        let text = include_str!("../tests/fixtures/mining/etas.csv");
        for (period, truth) in [("p1", 4.5), ("p2", 2.5)] {
            let rows: Vec<Vec<&str>> = text
                .lines()
                .map(|line| line.split(',').collect())
                .filter(|row: &Vec<&str>| row[0] == period)
                .collect();
            let number = |text: &str| text.parse::<f64>().unwrap();
            let result = completeness(rows.iter().map(|row| number(row[4])));
            let Mc::Value { mc, .. } = result.mc else {
                panic!("{period}: {:?}", result.mc)
            };
            let bin = (mc * 10.0).round() as i32;
            let value = b_value(&result.bins, bin).unwrap();
            let sample: Vec<_> = rows
                .iter()
                .filter(|row| (number(row[4]) * 10.0).round() as i32 >= bin)
                .collect();
            let quakes: Vec<_> = sample
                .iter()
                .map(|row| Quake {
                    year: number(row[1]),
                    x: number(row[2]),
                    y: number(row[3]),
                    mag: number(row[4]),
                })
                .collect();
            // Clustered: an earlier event of the same ETAS family is in the sample.
            let mut seen = std::collections::HashSet::new();
            let label: Vec<bool> = sample.iter().map(|row| !seen.insert(row[5])).collect();
            let f1 = |found: Vec<bool>| {
                let both = found.iter().zip(&label).filter(|(a, b)| **a && **b).count();
                let total = found.iter().chain(&label).filter(|x| **x).count();
                2.0 * both as f64 / total as f64
            };
            let labels = clusters(&quakes, value.b, &|| false).unwrap();
            let limit = threshold(labels.nearest.iter().flatten().map(|(_, eta)| *eta));
            let zbz = limit.map(|limit| {
                let near = |n: &Option<(usize, f64)>| n.is_some_and(|(_, eta)| eta < limit);
                f1(labels.nearest.iter().map(near).collect())
            });
            let gk = f1(labels.gk.iter().map(Option::is_some).collect());
            println!(
                "{period}: Mc {mc} (gerçek {truth}), {value:?}, eta0 {limit:?}, ZBZ F1 {zbz:?}, GK F1 {gk}, kümelenmiş {}",
                label.iter().filter(|x| **x).count()
            );
            assert!((mc - truth).abs() <= 0.2 + 1e-9);
            assert!(value.n >= 500 && (value.b - 1.0).abs() <= 2.0 * value.sigma);
            // The 0.85 target holds only for p1. No threshold reaches it for p2 (docs/dogrulama.md),
            // so there the measured value is guarded against getting worse.
            assert!(zbz.unwrap() >= if period == "p1" { 0.85 } else { 0.7 });
        }
    }

    /// Prints the figures in docs/dogrulama.md: cargo test real_sequences -- --nocapture
    #[test]
    fn real_sequences_are_masked_or_reproducible() {
        type Keep = fn(&crate::ingest::Event) -> bool;
        const DUZCE: i64 = 942_425_839_550;
        // Half way between the two epicentres.
        const MIDDLE: f64 = (29.864 + 31.161) / 2.0;
        let kahramanmaras = &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..];
        let izmit = &include_bytes!("../tests/fixtures/turkey_1999_08_12.geojson")[..];
        let cases: [(&str, &[u8], Keep); 6] = [
            ("Kahramanmaraş 2023", kahramanmaras, |_| true),
            ("İzmit-Düzce 1999", izmit, |_| true),
            ("Düzce öncesi", izmit, |e| e.origin_time_ms < DUZCE),
            ("Düzce ve sonrası", izmit, |e| e.origin_time_ms >= DUZCE),
            ("Batı", izmit, |e| e.longitude < MIDDLE),
            ("Doğu", izmit, |e| e.longitude >= MIDDLE),
        ];
        for (name, text, keep) in cases {
            let mut events = crate::ingest::parse_batch(text).unwrap().events;
            events.sort_by_key(|event| event.origin_time_ms);
            if text == izmit {
                let at = |id| events.iter().position(|e| e.id == id).unwrap();
                assert!(at("usp0009d4z") < at("usp0009hev"));
                assert_eq!(events[at("usp0009hev")].origin_time_ms, DUZCE);
                events.retain(|e| {
                    (39.5..=41.5).contains(&e.latitude) && (28.5..=32.5).contains(&e.longitude)
                });
            }
            events.retain(keep);
            let mut types: Vec<_> = events.iter().map(|e| e.mag_type.clone()).collect();
            types.sort();
            types.dedup();
            for mag_type in types {
                let of_type: Vec<_> = events
                    .iter()
                    .filter(|e| e.mag_type == mag_type && e.magnitude.is_some())
                    .collect();
                let result = completeness(of_type.iter().filter_map(|e| e.magnitude));
                let Mc::Value { mc, .. } = result.mc else {
                    println!("{name} {mag_type:?}: N {} {:?}", result.n, result.mc);
                    continue;
                };
                let bin = (mc * 10.0).round() as i32;
                let value = b_value(&result.bins, bin).unwrap();
                let error = mc_error(&result.bins, &|| false).unwrap();
                println!(
                    "{name} {mag_type:?}: N {} Mc {mc} ± {error:?} {value:?} {:?}",
                    result.n,
                    value.class()
                );
                if value.class().is_none() {
                    continue;
                }
                let quakes: Vec<_> = of_type
                    .iter()
                    .filter(|e| (e.magnitude.unwrap() * 10.0 + 0.5).floor() as i32 >= bin)
                    .map(|e| {
                        let [x, y, _] = crate::scene::local(e.longitude, e.latitude, 0.0);
                        Quake {
                            year: e.origin_time_ms as f64 / 31_557_600_000.0,
                            x,
                            y,
                            mag: e.magnitude.unwrap(),
                        }
                    })
                    .collect();
                let labels = clusters(&quakes, value.b, &|| false).unwrap();
                let limit = threshold(labels.nearest.iter().flatten().map(|(_, eta)| *eta));
                let gk = labels.gk.iter().flatten().count();
                let zbz = limit.map(|limit| {
                    let near = labels.nearest.iter().flatten();
                    near.filter(|(_, eta)| *eta < limit).count()
                });
                println!(
                    "    eşik {limit:?}, ZBZ kümelenmiş {zbz:?}, GK kümelenmiş {gk} / {}",
                    quakes.len()
                );
                if name != "Kahramanmaraş 2023" {
                    continue;
                }
                assert_eq!(mag_type.as_deref(), Some("mb"));
                assert_eq!((mc, value.n), (4.3, 191));
                assert!((value.b - 1.397645).abs() < 1e-6 && (value.sigma - 0.101707).abs() < 1e-6);
            }
        }
    }

    /// Run with: cargo test --release performance -- --ignored --nocapture
    #[test]
    #[ignore = "timing, meaningful only in release"]
    fn performance() {
        use std::time::Instant;
        let mut event = crate::ingest::parse_batch(
            &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..],
        )
        .unwrap()
        .events
        .swap_remove(0);
        event.raw_json = String::new();
        event.mag_type = Some("mb".into());
        // Synthetic, evenly spread events; only the timing matters.
        let events: Vec<_> = (0..250_000_i64)
            .map(|i| crate::ingest::Event {
                origin_time_ms: i * 10_000_000,
                longitude: 25.0 + (i * 7919 % 21_000) as f64 / 1000.0,
                latitude: 35.0 + (i * 104_729 % 8000) as f64 / 1000.0,
                magnitude: Some(2.0 + (i * 31 % 40) as f64 / 10.0),
                ..event.clone()
            })
            .collect();
        let p95 = |mut run: Box<dyn FnMut(i64) + '_>, times: i64| {
            let mut spent: Vec<_> = (0..times)
                .map(|i| {
                    let start = Instant::now();
                    run(i);
                    start.elapsed()
                })
                .collect();
            spent.sort();
            spent[times as usize * 95 / 100]
        };
        let filter = p95(
            Box::new(|i| {
                let window = (i * 1_000_000_000, i64::MAX);
                let range = crate::timeline::range(&events, window);
                let same = |e: &&crate::ingest::Event| {
                    e.mag_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case("mb"))
                };
                let sample = events[range]
                    .iter()
                    .filter(same)
                    .filter_map(|e| e.magnitude);
                std::hint::black_box(completeness(sample));
            }),
            50,
        );
        let area = eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(1900.0, 1000.0),
        );
        let camera = crate::scene::Camera::default();
        let pick = p95(
            Box::new(|i| {
                let at = eframe::egui::pos2(900.0 + i as f32, 500.0);
                std::hint::black_box(crate::scene::pick(&events, camera, area, at));
            }),
            100,
        );
        println!("250 bin olay: süzme ve histogram p95 {filter:?}, seçim p95 {pick:?}");
        for n in [10_000, 40_000] {
            let quakes: Vec<_> = events[..n]
                .iter()
                .map(|e| Quake {
                    year: e.origin_time_ms as f64 / 31_557_600_000.0,
                    x: e.longitude * 88.0,
                    y: e.latitude * 111.0,
                    mag: e.magnitude.unwrap(),
                })
                .collect();
            let start = Instant::now();
            let labels = clusters(&quakes, 1.0, &|| false).unwrap();
            let cluster = start.elapsed();
            let start = Instant::now();
            std::hint::black_box(threshold(labels.nearest.iter().flatten().map(|(_, e)| *e)));
            let limit = start.elapsed();
            let bins = completeness(quakes.iter().map(|q| q.mag)).bins;
            let start = Instant::now();
            std::hint::black_box(mc_error(&bins, &|| false));
            println!(
                "{n} olay: kümeleme {cluster:?}, eşik {limit:?}, Mc hata payı {:?}",
                start.elapsed()
            );
        }
    }
}
