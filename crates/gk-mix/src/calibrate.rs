//! Rank calibration of one library-mixer axis (Python `automixer.features.calibrate`, one column).
//!
//! Each axis is mapped to [0, 1] by its rank within the corpus: the smallest value gets 0, the
//! largest gets 1, and tied values share the mean of their positions (numpy `np.unique` path in
//! Python). One grain alone gets 0.5. Ranks divide by `n - 1`. This is deterministic and needs no
//! reference audio; the Python probe that fixed the cases below is `automixer.features.calibrate`
//! run on the same values.

/// Rank-normalize `values` to [0, 1]. Returns one value per input, in input order.
pub fn calibrate_axis(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![0.5];
    }
    let mut order: Vec<usize> = (0..n).collect();
    // Stable sort, as numpy's mergesort argsort.
    order.sort_by(|&a, &b| {
        values[a]
            .partial_cmp(&values[b])
            .expect("finite feature values")
    });
    let mut out = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && values[order[j + 1]] == values[order[i]] {
            j += 1;
        }
        // Positions i..=j share one value: their average rank is (i + j) / 2.
        let avg = (i + j) as f64 / 2.0;
        for &idx in &order[i..=j] {
            out[idx] = avg / (n - 1) as f64;
        }
        i = j + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-12, "{x} != {y}");
        }
    }

    // Values from the Python probe (automixer.features.calibrate, centroid column).
    #[test]
    fn distinct_values_spread_over_unit_interval() {
        close(
            &calibrate_axis(&[0.3, 0.1, 0.9, 0.5]),
            &[1.0 / 3.0, 0.0, 1.0, 2.0 / 3.0],
        );
    }

    #[test]
    fn ties_share_the_mean_rank() {
        close(
            &calibrate_axis(&[2.0, 1.0, 2.0, 1.0, 3.0, 2.0]),
            &[0.6, 0.1, 0.6, 0.1, 1.0, 0.6],
        );
    }

    #[test]
    fn single_grain_is_half() {
        close(&calibrate_axis(&[7.5]), &[0.5]);
    }

    #[test]
    fn all_equal_share_the_middle_rank() {
        close(&calibrate_axis(&[4.0, 4.0, 4.0]), &[0.5, 0.5, 0.5]);
    }

    #[test]
    fn saturated_axis_still_spreads() {
        close(
            &calibrate_axis(&[1.0, 1.0, 0.2, 1.0, 0.5]),
            &[0.75, 0.75, 0.0, 0.75, 0.25],
        );
    }

    #[test]
    fn empty_corpus_is_empty() {
        assert!(calibrate_axis(&[]).is_empty());
    }
}
