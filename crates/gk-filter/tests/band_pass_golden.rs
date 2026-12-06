//! Seam 7 oracle compare: band_pass (pydub band_pass_filer) against the Python golden WAVs in
//! tests/reference/band_pass/ (manifest.json). Tolerances from tests/reference/TOLERANCES.md
//! "Seam 7": channels, rate and frame count exact; max abs diff 0 LSB of int16 per case.
//! sha256 is informational and not checked here.

use gk_audio::{read_wav, Audio};
use gk_filter::band_pass;
use std::path::PathBuf;

const LSB: f32 = 32768.0;

fn root(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn golden(name: &str) -> Audio {
    read_wav(root(&format!("tests/reference/band_pass/{name}.wav")))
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

/// Checks the exact fields and the zero-LSB sample tolerance; returns the max abs diff in LSB.
fn compare(case: &str, got: &Audio, want: &Audio, want_frames: usize) -> i64 {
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
        .map(|(a, b)| {
            let ia = (a * LSB).round() as i64;
            let ib = (b * LSB).round() as i64;
            (ia - ib).abs()
        })
        .max()
        .unwrap_or(0);
    println!("{case}: frames={want_frames} max_abs_diff={max} LSB");
    assert_eq!(max, 0, "{case}: max abs diff {max} LSB, tolerance is 0");
    max
}

#[test]
fn band_pass_matches_golden() {
    for (fixture, name, frames) in [
        ("mono44k", "band_mono44k_200_3000", 4410),
        ("stereo22k", "band_stereo22k_200_3000", 2205),
        ("mono44k", "band_mono44k_50_8000", 4410),
        ("stereo22k", "band_stereo22k_50_8000", 2205),
    ] {
        let (low, high) = if name.ends_with("200_3000") {
            (200.0, 3000.0)
        } else {
            (50.0, 8000.0)
        };
        let out = band_pass(&input(fixture), low, high).expect("band_pass");
        compare(name, &out, &golden(name), frames);
    }
}
