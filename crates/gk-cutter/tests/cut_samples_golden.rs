//! Porter's check of `cut_track` against `tests/reference/cutter_cut_golden.json` (Python `_cut_track`, no adjust):
//! the sample file name, the printed `Saved` line (destination replaced by `{dest}`), the channel layout, the
//! frame count and every interleaved int16 sample. Exact equality. Oracle owns the golden; never edit it.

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
fn cut_track_matches_python_golden() {
    let g: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/reference/cutter_cut_golden.json")).unwrap(),
    )
    .unwrap();
    let fixture = read_wav(repo(g["fixture"].as_str().unwrap())).expect("fixture decodes");
    for (i, c) in g["cases"].as_array().unwrap().iter().enumerate() {
        let input = &c["input"];
        let out = &c["output"];
        let dir = std::env::temp_dir().join(format!("gk-cut-golden-{}-{i}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = input["source"].as_str().unwrap();
        let stdout = cut_track(
            &fixture,
            source,
            num(&input["begin"]),
            num(&input["length"]),
            false,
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
        // int16 -> f32 (/32768) is exact, so the reverse scale recovers the stored integer.
        let got: Vec<i16> = written
            .samples
            .iter()
            .map(|s| (s * 32768.0).round() as i16)
            .collect();
        assert_eq!(got, want, "samples for {input}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
