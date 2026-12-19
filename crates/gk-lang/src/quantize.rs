//! Deterministic placement grid of the quantized mixer (`m q`, Python `automixer/mixers/quantized_mixer.py`
//! and `automixer/iterators/grid.py`).
//!
//! Only the placement is here: the Bjorklund euclidean pattern E(k, n), the tiling of that pattern over
//! the output, and the gap-fill slot list (the rest slots that `fill` gives a grain). The random choice of
//! which onset feeds each slot is not here; the caller draws it with `pyrandom::PyRandom`, which
//! reproduces Python's `random` stream.

/// Python `euclidean(k, n)`: the canonical Bjorklund rhythm as 0/1 values.
///
/// Degenerate cases are clamped, never raised: k<=0 gives all rests, k>=n all hits, n<=0 is empty.
pub fn euclidean(k: i64, n: i64) -> Vec<u8> {
    if n <= 0 {
        return Vec::new();
    }
    let n = n as usize;
    let k = k.clamp(0, n as i64) as usize;
    if k == 0 {
        return vec![0; n];
    }
    if k == n {
        return vec![1; n];
    }
    // Each element is a group: a hit followed by the rests that trail it.
    let mut groups: Vec<Vec<u8>> = (0..k).map(|_| vec![1]).collect();
    let mut remainders: Vec<Vec<u8>> = (0..n - k).map(|_| vec![0]).collect();
    while remainders.len() > 1 {
        let count = groups.len().min(remainders.len());
        let leftover: Vec<Vec<u8>> = if groups.len() > remainders.len() {
            groups[count..].to_vec()
        } else {
            remainders[count..].to_vec()
        };
        let paired: Vec<Vec<u8>> = (0..count)
            .map(|i| {
                let mut g = groups[i].clone();
                g.extend_from_slice(&remainders[i]);
                g
            })
            .collect();
        groups = paired;
        remainders = leftover;
    }
    groups.into_iter().chain(remainders).flatten().collect()
}

/// Python `grid_slots(beat_period, pattern, total_ms, cycle_beats)`: the output position (ms) of every hit,
/// with the pattern tiled from 0 over `total_ms`. `slot = beat_period * cycle_beats / n`, and the number of
/// slots is `floor(total_ms / slot)`, as Python's `int(total_ms // slot_ms)`.
pub fn grid_slots(beat_period: f64, pattern: &[u8], total_ms: f64, cycle_beats: f64) -> Vec<f64> {
    if pattern.is_empty() || beat_period <= 0.0 || total_ms <= 0.0 {
        return Vec::new();
    }
    let cycle_beats = if cycle_beats <= 0.0 { 1.0 } else { cycle_beats };
    let n = pattern.len();
    let slot_ms = beat_period * cycle_beats / n as f64;
    if slot_ms <= 0.0 {
        return Vec::new();
    }
    let num_slots = (total_ms / slot_ms).floor() as usize;
    (0..num_slots)
        .filter(|i| pattern[i % n] != 0)
        .map(|i| i as f64 * slot_ms)
        .collect()
}

/// As `grid_slots`, but every slot that starts before `total_ms` counts (`ceil`, not `floor`): the
/// script language's placement (`pat`, `euclid`). `grid_slots` keeps the Python program's `floor`, which
/// drops a final hit when `total_ms` is not a whole number of slots (the q plans check the Python grain log).
pub fn grid_slots_started_before_end(
    beat_period: f64,
    pattern: &[u8],
    total_ms: f64,
    cycle_beats: f64,
) -> Vec<f64> {
    grid_hit_slots_started_before_end(beat_period, pattern, total_ms, cycle_beats)
        .into_iter()
        .map(|(_, t)| t)
        .collect()
}

/// Time (ms) of slot `index` on a grid of `slots` equal slots spanning `cycle_ms`.
///
/// Computed as `(index / slots) * cycle_ms`, not `index * (cycle_ms / slots)`. An exact integer
/// number of beats then stays on the beat's own multiplication (`k * beat_ms`) and a .5-ms tie
/// rounds the same way `grid` and `pat` do: on a 604.3 ms beat the 5th beat is `5 * 604.3 =
/// 3021.5 -> 3022`, while `60 * (604.3 / 12)` was `3021.4999999999995 -> 3021`.
pub fn slot_time_ms(cycle_ms: f64, slots: f64, index: f64) -> f64 {
    (index / slots) * cycle_ms
}

