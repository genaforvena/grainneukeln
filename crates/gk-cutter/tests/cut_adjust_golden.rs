//! Oracle comparison: `cut_track` with the `-a` adjust flag against `tests/reference/cutter_cut_adjust_golden.json`
//! (Python `SampleCutter._cut_track(begin, length, adjust_cut_position=True)`, generator
//! `tests/reference/make_cutter_cut_adjust_reference.py`). Exact equality on stdout (including the
//! `Adjusted cut position` line), channels, rate, frames and every int16 sample. Owned by oracle; never edit the golden.

use gk_audio::read_wav;
use gk_cutter::{cut_track, Num};
use serde_json::Value;
use std::path::PathBuf;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn num(v: &Value) -> Num {
    if v.is_f64() {
        Num::Float(v.as_f64().unwrap())
    } else {
        Num::Int(v.as_i64().unwrap())
    }
}

#[test]
fn cut_track_adjust_matches_python_golden() {
    let g: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/reference/cutter_cut_adjust_golden.json")).unwrap(),
    )
    .unwrap();
    let fixtures = &g["fixtures"];
    let fixture_for = |source: &str| -> String {
        let key = if source.starts_with("spikes") {
            "spikes"
        } else {
            "fixture"
        };
        fixtures[key].as_str().unwrap().to_string()
    };
    let cases = g["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 12);
    for (i, c) in cases.iter().enumerate() {
        let input = &c["input"];
        let out = &c["output"];
        assert!(input["adjust"].as_bool().unwrap());
        let fixture = read_wav(repo(&fixture_for(input["source"].as_str().unwrap())))
            .expect("fixture decodes");
        let dir = std::env::temp_dir().join(format!("gk-cut-adjust-{}-{i}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stdout = cut_track(
            &fixture,
            input["source"].as_str().unwrap(),
            num(&input["begin"]),
            num(&input["length"]),
            true,
            &dir,
        )
        .expect("cut");
        let want_stdout = out["stdout"]
            .as_str()
            .unwrap()
            .replace("{dest}", &dir.display().to_string());
        assert_eq!(stdout, want_stdout, "stdout for {input}");

        let name = out["filename"].as_str().unwrap();
        let written = read_wav(dir.join(name)).expect("written wav decodes");
        assert_eq!(
            written.channels as i64,
            out["channels"].as_i64().unwrap(),
            "channels for {input}"
        );
        assert_eq!(
            written.sample_rate as i64,
            out["sample_rate"].as_i64().unwrap(),
            "rate for {input}"
        );
        assert_eq!(
            written.frames() as i64,
            out["frames"].as_i64().unwrap(),
            "frames for {input}"
        );
        let want: Vec<i16> = out["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap() as i16)
            .collect();
        let got: Vec<i16> = written
            .samples
            .iter()
            .map(|s| (s * 32768.0).round() as i16)
            .collect();
        assert_eq!(got, want, "samples for {input}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
