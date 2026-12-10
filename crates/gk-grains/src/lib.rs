//! Seam 4 of the grainneukeln Rust port: where grains start, for the M1 `rw` mixer with the
//! band-pass off.
//!
//! Port of `automixer/iterators/rolling_window.py` (windows of grid entries), `automixer/utils.py`
//! `calculate_step` / `beat_interval` (the per-window emit length) and the `rw` chunk loop in
//! `automixer/mixers/default_mixer.py` (one `random.choice(window)` start per grain, grains of
//! `sample_length` laid end to end until the window emit length is reached).
//!
//! Grain starts are always entries of the grid that seam 3 produced. Windows are counted in grid
//! entries (beats), so integer subdivisions of the grid (milestones M2+) can be added later
//! without changing this layer. The random stream is CPython's MT19937 (`pyrandom`), drawn in the
//! Python order, so a seed picks the same starts and cuts as the Python program. No runtime
//! dependencies, so the crate builds for every delivery target.

pub mod pyrandom;

/// The rw plan's random stream: CPython's `random` (MT19937) seeded by `--seed`, drawn in the
/// order of `default_mixer.py`: `random.choice(window)`, then `random.uniform(0.6, 1.4)` per grain
/// when snapping.
#[derive(Debug, Clone)]
pub struct Rng(pyrandom::PyRandom);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(pyrandom::PyRandom::seed(seed))
    }

    /// `random.random()` in [0, 1) (`uniform(0.6, 1.4)` is `0.6 + 0.8 * unit()`).
    pub fn unit(&mut self) -> f64 {
        self.0.random()
    }

    /// `random.choice` over `n` items: uniform index in `0..n` (CPython `_randbelow`).
    pub fn below(&mut self, n: usize) -> usize {
        self.0.choice_index(n)
    }
}

/// Port of `rolling_window`: the windows of `grid` are runs of `max(1, len // divider)`
/// consecutive grid entries, one window per starting entry (`grid[k..k + n]`, `k` in
/// `0..=len - n`). Empty when the grid is shorter than one window.
pub fn rolling_windows(grid: &[i64], divider: usize) -> Vec<&[i64]> {
    let n = (grid.len() / divider.max(1)).max(1);
    if grid.len() < n {
        return Vec::new();
    }
    (0..=grid.len() - n).map(|k| &grid[k..k + n]).collect()
}

/// Port of `beat_interval`: the median spacing of consecutive positive gaps, rounded half to even
/// (Python `round`). 0 when fewer than two beats or no positive gap ("unknowable").
pub fn beat_interval(grid: &[i64]) -> i64 {
    if grid.len() < 2 {
        return 0;
    }
    let mut diffs: Vec<i64> = grid
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0)
        .collect();
    if diffs.is_empty() {
        return 0;
    }
    diffs.sort_unstable();
    let m = diffs.len();
    let median = if m % 2 == 1 {
        diffs[m / 2] as f64
    } else {
        (diffs[m / 2 - 1] + diffs[m / 2]) as f64 / 2.0
    };
    (round_half_even(median) as i64).max(1)
}

/// Port of `calculate_step`: the emit length of one window in ms. An empty or all-non-positive
/// grid gives 1; a single beat gives `beat / 4` (at least 1); two or more beats give
/// `beat_interval`.
pub fn calculate_step(grid: &[i64]) -> i64 {
    match grid {
        [] => 1,
        [only] if *only <= 0 => 1,
        [only] => (only / 4).max(1),
        _ => beat_interval(grid),
    }
}

/// Python `round(x)` for a finite float: halves go to the nearest even integer.
fn round_half_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// One grain of the plan: which window emitted it, where in the grid it starts (ms) and its
/// output length (ms, always `sample_length`).
#[derive(Debug, Clone, PartialEq)]
pub struct Grain {
    pub window: usize,
    pub start_ms: i64,
    pub length_ms: i64,
    /// Source cut length before the snap stretch (Python `cut_len`). Equal to `length_ms` unless
    /// the plan was built with `snap` (`plan_rw_snap`), where the cut is `sample_length * U(0.6, 1.4)`.
    pub cut_ms: i64,
    /// The exact (float) source cut length: Python `sample_length` as a float (`l /7` keeps 56.43 ms),
    /// so pydub slices `[start, start + cut_exact_ms)` and floors the end in float. Equal to `cut_ms`
    /// for snap grains (Python's snap cut is `int(...)`).
    pub cut_exact_ms: f64,
    /// Whether the grain's source slice is reversed (Python `maybe_reverse` won its draw). Always
    /// `false` unless the plan was built with a `reverse_prob` (`plan_rw_shaped`).
    pub reversed: bool,
    /// Output length (ms) after the speed stretch (Python `stretched_ms(length_ms)`): the advance of the
    /// output position this grain causes. Equal to `length_ms` at speed 1.
    pub out_ms: i64,
}

