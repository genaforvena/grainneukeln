//! Export loudness normalisation, ported from `cutter/sample_cut_tool.py` (`normalize_loudness`).
//!
//! Pure gain: the mix is scaled so its RMS sits at `TARGET_DBFS`, then the gain is capped so the
//! peak stays at or under `PEAK_DBFS`. Silence is returned untouched. Levels are dBFS with full scale
//! 1.0 (= int16 32768). The RMS is pydub's integer `audioop.rms` (see `rms_dbfs`). The integer-sample
//! rounding of pydub's `apply_gain` is NOT modelled: the golden checks the gain decision only.

/// Python `TARGET_DBFS` default (env `GRAINNEUKELN_TARGET_DBFS` in the Python, not read here).
pub const TARGET_DBFS: f64 = -16.0;
/// Python `PEAK_DBFS` default (env `GRAINNEUKELN_PEAK_DBFS` in the Python, not read here).
pub const PEAK_DBFS: f64 = -1.0;

/// RMS level in dBFS over all samples (interleaved, every channel), `-inf` for silence or empty input.
///
/// Models pydub's `dBFS` on 16-bit input: `audioop.rms` is the integer floor of
/// `sqrt(mean(x^2))` over the int16 samples, not a float RMS. The samples are quantised back to
/// int16 (`s * 32768`, the inverse of the `/ 32768` used by the decoder), so a float RMS would be
/// off by up to ~0.02 dB on quiet input (oracle golden `quiet_sine_0.01`).
pub fn rms_dbfs(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return f64::NEG_INFINITY;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let q = (s as f64 * 32768.0).round().clamp(-32768.0, 32767.0);
            q * q
        })
        .sum();
    let rms = (sum_sq / samples.len() as f64).sqrt().floor();
    if rms == 0.0 {
        return f64::NEG_INFINITY;
    }
    20.0 * (rms / 32768.0).log10()
}

/// Peak level in dBFS (largest absolute sample), `-inf` for silence or empty input.
pub fn peak_dbfs(samples: &[f32]) -> f64 {
    let peak = samples
        .iter()
        .fold(0.0_f64, |m, &s| m.max((s as f64).abs()));
    20.0 * peak.log10()
}

/// Python `normalize_loudness` gain: `min(target - dBFS, peak_ceiling - max_dBFS)` in dB.
/// Returns `None` for silence or empty input, which Python returns untouched.
pub fn normalize_gain_db(samples: &[f32], target_dbfs: f64, peak_dbfs_ceiling: f64) -> Option<f64> {
    let rms = rms_dbfs(samples);
    if rms == f64::NEG_INFINITY {
        return None;
    }
    let gain = target_dbfs - rms;
    Some(gain.min(peak_dbfs_ceiling - peak_dbfs(samples)))
}

/// Apply a gain in dB to samples in place (`10^(dB/20)`, linear, no clip). Python `apply_gain`.
pub fn apply_gain_db(samples: &mut [f32], gain_db: f64) {
    let factor = 10f64.powf(gain_db / 20.0);
    for s in samples.iter_mut() {
        *s = (*s as f64 * factor) as f32;
    }
}

/// Python `normalize_loudness(seg)` with the module defaults: target RMS, peak ceiling, gain in place.
/// Silence is left as it is.
pub fn normalize_loudness(samples: &mut [f32]) {
    if let Some(gain) = normalize_gain_db(samples, TARGET_DBFS, PEAK_DBFS) {
        apply_gain_db(samples, gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_tone_is_lifted_to_target_and_stays_under_peak_ceiling() {
        let mut s: Vec<f32> = (0..4410)
            .map(|i| 0.01 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44100.0).sin())
            .collect();
        normalize_loudness(&mut s);
        assert!(
            (rms_dbfs(&s) - TARGET_DBFS).abs() < 0.05,
            "rms {}",
            rms_dbfs(&s)
        );
        assert!(peak_dbfs(&s) <= PEAK_DBFS + 0.01, "peak {}", peak_dbfs(&s));
    }

    #[test]
    fn hot_transient_peak_wins_over_target() {
        // Mostly silence with one full-scale click: the peak cap, not the RMS target, sets the gain.
        let mut s = vec![0.0_f32; 4410];
        s[100] = 1.0;
        normalize_loudness(&mut s);
        assert!(peak_dbfs(&s) <= PEAK_DBFS + 0.01);
        assert!(rms_dbfs(&s) < TARGET_DBFS);
    }

    #[test]
    fn silence_is_untouched() {
        let mut s = vec![0.0_f32; 100];
        normalize_loudness(&mut s);
        assert!(s.iter().all(|&x| x == 0.0));
        assert_eq!(normalize_gain_db(&s, TARGET_DBFS, PEAK_DBFS), None);
    }
}
