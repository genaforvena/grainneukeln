//! Seam 6 oracle compare: change_tempo and snap_to_length against the Python golden WAVs in
//! tests/reference/tempo_snap/ (manifest.json). Tolerances from tests/reference/TOLERANCES.md
//! "Seam 6": frame count, channels and rate exact; max abs diff <= 4 LSB of int16 per case.
//! The snap target is the golden millisecond target (130 / 70 ms, as `round(len_ms * f)`); the
//! expected frame count is checked independently. sha256 is informational and not checked here.

use gk_audio::{read_wav, Audio};
use gk_stretch::{change_tempo, snap_to_length};
use std::path::PathBuf;

const MAX_LSB: f64 = 4.0;
const LSB: f64 = 32768.0;

fn root(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn golden(name: &str) -> Audio {
    read_wav(root(&format!("tests/reference/tempo_snap/{name}.wav")))
        .unwrap_or_else(|e| panic!("golden {name} unreadable: {e:?}"))
}

fn input(fixture: &str) -> Audio {
    let file = match fixture {
        "mono44k" => "tests/reference/pcm16_mono_44100.wav",
        "stereo22k" => "tests/reference/pcm16_stereo_22050.wav",
        other => panic!("unknown fixture {other}"),
    };
    read_wav(root(file)).unwrap_or_else(|e| panic!("input {fixture} unreadable: {e:?}"))
}

/// Checks the exact fields and the per-case sample tolerance; returns the max abs diff in LSB.
fn compare(case: &str, got: &Audio, want: &Audio, want_frames: usize) -> f64 {
    assert_eq!(got.channels, want.channels, "{case}: channels");
    assert_eq!(got.sample_rate, want.sample_rate, "{case}: rate");
    assert_eq!(got.frames(), want_frames, "{case}: frame count");
    assert_eq!(
        want.frames(),
        want_frames,
        "{case}: golden frame count drifted from manifest"
    );
    assert_eq!(
        got.samples.len(),
        want.samples.len(),
        "{case}: sample count"
    );
    let max = got
        .samples
        .iter()
        .zip(&want.samples)
        .map(|(a, b)| ((*a as f64 - *b as f64) * LSB).abs())
        .fold(0.0_f64, f64::max);
    println!("{case}: frames={want_frames} max_abs_diff={max:.3} LSB");
    assert!(
        max <= MAX_LSB,
        "{case}: max abs diff {max:.3} LSB > {MAX_LSB}"
    );
    max
}

#[test]
fn tempo_speed_1_5_matches_golden() {
    for (fixture, name, frames) in [
        ("mono44k", "tempo_mono44k_speed1.5", 2940),
        ("stereo22k", "tempo_stereo22k_speed1.5", 1470),
    ] {
        let out = change_tempo(&input(fixture), 1.5).expect("change_tempo");
        compare(name, &out, &golden(name), frames);
    }
}

#[test]
fn snap_matches_golden() {
    for (fixture, name, ms, frames) in [
        ("mono44k", "snap_mono44k_x1.3", 130, 5733),
        ("stereo22k", "snap_stereo22k_x1.3", 130, 2866),
        ("mono44k", "snap_mono44k_x0.7", 70, 3087),
        ("stereo22k", "snap_stereo22k_x0.7", 70, 1544),
    ] {
        let out = snap_to_length(&input(fixture), ms).expect("snap_to_length");
        compare(name, &out, &golden(name), frames);
    }
}