/// One row of the edit list: a grain placed at `place_ms` on the output, cut from the source at
/// `source_ms`, played reversed or not. The `rw` grain log (`--dump-grains`) is the same data with a
/// window index in place of `place_ms` and no reverse column; this is the form the q, poly and lib logs use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edit {
    pub place_ms: i64,
    pub source_ms: i64,
    pub reversed: bool,
    /// Grain length on the output (ms). 0 = not yet recorded by this plan (step 2 of L2 fills it).
    pub len_ms: i64,
    /// Slice taper percent (`slice ... env`). 0 = no taper recorded yet.
    pub env_pct: i64,
    /// Speed in thousandths (`ss`). 1000 = unchanged.
    pub speed_milli: i64,
    /// Fill grain (`fill`): gets the fill gain. false = not recorded or a base grain.
    pub fill: bool,
    /// Pattern slot the grain sits in (picks its accent). 0 = not recorded.
    pub slot: usize,
    /// Shaped grain (taper and envelope applied). false = bare slice, as Python returns for short sources.
    pub shaped: bool,
    /// Source cut length before the snap stretch (`m q` snap). 0 = not recorded; the grain is then `len_ms` long.
    pub cut_ms: i64,
    /// Polyrhythm stream the grain belongs to (its own canvas before the fold). 0 = single stream.
    pub stream: usize,
    /// The stream's own band (`pr ratio:low-high`). `None` = the mix's bands.
    pub band: Option<(f64, f64)>,
}

/// The edit list of an `rw` plan: each grain is placed where the previous grains end on the output
/// (cumulative `out_ms`, the same running position as `Plan::output_ms`). Grains after a `target_ms`
/// cut are still listed; the cut only truncates the output.
pub fn edit_list(plan: &Plan) -> Vec<Edit> {
    let mut at = 0i64;
    plan.grains
        .iter()
        .map(|g| {
            let e = Edit {
                place_ms: at,
                source_ms: g.start_ms,
                reversed: g.reversed,
                len_ms: 0,
                env_pct: 0,
                speed_milli: 1000,
                fill: false,
                slot: 0,
                shaped: false,
                cut_ms: 0,
                stream: 0,
                band: None,
            };
            at += g.out_ms;
            e
        })
        .collect()
}

/// The grain plan of one `rw` render. `output_ms` is the length after the optional `target_ms`
/// cut (Python `mixed[:target_ms]`).
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub grains: Vec<Grain>,
    pub output_ms: i64,
    /// The `target_ms` cut when one was given (Python `mixed[:target_ms]`); `None` keeps the whole mix.
    pub target_ms: Option<i64>,
}

/// Number of grains one window emits: `int(step)` ms are covered by grains of `length_ms`, at least
/// one grain (the Python loop always appends the first grain, then adds while `total < int(step)`).
pub fn grains_per_window(step_ms: i64, length_ms: i64) -> usize {
    if step_ms <= length_ms {
        1
    } else {
        ((step_ms + length_ms - 1) / length_ms) as usize
    }
}

/// Port of the `rw` render loop without effects (M1: band-pass off, speed 1, no envelope, no
/// reverse, one bypass channel). Every window in turn emits grains, each starting on a
/// randomly chosen entry of that window, until the output reaches `target_ms` (when `> 0`).
/// Returns an empty plan for an empty grid or a non-positive `sample_length_ms`.
pub fn plan_rw(
    grid: &[i64],
    divider: usize,
    sample_length_ms: f64,
    seed: u64,
    target_ms: Option<i64>,
) -> Plan {
    plan_rw_speed(grid, divider, sample_length_ms, seed, target_ms, &|ms| ms)
}