/// Time (ms) of slot `index` on a grid of `slots` equal slots spanning `cycle_beats` beats at
/// `beat_ms`: `(index * cycle_beats / slots) * beat_ms`.
///
/// Computed in the beat domain first so a slot on a whole beat is `k * beat_ms` exactly, the
/// product `grid 1` uses. `(index / slots) * (cycle_beats * beat_ms)` still lost that on a
/// cycle whose slot count does not divide the beat count (a 12-slot pattern over `cyc 3` at
/// beat 25 was `(100 / 12) * (3 * 604.3) = 15107.5 -> 15108` while `25 * 604.3` is
/// `15107.499999999998 -> 15107`).
pub fn slot_time_beats_ms(beat_ms: f64, cycle_beats: f64, slots: f64, index: f64) -> f64 {
    ((index * cycle_beats) / slots) * beat_ms
}

/// Number of slots whose start is before `total_ms`, with a relative epsilon so a slot that lands
/// exactly on the source end (rounded a hair above an integer) stays out. An absolute 1e-9 erased
/// the one slot at 0 when the slot was much longer than the source (`pat x cyc 1e290`).
pub(crate) fn slots_started_before_end(total_ms: f64, slot_ms: f64) -> f64 {
    if !(total_ms.is_finite() && total_ms > 0.0) || !(slot_ms.is_finite() && slot_ms > 0.0) {
        return 0.0;
    }
    let slots = total_ms / slot_ms;
    if !slots.is_finite() {
        return slots;
    }
    (slots * (1.0 - 1e-9)).ceil()
}

/// As [`grid_slots_started_before_end`], keeping each hit's slot index in the unrounded grid: callers
/// that key something (an accent map) by slot index cannot recover it from the rounded millisecond
/// once the slot is shorter than a millisecond or rounds across a boundary.
pub fn grid_hit_slots_started_before_end(
    beat_period: f64,
    pattern: &[u8],
    total_ms: f64,
    cycle_beats: f64,
) -> Vec<(usize, f64)> {
    if pattern.is_empty() || beat_period <= 0.0 || total_ms <= 0.0 {
        return Vec::new();
    }
    let cycle_beats = if cycle_beats <= 0.0 { 1.0 } else { cycle_beats };
    let n = pattern.len();
    let cycle_ms = beat_period * cycle_beats;
    let slot_ms = cycle_ms / n as f64;
    if !(slot_ms.is_finite() && slot_ms > 0.0) {
        return Vec::new();
    }
    let num_slots = slots_started_before_end(total_ms, slot_ms) as usize;
    (0..num_slots)
        .filter(|i| pattern[i % n] != 0)
        .map(|i| {
            (
                i,
                slot_time_beats_ms(beat_period, cycle_beats, n as f64, i as f64),
            )
        })
        .collect()
}

