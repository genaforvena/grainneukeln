//! Oracle check (parity rows 38 and 46): closed-loop Uxn feedback against `tests/reference/uxn_feedback_golden.json`.
//!
//! Each clip is read from its committed WAV, then the beats, profile positions, per-grain densities and the
//! feedback byte of every golden tick are compared with the golden. Tolerances as the golden states: beats and
//! positions exact, densities within 1e-6 absolute, feedback bytes exact. The golden is written by
//! `make_uxn_feedback_reference.py`; regenerate it there, never to match a Rust result.

use gk_audio::read_wav;
use gk_cli::beats::beats_ms;
use gk_cli::uxn_feedback::{density_profile, feedback_byte, profile_positions, SAMPLE_MS};

fn ints(v: &serde_json::Value) -> Vec<i64> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|x| x.as_i64().expect("int"))
        .collect()
}

fn floats(v: &serde_json::Value) -> Vec<f64> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|x| x.as_f64().expect("number"))
        .collect()
}

#[test]
fn uxn_feedback_matches_the_python_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/uxn_feedback_golden.json"))
        .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden parses");
    assert_eq!(golden["sample_len_ms"].as_i64(), Some(SAMPLE_MS));

    let clips = golden["clips"].as_object().expect("clips");
    assert!(!clips.is_empty());
    for (name, clip) in clips {
        let wav = format!(
            "{root}/tests/reference/{}",
            clip["wav"].as_str().expect("wav")
        );
        let audio = read_wav(&wav).unwrap_or_else(|e| panic!("{name}: read {wav}: {e:?}"));

        let beats = beats_ms(&audio);
        assert_eq!(beats, ints(&clip["beats_ms"]), "{name}: beats_ms");

        let len_ms = (audio.samples.len() / audio.channels.max(1) as usize) as i64 * 1000
            / audio.sample_rate.max(1) as i64;
        assert_eq!(
            profile_positions(&beats, len_ms, SAMPLE_MS),
            ints(&clip["profile_positions_ms"]),
            "{name}: profile_positions_ms"
        );

        let densities = density_profile(&audio, &beats);
        let want_d = floats(&clip["densities"]);
        assert_eq!(densities.len(), want_d.len(), "{name}: density count");
        for (i, (got, want)) in densities.iter().zip(&want_d).enumerate() {
            assert!(
                (got - want).abs() <= 1e-6,
                "{name}: density[{i}] got {got} want {want}"
            );
        }

        let ticks = ints(&clip["ticks"]);
        let want_fb = ints(&clip["feedback"]);
        assert_eq!(ticks.len(), want_fb.len(), "{name}: tick count");
        let got_fb: Vec<i64> = ticks
            .iter()
            .map(|&t| feedback_byte(&densities, t) as i64)
            .collect();
        assert_eq!(got_fb, want_fb, "{name}: feedback bytes");
    }
}
