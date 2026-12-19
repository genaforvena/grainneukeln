//! Export loudness normalisation, ported from `cutter/sample_cut_tool.py` (`normalize_loudness`).
//!
//! Pure gain: the mix is scaled so its RMS sits at `TARGET_DBFS`, then the gain is capped so the
//! peak stays at or under `PEAK_DBFS`. Silence is returned untouched. Levels are dBFS with full scale
//! 1.0 (= int16 32768). The RMS is pydub's integer `audioop.rms` (see `rms_dbfs`). The integer-sample
//! rounding of pydub's `apply_gain` is NOT modelled: the golden checks the gain decision only.

/// Python `TARGET_DBFS` default; `normalize_loudness` reads `GRAINNEUKELN_TARGET_DBFS` over it.
pub const TARGET_DBFS: f64 = -16.0;
/// Python `PEAK_DBFS` default; `normalize_loudness` reads `GRAINNEUKELN_PEAK_DBFS` over it.
pub const PEAK_DBFS: f64 = -1.0;

/// Explicit environment override for a dBFS level: `Some` only when the variable is set to a
/// finite number. Missing, non-numeric or non-finite values keep the default.
fn env_override(name: &str) -> Option<f64> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

/// Environment override for a dBFS level: a finite number is used, anything else keeps `default`.
fn env_level(name: &str, default: f64) -> f64 {
    env_override(name).unwrap_or(default)
}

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
///
/// pydub's `apply_gain` is `audioop.mul` on int16: each sample is scaled, floored toward -inf and
/// clipped to i16 (checked against audioop: floor then clip, exact for 0.3, 0.7, 0.999, 1.5 and 2.0
/// over the whole int16 range). The samples here are quantised int16 values as f32 (`n / 32768`), so
/// the floor is reproduced on the int16 scale before the value goes back to f32.
pub fn apply_gain_db(samples: &mut [f32], gain_db: f64) {
    let factor = 10f64.powf(gain_db / 20.0);
    for s in samples.iter_mut() {
        let q = (*s as f64 * 32768.0).round().clamp(-32768.0, 32767.0);
        let v = (q * factor).floor().clamp(-32768.0, 32767.0);
        *s = (v / 32768.0) as f32;
    }
}

#[cfg(test)]
mod gain_tests {
    use super::*;

    /// Pairs read from `audioop.mul` (Python 3.12, the pydub dependency): the int16 sample and the
    /// output for the given factor. `-1000 * 1.0471… = -1047.12…` floors to -1048, while a plain cast
    /// truncates to -1047; `2 * 0.7 = 1.4` floors to 1.
    #[test]
    fn the_gain_floors_on_the_int16_scale_as_audioop_does() {
        let cases: [(i16, f64, i16); 4] = [
            (-1000, 1.0471285480508996, -1048),
            (1000, 1.0471285480508996, 1047),
            (2, 0.7, 1),
            (-2, 0.7, -2),
        ];
        for (input, factor, want) in cases {
            let mut s = vec![input as f32 / 32768.0];
            apply_gain_db(&mut s, 20.0 * factor.log10());
            let got = (s[0] as f64 * 32768.0) as i16;
            assert_eq!(got, want, "{input} at {factor}");
        }
    }
}

/// Python `normalize_loudness(seg)` with the module defaults overridable by
/// `GRAINNEUKELN_TARGET_DBFS` and `GRAINNEUKELN_PEAK_DBFS`: target RMS, peak ceiling, gain in place.
/// Silence is left as it is. Returns a note for stderr when an explicit target could not be reached
/// because the peak ceiling capped the gain (novice PROGRAM #2742); a quiet target that is not
/// capped misses only through int16 sample flooring and gets no misleading ceiling note.
pub fn normalize_loudness_with_note(samples: &mut [f32]) -> Option<String> {
    let target_override = env_override("GRAINNEUKELN_TARGET_DBFS");
    let target = target_override.unwrap_or(TARGET_DBFS);
    let peak = env_level("GRAINNEUKELN_PEAK_DBFS", PEAK_DBFS);
    let rms_before = rms_dbfs(samples);
    let gain = normalize_gain_db(samples, target, peak)?;
    apply_gain_db(samples, gain);
    let target_override = target_override?;
    // Only the peak ceiling can explain an unreached target. A quiet target that is not capped
    // still misses by a fraction of a dB because int16 `audioop.mul` floors each sample, so
    // do not blame the ceiling there (`GRAINNEUKELN_TARGET_DBFS=-80` with default peak).
    if gain >= target - rms_before {
        return None;
    }
    let achieved = rms_dbfs(samples);
    if (achieved - target).abs() <= 0.05 {
        return None;
    }
    Some(format!(
        "note: GRAINNEUKELN_TARGET_DBFS={target_override} not reached (RMS {achieved:.1} dBFS): \
         GRAINNEUKELN_PEAK_DBFS={peak} caps the peak at {peak} dBFS; \
         raise GRAINNEUKELN_PEAK_DBFS to allow more gain"
    ))
}

/// Python `normalize_loudness(seg)` with the module defaults overridable by
/// `GRAINNEUKELN_TARGET_DBFS` and `GRAINNEUKELN_PEAK_DBFS`: target RMS, peak ceiling, gain in place.
/// Silence is left as it is.
pub fn normalize_loudness(samples: &mut [f32]) {
    let _ = normalize_loudness_with_note(samples);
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
