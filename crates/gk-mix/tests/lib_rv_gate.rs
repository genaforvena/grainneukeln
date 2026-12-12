//! The `m lib rv` reverse gate's statistics (parity-matrix.md:110), mirroring the Python-side bounds the
//! oracle wrote in `make_lib_rv_stats_reference.py`: over many draws the reversed fraction is within 4
//! standard errors of `p`, and on a 100-slot render at `rv 0.5` five seeds pool to 40-60% reversed
//! (each seed within 4 SE). `rv 0` draws nothing. The exact draw is a Rust stream (Python's gate is an unseeded
//! `random.Random()`), so only the distribution is checked, never particular flags.

use gk_mix::lib_plan::reverse_draws;

/// Reversed fraction of `slots` draws at `p`, over one seed.
fn rate(slots: usize, p: f64, seed: u64) -> f64 {
    let draws = reverse_draws(slots, p, seed);
    assert_eq!(draws.len(), slots, "one flag per slot");
    draws.iter().filter(|&&r| r).count() as f64 / slots as f64
}

#[test]
fn the_gate_rate_is_within_four_standard_errors_of_p() {
    // N=20000 per p, as the reference bounds were written before the Python run.
    for p in [0.25, 0.5, 0.75] {
        let n = 20000;
        let got = rate(n, p, 7);
        let se = (p * (1.0 - p) / n as f64).sqrt();
        assert!(
            (got - p).abs() <= 4.0 * se,
            "p {p}: rate {got} outside 4 SE ({se})"
        );
    }
}

/// 100 grains per render (the 12 s click fixture's count), 5 seeds. Each seed is within 4 SE of 0.5 (a
/// single-seed 40-60% band is only 2 SE, so it fails by chance about one seed in five) and the pooled
/// rate is 40-60%, which is the oracle's run-2 bound applied where it is statistically meaningful.
#[test]
fn a_hundred_slot_render_reverses_about_half_at_rv_half() {
    let seeds = [0u64, 1, 2, 3, 7];
    let mut reversed = 0;
    for seed in seeds {
        let got = rate(100, 0.5, seed);
        assert!(
            (got - 0.5).abs() <= 4.0 * 0.05,
            "seed {seed}: {got} reversed, outside 4 SE of 0.5"
        );
        reversed += (got * 100.0) as usize;
    }
    let pooled = reversed as f64 / (100 * seeds.len()) as f64;
    assert!(
        (0.40..=0.60).contains(&pooled),
        "pooled {pooled} reversed over {} seeds, want 40-60%",
        seeds.len()
    );
}

#[test]
fn rv_zero_draws_nothing() {
    assert!(reverse_draws(100, 0.0, 7).is_empty());
    assert!(reverse_draws(100, -0.5, 7).is_empty());
}
