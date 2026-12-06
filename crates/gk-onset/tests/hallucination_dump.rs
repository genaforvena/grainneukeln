//! Rhythm-hallucination dump (seam 2, `tests/reference/TOLERANCES.md` "Rhythm hallucination").
//!
//! Ignored by default: it reads every fixture in `tests/reference/hallucination/` through
//! `beat_track` (librosa defaults, median envelope) and `beat_grid_floor`, and writes one TSV row
//! per fixture to the path in `GK_HALLU_OUT`. The comparison against `hallucination_golden.json`
//! is done by the oracle's gate script; run with
//! `GK_HALLU_OUT=/tmp/hallu.tsv cargo test -p gk-onset --test hallucination_dump -- --ignored`.

use gk_grid::beat_grid_floor;
use gk_onset::{beat_onset_envelope, beat_times_s, beat_track, TIGHTNESS};
use std::fmt::Write as _;

#[test]
#[ignore]
fn dump_fixtures() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/hallucination"
    );
    let out_path = std::env::var("GK_HALLU_OUT").expect("GK_HALLU_OUT");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("fixtures dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".wav"))
        .collect();
    names.sort();
    let mut tsv = String::from("name\ttempo\tbeat_count\tbeat_times_s\tfloor_ms\n");
    for name in names {
        let audio = gk_audio::read_wav(format!("{dir}/{name}")).expect("wav");
        let mono = gk_onset::mono(&audio.samples, audio.channels);
        let env = beat_onset_envelope(&mono, audio.sample_rate);
        let (tempo, frames) = beat_track(&env, audio.sample_rate, TIGHTNESS, true);
        let times = beat_times_s(&frames, audio.sample_rate);
        // Golden: dur_ms = int(round(len * 1000 / SR)); beat_ms are float seconds * 1000, truncated by int().
        let duration_ms =
            (mono.len() as f64 * 1000.0 / f64::from(audio.sample_rate)).round_ties_even();
        let beats_ms: Vec<i64> = times.iter().map(|t| (t * 1000.0) as i64).collect();
        let floor = beat_grid_floor(&beats_ms, duration_ms, 500, 4);
        let joined = |v: &[String]| v.join(",");
        let t: Vec<String> = times.iter().map(|v| format!("{v:.6}")).collect();
        let f: Vec<String> = floor.iter().map(|v| v.to_string()).collect();
        writeln!(
            tsv,
            "{name}\t{tempo:.6}\t{}\t{}\t{}",
            times.len(),
            joined(&t),
            joined(&f)
        )
        .unwrap();
    }
    std::fs::write(out_path, tsv).expect("write tsv");
}
