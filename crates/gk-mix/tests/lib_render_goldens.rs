//! Raw (un-levelled) library-mixer renders against the committed Python goldens
//! (`tests/reference/lib_*_golden.json`). The mono m1 goldens are raw `AutoMixerRunner.run`
//! output (no loudness levelling); the stereo golden is levelled as `_save_mix` does.

use serde_json::Value;

fn render_case(source: &str, k: usize, contrast: bool, grain_len: i64) -> Vec<f64> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let src = gk_audio::read_wav(format!("{root}/{source}")).expect("fixture decodes");
    let rate = src.sample_rate;
    let total_ms = (1000.0 * src.frames() as f64 / f64::from(rate)).round_ties_even() as i64;
    let (_tempo, frames) = {
        let mono = gk_onset::mono(&src.samples, src.channels);
        let env = gk_onset::beat_onset_envelope(&mono, rate);
        gk_onset::beat_track(&env, rate, gk_onset::TIGHTNESS, true)
    };
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    let beats_ms = gk_grid::grid_ms(&beats_ms, total_ms as f64);
    let positions = gk_mix::lib_plan::grain_positions(&beats_ms, total_ms, grain_len);
    let norm = gk_mix::lib_plan::library_features(&src, &positions, grain_len);
    let steps = ((total_ms as f64 / grain_len as f64).round_ties_even() as usize).max(1);
    let seq = gk_mix::lib_plan::lib_sequence(&norm, k, contrast, 0, steps);
    let reverses = gk_mix::lib_plan::reverse_draws(seq.len(), 0.0, 0);
    let edits = gk_mix::lib_plan::lib_edits(&positions, grain_len, &seq, &reverses);
    gk_mix::lib_plan::render_lib(&src, &edits, grain_len, 0.0, &[None], 1.0)
        .expect("render")
        .samples
        .iter()
        .map(|&v| f64::from(v))
        .collect()
}

fn check_mono(name: &str, k: usize, contrast: bool, grain_len: i64) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/{name}_golden.json"))
        .expect("golden committed");
    let g: Value = serde_json::from_str(&text).expect("golden JSON");
    let out = render_case(
        "tests/reference/m1/m1_F1_canonical.wav",
        k,
        contrast,
        grain_len,
    );
    assert_eq!(
        out.len() as i64,
        g["frames"].as_i64().unwrap(),
        "{name} frames"
    );
    let to_i16 = |v: f64| (v * 32768.0).round_ties_even() as i64;
    let want_head: Vec<i64> = g["head_i16le"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    let got_head: Vec<i64> = out
        .iter()
        .take(want_head.len())
        .map(|&v| to_i16(v))
        .collect();
    assert_eq!(got_head, want_head, "{name} head");
    let got_stride: Vec<i64> = out.iter().step_by(997).map(|&v| to_i16(v)).collect();
    let want_stride: Vec<i64> = g["stride997_i16le"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(got_stride, want_stride, "{name} stride");
    let got_tail: Vec<i64> = out[out.len() - 4096..].iter().map(|&v| to_i16(v)).collect();
    let want_tail: Vec<i64> = g["tail4096_i16le"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(got_tail, want_tail, "{name} tail");
}

#[test]
fn lib_similarity_6_raw_matches_python_golden() {
    check_mono("lib_similarity_6", 6, false, 120);
}

#[test]
fn lib_similarity_3_raw_matches_python_golden() {
    check_mono("lib_similarity_3", 3, false, 120);
}

#[test]
fn lib_similarity_6_l250_raw_matches_python_golden() {
    check_mono("lib_similarity_6_l250", 6, false, 250);
}

#[test]
fn lib_contrast_6_raw_matches_python_golden() {
    check_mono("lib_contrast_6", 6, true, 120);
}