/// `plan_rw` with the per-grain speed `ss`. `stretched_ms(length)` is the length one grain of
/// `length` ms takes after its stretch (Python: the chunk's `len()` after `change_audioseg_tempo`).
/// A window keeps adding grains while its output is below the step (Python
/// `while chunk_total < int(chunk_length_in_window)`), so a faster grain means more grains per window.
pub fn plan_rw_speed(
    grid: &[i64],
    divider: usize,
    sample_length_ms: f64,
    seed: u64,
    target_ms: Option<i64>,
    stretched_ms: &dyn Fn(i64) -> i64,
) -> Plan {
    plan_rw_core(
        grid,
        divider,
        sample_length_ms,
        seed,
        target_ms,
        stretched_ms,
        false,
        0.0,
    )
}

/// `rw` with snap (Python `_create_chunk` with `snap`): each grain cuts `int(sample_length * U(0.6, 1.4))`
/// ms (at least 1 ms) from its start, then is stretched to exactly `sample_length` ms, so every grain
/// lands at its slot length and the window loop counts grains as in `plan_rw`. Speed 1 (no `ss`).
pub fn plan_rw_snap(
    grid: &[i64],
    divider: usize,
    sample_length_ms: f64,
    seed: u64,
    target_ms: Option<i64>,
) -> Plan {
    plan_rw_core(
        grid,
        divider,
        sample_length_ms,
        seed,
        target_ms,
        &|ms| ms,
        true,
        0.0,
    )
}

/// `rw` plan with the reverse chance `reverse_prob` (`amc rv`) and optional snap. Per grain, Python
/// draws `random.choice(window)`, then `random.uniform(0.6, 1.4)` when snapping, then
/// `maybe_reverse`'s `random.random()` when `reverse_prob > 0` (no draw at 0). The one case the
/// plan cannot see is an empty source slice, where Python skips the draw; grain starts are grid
/// entries inside the source, so that does not happen here. `stretched_ms` is the per-grain `ss` of
/// `plan_rw_speed` (the identity at speed 1).
#[allow(clippy::too_many_arguments)]
pub fn plan_rw_shaped(
    grid: &[i64],
    divider: usize,
    sample_length_ms: f64,
    seed: u64,
    target_ms: Option<i64>,
    snap: bool,
    reverse_prob: f64,
    stretched_ms: &dyn Fn(i64) -> i64,
) -> Plan {
    plan_rw_core(
        grid,
        divider,
        sample_length_ms,
        seed,
        target_ms,
        stretched_ms,
        snap,
        reverse_prob,
    )
}

/// `rw` plan for several channels (Python `_create_chunk` with a `c` band list, no snap, no speed). Each
/// grain draws `random.choice(window)` once PER CHANNEL, in channel order, so the RNG stream is the one
/// the Python mixer consumes. Returns one row of start positions (ms) per grain, one entry per channel,
/// with the same window loop, grain count and `target_ms` cut as `plan_rw`. Every grain is `sample_length`
/// ms long. Reverse and snap draws are not part of this plan.
pub fn plan_rw_channels(
    grid: &[i64],
    divider: usize,
    sample_length_ms: i64,
    seed: u64,
    target_ms: Option<i64>,
    channels: usize,
) -> Vec<Vec<i64>> {
    let mut grains: Vec<Vec<i64>> = Vec::new();
    if sample_length_ms <= 0 || channels == 0 {
        return grains;
    }
    let windows = rolling_windows(grid, divider);
    let step = calculate_step(grid);
    let target = target_ms.filter(|t| *t > 0);
    let mut emitted = 0i64;
    let mut rng = Rng::new(seed);
    for window in windows.iter() {
        let mut filled = 0i64;
        loop {
            let row: Vec<i64> = (0..channels)
                .map(|_| window[rng.below(window.len())])
                .collect();
            grains.push(row);
            filled += sample_length_ms;
            emitted += sample_length_ms;
            if filled >= step {
                break;
            }
        }
        if let Some(t) = target {
            if emitted >= t {
                break;
            }
        }
    }
    grains
}

