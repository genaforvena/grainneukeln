//! Beat list of the M1 pipeline (Python `_detect_beats`), shared by the amc binary and the cutter session.

use gk_audio::Audio;

/// librosa `beat_track` tightness default, as used by the Python reference.
pub const M1_TIGHTNESS: f64 = 100.0;

/// Python `_detect_beats` on decoded audio: librosa `beat_track` (default tightness) in ms, then
/// `beat_grid_floor` (fewer than 4 beats become the 500 ms grid). This is the list `autocut N` picks from.
pub fn beats_ms(source: &Audio) -> Vec<i64> {
    let rate = source.sample_rate;
    let mono = gk_onset::mono(&source.samples, source.channels);
    let env = gk_onset::beat_onset_envelope(&mono, rate);
    let (_tempo, frames) = gk_onset::beat_track(&env, rate, M1_TIGHTNESS, true);
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    // Python `len(cutter.audio)` (pydub): the length in ms rounds, it does not truncate.
    let total_ms = (1000.0 * source.frames() as f64 / f64::from(rate)).round_ties_even() as i64;
    gk_grid::grid_ms(&beats_ms, total_ms as f64)
}
