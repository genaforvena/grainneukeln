//! Porter's check of `adjust_cut_position` (Python `SampleCutter._adjust_cut_position`, threshold 0.05) on
//! synthetic 1000 ms stereo 22050 Hz audio with single spikes. Expected positions and printed lines were
//! read from Python `_adjust_cut_position` (venv pydub, `python3 -I`, scratch script; not a shared golden).
//! Oracle has no `-a` golden yet; this pins the rule until one lands.

use gk_audio::Audio;
use gk_cutter::{adjust_cut_position, Num};

/// Stereo, 22050 Hz, 1000 ms of zeros with int16 `spikes` at interleaved sample indices.
fn spiked(spikes: &[(usize, i16)]) -> Audio {
    let mut ints = vec![0i16; 22050 * 2];
    for &(idx, v) in spikes {
        ints[idx] = v;
    }
    Audio {
        samples: ints.iter().map(|&v| v as f32 / 32768.0).collect(),
        channels: 2,
        sample_rate: 22050,
    }
}

#[test]
fn adjust_moves_to_the_peak_when_it_is_far_from_the_middle() {
    let a = spiked(&[(4000, 20000)]);
    let (pos, line) = adjust_cut_position(&a, Num::Int(0), Num::Int(240), 0.05);
    assert_eq!(pos.py_str(), "3880");
    assert_eq!(line, "Adjusted cut position from 0 to 3880\n");
}

#[test]
fn adjust_picks_the_peak_nearest_the_middle_and_can_go_negative() {
    let a = spiked(&[(100, 20000), (300, 30000)]);
    let (pos, line) = adjust_cut_position(&a, Num::Int(0), Num::Int(240), 0.05);
    assert_eq!(pos.py_str(), "-20");
    assert_eq!(line, "Adjusted cut position from 0 to -20\n");
}

#[test]
fn adjust_keeps_position_when_peak_is_within_threshold() {
    let a = spiked(&[(130, 20000)]);
    let (pos, line) = adjust_cut_position(&a, Num::Int(0), Num::Int(240), 0.05);
    assert_eq!(pos.py_str(), "0");
    assert_eq!(line, "Cut position not adjusted\n");
}

#[test]
fn adjust_float_length_prints_float_position() {
    let a = spiked(&[(4000, 20000)]);
    let (pos, line) = adjust_cut_position(&a, Num::Int(0), Num::Float(240.0), 0.05);
    assert_eq!(pos.py_str(), "3880.0");
    assert_eq!(line, "Adjusted cut position from 0 to 3880.0\n");
}

#[test]
fn adjust_ignores_peaks_before_the_slice_start() {
    let a = spiked(&[(4000, 20000)]);
    let (pos, line) = adjust_cut_position(&a, Num::Int(100), Num::Int(240), 0.05);
    assert_eq!(pos.py_str(), "100");
    assert_eq!(line, "Cut position not adjusted\n");
}

#[test]
fn autocut_starts_match_python_autocut_without_count() {
    // Python `autocut` (no count) on the 1000 ms fixture, values from venv pydub `autocut` with `_cut_track` captured.
    use gk_cutter::autocut_starts;
    let starts = |step, len| -> Vec<String> {
        autocut_starts(1000, step, len)
            .iter()
            .map(|n| n.py_str())
            .collect()
    };
    assert_eq!(starts(Num::Int(300), Num::Int(240)), ["0", "300", "600"]);
    assert_eq!(starts(Num::Int(250), Num::Int(250)), ["0", "250", "500"]);
    assert_eq!(
        starts(Num::Int(100), Num::Float(240.0)),
        ["0", "100", "200", "300", "400", "500", "600", "700"]
    );
    assert_eq!(starts(Num::Int(1000), Num::Int(240)), ["0"]);
    assert_eq!(
        starts(Num::Int(240), Num::Int(240)),
        ["0", "240", "480", "720"]
    );
}

#[test]
fn session_cut_line_writes_and_prints_like_python() {
    use gk_audio::Audio;
    use gk_cutter::{handle_audio_line, CutterState};
    let dir = std::env::temp_dir().join(format!("gk-cut-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 1000 ms stereo 22050 Hz, one spike at interleaved index 4000 (frame 2000, left).
    let mut ints = vec![0i16; 22050 * 2];
    ints[4000] = 20000;
    let audio = Audio {
        samples: ints.iter().map(|&v| v as f32 / 32768.0).collect(),
        channels: 2,
        sample_rate: 22050,
    };
    let mut state = CutterState::new(1000, 300, 240.0);
    state.file_path = "my.song.wav".to_string();
    state.begin = Num::Int(0);
    let out = handle_audio_line(&state, &audio, &dir, "cut -a")
        .unwrap()
        .unwrap();
    let dest = dir.display();
    assert_eq!(
        out,
        format!("Adjusted cut position from 0 to 3880.0\nSaved my_3880.0_240.0.wav to {dest}\n")
    );
    assert!(dir.join("my_3880.0_240.0.wav").exists());
    let plain = handle_audio_line(&state, &audio, &dir, "cut")
        .unwrap()
        .unwrap();
    assert_eq!(plain, format!("Saved my_0_240.0.wav to {dest}\n"));
    assert!(handle_audio_line(&state, &audio, &dir, "b 100").is_none());
    let err = handle_audio_line(&state, &audio, &dir, "autocut 5").unwrap();
    assert!(err.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
