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
