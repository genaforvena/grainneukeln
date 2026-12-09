//! `amc m poly` with `ss 0.9` on the stereo reference clip, against the Python golden
//! `POLY_SS_ST` in `tests/reference/mq_poly_ss_stereo_golden.json` (its i16 PCM is decoded once into
//! `tests/reference/poly_ss_stereo_python_ref.wav`, byte-for-byte the golden's payload, 22050 frames, 2 ch).
//!
//! Tolerance: `max_abs_diff <= 4` LSB against the golden, as fixed by oracle in TOLERANCES.md ("`amc m poly ... ss
//! 0.9` on a stereo clip"). Measured 2026-12-09 at the wake's HEAD: max diff 2 LSB, 96 of 44100 samples differ.
//! The open q-mode stereo gap with `ss` below 1 (parity row 53, oracle DM 839) is a different path; this poly
//! case is not it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn reference_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Interleaved i16 samples of a 16-bit PCM WAV (data chunk only).
fn pcm_samples(bytes: &[u8]) -> (u32, u16, Vec<i16>) {
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut pos = 12usize;
    let (mut rate, mut channels, mut bits) = (0u32, 0u16, 0u16);
    let mut data: &[u8] = &[];
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body = &bytes[pos + 8..(pos + 8 + size).min(bytes.len())];
        if id == b"fmt " {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            data = body;
        }
        pos += 8 + size + (size & 1);
    }
    assert_eq!(bits, 16, "the render is int16 PCM");
    let samples = data
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    (rate, channels, samples)
}

#[test]
fn poly_ss_0_9_stereo_matches_python_within_4_lsb() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let src = reference_root().join("tests/reference/cut_fixture_stereo_22050.wav");
    let reference = reference_root().join("tests/reference/poly_ss_stereo_python_ref.wav");
    let line = "amc m poly c 0,600;2500,11000 ss 0.9 seed 0";

    let dir = std::env::temp_dir().join(format!("gk-poly-ss-golden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp output dir");
    let out = Command::new(cli)
        .arg(&src)
        .arg(&dir)
        .args(line.split_whitespace())
        .output()
        .expect("the CLI runs");
    assert!(
        out.status.success(),
        "`{line}` must run: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let wav = std::fs::read_dir(&dir)
        .expect("output dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "wav"))
        .expect("a WAV is written");
    let rust = std::fs::read(&wav).expect("the WAV reads");
    let _ = std::fs::remove_dir_all(&dir);
    let py = std::fs::read(&reference).expect("the Python reference WAV is committed");

    let (rr, rc, rs) = pcm_samples(&rust);
    let (pr, pc, ps) = pcm_samples(&py);
    assert_eq!((rr, rc), (pr, pc), "rate and channels");
    assert_eq!(rs.len(), ps.len(), "sample count");
    let worst = rs
        .iter()
        .zip(&ps)
        .map(|(a, b)| (*a as i32 - *b as i32).abs())
        .max()
        .unwrap_or(0);
    assert!(
        worst <= 4,
        "max |rust - python| is {worst} LSB, tolerance 4"
    );
}
