//! k-means of the calibrated library-mixer features (Python `automixer.features.cluster`).
//!
//! Python calls scipy `kmeans2(norm, k, minit="points", missing="warn")` (iter 10) after
//! `np.random.seed(0)`. With `minit="points"` scipy draws the initial centres with
//! `RandomState.choice(n, k, replace=False)`, which is `permutation(n)[:k]`: a Fisher-Yates
//! shuffle over numpy's legacy draws. Lloyd iterations then follow scipy's order exactly: assign
//! labels to the current centres, recompute means (an empty cluster keeps its old centre), and
//! return the labels of the last assignment.

use crate::pyrandom::PyRandom;

/// `kmeans2` default iteration count.
const ITER: usize = 10;

/// Returns `(labels, centroids)` as `automixer.features.cluster`: `k` is clamped to `1..=n`, a
/// single cluster gets the mean row, and surviving clusters are renumbered in label order with
/// centroids recomputed from membership.
pub fn cluster(norm: &[Vec<f64>], k: usize, seed: u32) -> (Vec<usize>, Vec<Vec<f64>>) {
    let n = norm.len();
    let d = norm.first().map_or(0, Vec::len);
    let k = k.max(1).min(n);
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    if k <= 1 {
        let mean = (0..d)
            .map(|j| norm.iter().map(|r| r[j]).sum::<f64>() / n as f64)
            .collect();
        return (vec![0; n], vec![mean]);
    }
    let label = kmeans2_points(norm, k, seed);
    // Renumber the clusters that have members, in label order, and recompute their centroids.
    let mut present: Vec<usize> = label.clone();
    present.sort_unstable();
    present.dedup();
    let remap: Vec<usize> = label
        .iter()
        .map(|l| present.binary_search(l).expect("label is present"))
        .collect();
    let centroids = (0..present.len())
        .map(|c| {
            let members: Vec<&Vec<f64>> = remap
                .iter()
                .zip(norm)
                .filter(|(&r, _)| r == c)
                .map(|(_, row)| row)
                .collect();
            (0..d)
                .map(|j| members.iter().map(|r| r[j]).sum::<f64>() / members.len() as f64)
                .collect()
        })
        .collect();
    (remap, centroids)
}

/// scipy `kmeans2(data, k, iter=10, minit="points", missing="warn")` with `np.random.seed(seed)`.
/// Labels of the last assignment, as scipy returns them (the codebook is not needed).
fn kmeans2_points(data: &[Vec<f64>], k: usize, seed: u32) -> Vec<usize> {
    let n = data.len();
    let d = data[0].len();
    let mut rng = PyRandom::numpy_seed(seed);
    // RandomState.choice(n, k, replace=False) == permutation(n)[:k] (legacy Fisher-Yates).
    let mut perm: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = rng.numpy_interval(i as u32) as usize;
        perm.swap(i, j);
    }
    let mut code: Vec<Vec<f64>> = perm[..k].iter().map(|&i| data[i].clone()).collect();
    let mut label = vec![0usize; n];
    for _ in 0..ITER {
        label = data.iter().map(|row| nearest(row, &code)).collect();
        let mut sums = vec![vec![0.0; d]; k];
        let mut counts = vec![0usize; k];
        for (row, &l) in data.iter().zip(&label) {
            counts[l] += 1;
            for j in 0..d {
                sums[l][j] += row[j];
            }
        }
        for c in 0..k {
            if counts[c] > 0 {
                for j in 0..d {
                    code[c][j] = sums[c][j] / counts[c] as f64;
                }
            }
        }
    }
    label
}

/// Index of the nearest centre by squared Euclidean distance; the first centre wins ties
/// (scipy's `vq` C loop uses a strict `<`).
fn nearest(row: &[f64], code: &[Vec<f64>]) -> usize {
    let mut best = 0;
    let mut best_d = f64::INFINITY;
    for (c, centre) in code.iter().enumerate() {
        let dist: f64 = row.iter().zip(centre).map(|(a, b)| (a - b) * (a - b)).sum();
        if dist < best_d {
            best_d = dist;
            best = c;
        }
    }
    best
}
