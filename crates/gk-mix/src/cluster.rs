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

/// Python `automixer.features.next_cluster(current, centroids, policy, rng)`: one Markov step over
/// the cluster centroids. `contrast` weights by distance (self-distance 0, so it never stays),
/// `similarity` by `1 / (0.15 + d)` (near, and self, are likely). The weights are normalised by
/// their total before `Generator.choice(k, p=...)` draws from `rng`; a zero total draws
/// `integers(k)`.
pub fn next_cluster(
    current: usize,
    centroids: &[Vec<f64>],
    contrast: bool,
    rng: &mut crate::npgen::DefaultRng,
) -> usize {
    let k = centroids.len();
    if k <= 1 {
        return 0;
    }
    let cur = &centroids[current];
    let d: Vec<f64> = centroids
        .iter()
        .map(|c| {
            // numpy linalg.norm(axis=1): sqrt of the sum of squared differences.
            c.iter()
                .zip(cur.iter())
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt()
        })
        .collect();
    let w: Vec<f64> = if contrast {
        d
    } else {
        d.iter().map(|x| 1.0 / (0.15 + x)).collect()
    };
    let total: f64 = w.iter().sum();
    if total <= 0.0 {
        return rng.integers(k as u32) as usize;
    }
    let p: Vec<f64> = w.iter().map(|x| x / total).collect();
    rng.choice_weighted(&p)
}

#[cfg(test)]
mod next_cluster_tests {
    use super::*;
    use crate::npgen::DefaultRng;

    // Scratch numpy 2.4.6 run of automixer.features.next_cluster on the centroids below, seed 0
    // (start cluster from integers(4), then 8 steps). Oracle has not pinned this as a golden yet.
    fn centroids() -> Vec<Vec<f64>> {
        vec![
            vec![0.0, 0.0, 0.0, 0.0],
            vec![1.0, 0.5, -0.2, 0.3],
            vec![-0.7, 1.2, 0.4, -1.0],
            vec![0.2, -0.4, 0.9, 0.1],
        ]
    }

    fn walk(contrast: bool) -> Vec<usize> {
        let c = centroids();
        let mut rng = DefaultRng::new(0);
        let mut cur = rng.integers(4) as usize;
        let mut seq = vec![cur];
        for _ in 0..8 {
            cur = next_cluster(cur, &c, contrast, &mut rng);
            seq.push(cur);
        }
        seq
    }

    #[test]
    fn similarity_walk_matches_numpy() {
        assert_eq!(walk(false), vec![3, 3, 0, 0, 1, 2, 2, 2, 2]);
    }

    #[test]
    fn contrast_walk_matches_numpy() {
        assert_eq!(walk(true), vec![3, 1, 0, 1, 3, 2, 1, 3, 1]);
    }
}