/// Slot indices in `0..num_slots` that the pattern leaves as rests: the gap-fill slots of
/// `quantized_mixer.mix`, in ascending order.
pub fn rest_slots(pattern: &[u8], num_slots: usize) -> Vec<usize> {
    if pattern.is_empty() {
        return Vec::new();
    }
    let n = pattern.len();
    (0..num_slots).filter(|i| pattern[i % n] == 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python reference: `automixer.iterators.grid.euclidean(k, n)` for 1 <= n <= 12 and 0 <= k <= n + 1,
    // printed as k, n, pattern bits. Generated from the Python tree at 81f8080; the Python is the source.
    #[rustfmt::skip]
    const PY_EUCLID: &[(i64, i64, &str)] = &[
    (0, 1, "0"),
    (1, 1, "1"),
    (2, 1, "1"),
    (0, 2, "00"),
    (1, 2, "10"),
    (2, 2, "11"),
    (3, 2, "11"),
    (0, 3, "000"),
    (1, 3, "100"),
    (2, 3, "110"),
    (3, 3, "111"),
    (4, 3, "111"),
    (0, 4, "0000"),
    (1, 4, "1000"),
    (2, 4, "1010"),
    (3, 4, "1110"),
    (4, 4, "1111"),
    (5, 4, "1111"),
    (0, 5, "00000"),
    (1, 5, "10000"),
    (2, 5, "10100"),
    (3, 5, "10101"),
    (4, 5, "11110"),
    (5, 5, "11111"),
    (6, 5, "11111"),
    (0, 6, "000000"),
    (1, 6, "100000"),
    (2, 6, "100100"),
    (3, 6, "101010"),
    (4, 6, "101101"),
    (5, 6, "111110"),
    (6, 6, "111111"),
    (7, 6, "111111"),
    (0, 7, "0000000"),
    (1, 7, "1000000"),
    (2, 7, "1001000"),
    (3, 7, "1010100"),
    (4, 7, "1010101"),
    (5, 7, "1011011"),
    (6, 7, "1111110"),
    (7, 7, "1111111"),
    (8, 7, "1111111"),
    (0, 8, "00000000"),
    (1, 8, "10000000"),
    (2, 8, "10001000"),
    (3, 8, "10010010"),
    (4, 8, "10101010"),
    (5, 8, "10110110"),
    (6, 8, "10111011"),
    (7, 8, "11111110"),
    (8, 8, "11111111"),
    (9, 8, "11111111"),
    (0, 9, "000000000"),
    (1, 9, "100000000"),
    (2, 9, "100010000"),
    (3, 9, "100100100"),
    (4, 9, "101010100"),
    (5, 9, "101010101"),
    (6, 9, "101101101"),
    (7, 9, "101110111"),
    (8, 9, "111111110"),
    (9, 9, "111111111"),
    (10, 9, "111111111"),
    (0, 10, "0000000000"),
    (1, 10, "1000000000"),
    (2, 10, "1000010000"),
    (3, 10, "1001001000"),
    (4, 10, "1001010010"),
    (5, 10, "1010101010"),
    (6, 10, "1011010110"),
    (7, 10, "1011011011"),
    (8, 10, "1011110111"),
    (9, 10, "1111111110"),
    (10, 10, "1111111111"),
    (11, 10, "1111111111"),
    (0, 11, "00000000000"),
    (1, 11, "10000000000"),
    (2, 11, "10000100000"),
    (3, 11, "10001000100"),
    (4, 11, "10010010010"),
    (5, 11, "10101010100"),
    (6, 11, "10101010101"),
    (7, 11, "10110110110"),
    (8, 11, "10111011101"),
    (9, 11, "10111101111"),
    (10, 11, "11111111110"),
    (11, 11, "11111111111"),
    (12, 11, "11111111111"),
    (0, 12, "000000000000"),
    (1, 12, "100000000000"),
    (2, 12, "100000100000"),
    (3, 12, "100010001000"),
    (4, 12, "100100100100"),
    (5, 12, "100101001010"),
    (6, 12, "101010101010"),
    (7, 12, "101101011010"),
    (8, 12, "101101101101"),
    (9, 12, "101110111011"),
    (10, 12, "101111101111"),
    (11, 12, "111111111110"),
    (12, 12, "111111111111"),
    (13, 12, "111111111111"),
    ];

    fn bits(p: &[u8]) -> String {
        p.iter().map(|b| if *b == 1 { '1' } else { '0' }).collect()
    }

    #[test]
    fn euclidean_matches_python_table() {
        for &(k, n, want) in PY_EUCLID {
            assert_eq!(bits(&euclidean(k, n)), want, "E({k},{n})");
        }
    }

    #[test]
    fn tresillo_and_cinquillo_are_canonical_rotations() {
        assert_eq!(bits(&euclidean(3, 8)), "10010010");
        assert_eq!(bits(&euclidean(5, 8)), "10110110");
    }

    #[test]
    fn degenerate_counts_are_clamped() {
        assert_eq!(euclidean(0, 4), vec![0, 0, 0, 0]);
        assert_eq!(euclidean(9, 4), vec![1, 1, 1, 1]);
        assert!(euclidean(3, 0).is_empty());
        assert!(euclidean(3, -2).is_empty());
    }

    #[test]
    fn grid_slots_tile_the_pattern_over_total() {
        // 500 ms beat, E(3,8): slot 62.5 ms, hits at slots 0, 3, 6 of each 8-slot bar.
        let p = euclidean(3, 8);
        let hits = grid_slots(500.0, &p, 1000.0, 1.0);
        assert_eq!(hits, vec![0.0, 187.5, 375.0, 500.0, 687.5, 875.0]);
    }

    #[test]
    fn grid_slots_respects_cycle_beats() {
        // A 16-pulse pattern spanning 4 beats of 500 ms: slot 125 ms.
        let p = vec![1u8; 16];
        let hits = grid_slots(500.0, &p, 250.0, 4.0);
        assert_eq!(hits, vec![0.0, 125.0]);
    }

    #[test]
    fn a_slot_longer_than_the_source_still_places_its_first_hit() {
        // Ratio total/slot ~ 1e-289: the old absolute 1e-9 epsilon made the count 0 and lost the
        // hit at 0 ms (`pat x cyc 1e290` placed no grains).
        let hits = grid_hit_slots_started_before_end(500.0, &[1], 8000.0, 1e290);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0], (0, 0.0));
    }

    #[test]
    fn rest_slots_are_the_zero_positions() {
        let p = euclidean(3, 8);
        // Slots 0..16: rests of E(3,8) in both bars.
        assert_eq!(rest_slots(&p, 16), vec![1, 2, 4, 5, 7, 9, 10, 12, 13, 15]);
    }

    #[test]
    fn empty_pattern_or_no_time_is_empty() {
        assert!(grid_slots(500.0, &[], 1000.0, 1.0).is_empty());
        assert!(grid_slots(0.0, &[1], 1000.0, 1.0).is_empty());
        assert!(grid_slots(500.0, &[1], 0.0, 1.0).is_empty());
        assert!(rest_slots(&[], 4).is_empty());
    }
}
