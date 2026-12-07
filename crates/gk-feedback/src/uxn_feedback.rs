//! Closed-loop Uxn feedback byte, fed by the source's rhythm density (Python
//! `automixer/uxn_stream.py` `_density_profile` and `_measure_feedback_byte`).
//!
//! Only the feedback byte's low two bits reach the ROM (`idx_c = ((tick>>6)&3) EOR (byte&3)`), so this is a
//! perturbation key, not a precision control. The profile is the source's beat positions (ms, from
//! `beats::beats_ms`, the same list Python's `cutter.beats` holds), capped to 24 evenly spaced grains, each
//! measured over a 2000 ms window as `rhythm_density` of that grain (peak-normalised, as Python's
//! `measure_grain` does per grain).

use crate::beats::beats_ms;
use gk_audio::Audio;
use gk_mix::features::{mono_peak_normalised, rhythm_density};

/// Python `_DENSITY_SAMPLE_MS`: the grain window, in ms.
pub const SAMPLE_MS: i64 = 2000;
/// Python `_MAX_PROFILE_SAMPLES`: the profile cap.
pub const MAX_PROFILE_SAMPLES: usize = 24;
/// Python `_FEEDBACK_HEADROOM`: the ceiling is the source's own peak density times this.
pub const FEEDBACK_HEADROOM: f64 = 1.25;

/// Python `_density_profile` positions: the beats that leave a whole grain inside the source, sorted and
/// unique, then `MAX_PROFILE_SAMPLES` evenly spaced of them when there are more (`int(i * step)`).
pub fn profile_positions(beats: &[i64], audio_len_ms: i64, sample_len_ms: i64) -> Vec<i64> {
    let mut pos: Vec<i64> = beats
        .iter()
        .copied()
        .filter(|&b| b >= 0 && b <= audio_len_ms - sample_len_ms)
        .collect();
    pos.sort_unstable();
    pos.dedup();
    if pos.len() > MAX_PROFILE_SAMPLES {
        let step = pos.len() as f64 / MAX_PROFILE_SAMPLES as f64;
        pos = (0..MAX_PROFILE_SAMPLES)
            .map(|i| pos[(i as f64 * step) as usize])
            .collect();
    }
    pos
}

/// The rhythm density of one grain: `[pos_ms, pos_ms + sample_len_ms)` of the source, as Python's
/// `measure_grain(audio[p:p+sample_len])["rhythm_density"]`. A grain under 128 samples measures 0.
pub fn grain_density(audio: &Audio, pos_ms: i64, sample_len_ms: i64) -> f64 {
    let ch = audio.channels.max(1) as usize;
    let sr = audio.sample_rate as i64;
    let total = audio.samples.len() / ch;
    let start = ((pos_ms * sr / 1000).max(0) as usize).min(total);
    let end = (((pos_ms + sample_len_ms) * sr / 1000).max(0) as usize).min(total);
    if end <= start {
        return 0.0;
    }
    let y = mono_peak_normalised(&audio.samples[start * ch..end * ch], audio.channels);
    if y.len() < 128 {
        return 0.0;
    }
    rhythm_density(&y, audio.sample_rate)
}

/// The per-grain densities for a source, in profile order.
pub fn density_profile(audio: &Audio, beats: &[i64]) -> Vec<f64> {
    let ch = audio.channels.max(1) as usize;
    let len_ms = (audio.samples.len() / ch) as i64 * 1000 / audio.sample_rate.max(1) as i64;
    profile_positions(beats, len_ms, SAMPLE_MS)
        .iter()
        .map(|&p| grain_density(audio, p, SAMPLE_MS))
        .collect()
}

/// Python `_measure_feedback_byte` for one tick: the grain at `tick % len` against the ceiling
/// `max(peak * FEEDBACK_HEADROOM, 1.0)`, scaled to 0..=255 and truncated. An empty profile gives 0.
pub fn feedback_byte(densities: &[f64], tick: i64) -> u8 {
    if densities.is_empty() {
        return 0;
    }
    let peak = densities.iter().copied().fold(0.0_f64, f64::max);
    let ceiling = (peak * FEEDBACK_HEADROOM).max(1.0);
    let idx = tick.rem_euclid(densities.len() as i64) as usize;
    let scaled = ((densities[idx] / ceiling).min(1.0) * 255.0) as i64;
    scaled.clamp(0, 255) as u8
}

/// The feedback byte of every tick of a run, measured from `audio` with its beats.
pub fn feedback_bytes(audio: &Audio, ticks: &[i64]) -> Vec<u8> {
    let densities = density_profile(audio, &beats_ms(audio));
    ticks
        .iter()
        .map(|&t| feedback_byte(&densities, t))
        .collect()
}

/// `feedback_bytes` of the source file at `path` (the TUI's loaded source; decode errors come back as text for its log).
pub fn feedback_bytes_of_file(path: &str, ticks: &[i64]) -> Result<Vec<u8>, String> {
    let audio = gk_audio::read_source(path).map_err(|e| format!("cannot decode {path}: {e:?}"))?;
    Ok(feedback_bytes(&audio, ticks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_keep_whole_grains_and_cap_evenly() {
        // 30 beats every 1000 ms in a 31 s source: grains must end by 31000 ms, so 0..=29000 all fit.
        let beats: Vec<i64> = (0..30).map(|i| i * 1000).collect();
        let pos = profile_positions(&beats, 31_000, SAMPLE_MS);
        assert_eq!(pos.len(), MAX_PROFILE_SAMPLES);
        assert_eq!(pos[0], 0);
        // step = 30/24 = 1.25: index int(i*1.25) -> 0,1,2,3,5,6,7,8,10,...
        assert_eq!(&pos[..5], &[0, 1000, 2000, 3000, 5000]);
    }

    #[test]
    fn beats_too_late_for_a_whole_grain_are_dropped() {
        let pos = profile_positions(&[0, 500, 29_000, 29_001], 31_000, SAMPLE_MS);
        assert_eq!(pos, vec![0, 500, 29_000]);
    }

    #[test]
    fn duplicate_beats_collapse() {
        assert_eq!(profile_positions(&[7, 7, 3], 10_000, SAMPLE_MS), vec![3, 7]);
    }

    #[test]
    fn feedback_scales_against_peak_with_headroom() {
        // peak 0.8 -> ceiling 1.0; tick 1 reads 0.4 -> 0.4*255 = 102.
        assert_eq!(feedback_byte(&[0.8, 0.4], 1), 102);
        // peak 4.0 -> ceiling 5.0; the peak grain is 0.8 -> 204, never 255.
        assert_eq!(feedback_byte(&[4.0], 0), 204);
    }

    #[test]
    fn a_quiet_source_uses_the_unit_floor() {
        // peak 0.1 -> ceiling max(0.125, 1.0) = 1.0; 0.1 -> 25.5 truncated to 25.
        assert_eq!(feedback_byte(&[0.1], 0), 25);
    }

    #[test]
    fn empty_profile_and_negative_tick_are_safe() {
        assert_eq!(feedback_byte(&[], 5), 0);
        assert_eq!(feedback_byte(&[0.8, 0.4], -1), 102);
    }
}