#[allow(clippy::too_many_arguments)]
fn plan_rw_core(
    grid: &[i64],
    divider: usize,
    sample_length_ms: f64,
    seed: u64,
    target_ms: Option<i64>,
    stretched_ms: &dyn Fn(i64) -> i64,
    snap: bool,
    reverse_prob: f64,
) -> Plan {
    let mut plan = Plan {
        grains: Vec::new(),
        output_ms: 0,
        target_ms: None,
    };
    if sample_length_ms.is_nan() || sample_length_ms <= 0.0 {
        return plan;
    }
    // Python `int(sample_length)`: the slot length. The float keeps the exact source cut end.
    let slot_ms = sample_length_ms.floor() as i64;
    let windows = rolling_windows(grid, divider);
    let step = calculate_step(grid);
    let target = target_ms.filter(|t| *t > 0);
    plan.target_ms = target;
    let mut rng = Rng::new(seed);
    for (w, window) in windows.iter().enumerate() {
        let mut filled = 0i64;
        loop {
            let start_ms = window[rng.below(window.len())];
            let (cut_ms, cut_exact_ms, length_ms) = if snap {
                // Python: cut_len = max(1, int(sample_length * random.uniform(0.6, 1.4))).
                let u = rng.unit();
                let cut = (sample_length_ms * (0.6 + 0.8 * u)) as i64;
                let cut = cut.max(1);
                (cut, cut as f64, slot_ms)
            } else {
                (slot_ms, sample_length_ms, slot_ms)
            };
            let reversed = reverse_prob > 0.0 && rng.unit() < reverse_prob;
            let out = stretched_ms(length_ms);
            plan.grains.push(Grain {
                window: w,
                start_ms,
                length_ms,
                cut_ms,
                cut_exact_ms,
                reversed,
                out_ms: out,
            });
            plan.output_ms += out;
            filled += out;
            // A grain that stretches to nothing would never fill the window: stop after it.
            if filled >= step || out <= 0 {
                break;
            }
        }
        if let Some(t) = target {
            if plan.output_ms >= t {
                plan.output_ms = t;
                break;
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_list_places_grains_cumulatively() {
        // Speed 2 halves each grain's output: place advances by out_ms, and the last grain ends at output_ms.
        let g: Vec<i64> = (0..40).map(|k| k * 400).collect();
        let half = |l: i64| l / 2;
        let plan = plan_rw_speed(&g, 2, 120.0, 5, None, &half);
        let edits = edit_list(&plan);
        assert_eq!(edits.len(), plan.grains.len());
        assert_eq!(edits[0].place_ms, 0);
        let mut at = 0;
        for (e, grain) in edits.iter().zip(&plan.grains) {
            assert_eq!(e.place_ms, at);
            assert_eq!(e.source_ms, grain.start_ms);
            assert_eq!(e.reversed, grain.reversed);
            at += grain.out_ms;
        }
        assert_eq!(at, plan.output_ms);
    }

    #[test]
    fn snap_cuts_are_in_range_and_slots_are_exact() {
        // Python snap: cut = int(L * U(0.6, 1.4)), so 120 ms gives 72..=167 ms cuts; the slot is L.
        let g: Vec<i64> = (0..40).map(|k| k * 400).collect();
        let snap = plan_rw_snap(&g, 2, 120.0, 5, None);
        assert!(!snap.grains.is_empty());
        for grain in &snap.grains {
            assert_eq!(grain.length_ms, 120);
            assert!((72..=167).contains(&grain.cut_ms), "cut {}", grain.cut_ms);
        }
        // Every grain outputs one slot, so the grain count per window equals the plain plan's.
        let plain = plan_rw(&g, 2, 120.0, 5, None);
        assert_eq!(snap.grains.len(), plain.grains.len());
        assert_eq!(snap.output_ms, plain.output_ms);
    }

    #[test]
    fn channel_plan_with_one_channel_draws_like_plan_rw() {
        // One channel draws one start per grain, the same stream as `plan_rw` with no reverse or snap.
        let g: Vec<i64> = (0..40).map(|k| k * 300).collect();
        let rows = plan_rw_channels(&g, 2, 120, 7, None, 1);
        let plain = plan_rw(&g, 2, 120.0, 7, None);
        let starts: Vec<i64> = rows.iter().map(|r| r[0]).collect();
        let want: Vec<i64> = plain.grains.iter().map(|x| x.start_ms).collect();
        assert_eq!(starts, want);
        // Two channels draw two starts per grain, in channel order.
        let two = plan_rw_channels(&g, 2, 120, 7, None, 2);
        assert_eq!(two.len(), rows.len());
        assert!(two.iter().all(|r| r.len() == 2));
    }

    #[test]
    fn plain_grains_cut_their_slot() {
        let g: Vec<i64> = (0..10).map(|k| k * 500).collect();
        for grain in &plan_rw(&g, 2, 120.0, 1, None).grains {
            assert_eq!(grain.cut_ms, grain.length_ms);
        }
    }

    #[test]
    fn windows_follow_rolling_window() {
        let g = [0, 500, 1000, 1500];
        assert_eq!(rolling_windows(&g, 2), vec![&g[0..2], &g[1..3], &g[2..4]]);
        // A divider above the grid length clamps to one entry per window.
        assert_eq!(rolling_windows(&g, 8).len(), 4);
        // One window of the whole grid when the divider is 1.
        assert_eq!(rolling_windows(&g, 1), vec![&g[..]]);
        assert!(rolling_windows(&[], 4).is_empty());
    }

    #[test]
    fn step_and_interval_match_python() {
        assert_eq!(calculate_step(&[]), 1);
        assert_eq!(calculate_step(&[400]), 100);
        assert_eq!(calculate_step(&[0, 400, 800]), 400);
        // Median of gaps [2, 3] is 2.5, which Python rounds to 2 (half to even).
        assert_eq!(beat_interval(&[0, 2, 5]), 2);
        // Median of gaps [3, 4] is 3.5, which rounds to 4.
        assert_eq!(beat_interval(&[0, 3, 7]), 4);
        // Positions with no positive gap are unknowable.
        assert_eq!(beat_interval(&[5, 5]), 0);
        assert_eq!(beat_interval(&[7]), 0);
    }

    #[test]
    fn faster_grains_fill_each_window_with_more_grains() {
        // Step 400 ms, grains of 100 ms: 4 per window (unity). Stretched to 50 ms: 8 per window.
        let g = [0, 400, 800];
        let unity = plan_rw_speed(&g, 2, 100.0, 1, None, &|ms| ms);
        let fast = plan_rw_speed(&g, 2, 100.0, 1, None, &|ms| ms / 2);
        // Three windows here (window size 3 / 2 = 1).
        assert_eq!(unity.grains.len(), 12);
        assert_eq!(fast.grains.len(), 24);
        assert_eq!(fast.output_ms, 1200);
        assert_eq!(plan_rw(&g, 2, 100.0, 1, None), unity);
    }

    #[test]
    fn grains_per_window_covers_step() {
        assert_eq!(grains_per_window(400, 120), 4);
        assert_eq!(grains_per_window(120, 120), 1);
        assert_eq!(grains_per_window(100, 120), 1);
        assert_eq!(grains_per_window(0, 120), 1);
    }

    #[test]
    fn grain_starts_are_grid_entries() {
        let g = [0, 500, 1000, 1500, 2000, 2500];
        let plan = plan_rw(&g, 2, 120.0, 7, None);
        assert!(!plan.grains.is_empty());
        for grain in &plan.grains {
            assert!(g.contains(&grain.start_ms), "{grain:?} is off the grid");
        }
    }

    #[test]
    fn plan_is_deterministic_per_seed() {
        let g = [0, 500, 1000, 1500];
        assert_eq!(
            plan_rw(&g, 2, 120.0, 3, None),
            plan_rw(&g, 2, 120.0, 3, None)
        );
    }

    #[test]
    fn plan_stops_at_target_and_truncates() {
        let g = [0, 500, 1000, 1500];
        // Divider 2: three windows, each emitting ceil(500 / 120) = 5 grains of 120 ms.
        let full = plan_rw(&g, 2, 120.0, 1, None);
        assert_eq!(full.output_ms, 3 * 5 * 120);
        // 600 ms after window 0 is short of 700, so window 1 runs and the output is cut to 700.
        let cut = plan_rw(&g, 2, 120.0, 1, Some(700));
        assert_eq!(cut.output_ms, 700);
        assert_eq!(cut.grains.len(), 10);
        assert!(cut.grains.iter().all(|x| x.window < 2));
    }

    #[test]
    fn empty_grid_or_zero_length_is_empty() {
        assert_eq!(plan_rw(&[], 4, 120.0, 1, None).grains.len(), 0);
        assert_eq!(plan_rw(&[0, 500], 1, 0.0, 1, None).output_ms, 0);
    }
}
