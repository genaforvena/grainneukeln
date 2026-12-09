//! `amc m q` pattern renders against the Python goldens (parity row 75): `pat <name|slots|+groups>`,
//! `cyc`, `rot`, `acc`, and `rot` without `pat`. Each golden is written by the Python reference; the
//! render is compared exactly by the PCM sha256. The golden's `full_sha256_i16le` is the raw mixer
//! output, while `normalised_full_sha256_i16le_record_only` is the file the CLI writes after
//! `normalize_loudness` (the same field `tests/reference/rust-oracle/src/bin/pattern_sha.rs` checks),
//! so that is the one compared here. Never regenerate a golden to match the Rust.

use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

/// (golden file, the `amc` line it was made from). The line is also in the golden; it is repeated here so
/// a golden rewritten for a different command fails the equality below instead of silently re-pinning.
const CASES: &[(&str, &str)] = &[
    (
        "pat_slots_render_golden.json",
        "amc m q pat x..x..x. seed 24204",
    ),
    (
        "pat_additive_render_golden.json",
        "amc m q pat +2,2,2,3 seed 24204",
    ),
    (
        "pattern_render_cyc_rot_acc_golden.json",
        "amc m q pat clave32 cyc 2 rot 1 acc -3 seed 24204",
    ),
    (
        "pattern_render_golden.json",
        "amc m q pat clave32 rot 4 seed 24204",
    ),
    (
        "pattern_render_rot9_golden.json",
        "amc m q pat clave32 rot 9 seed 24204",
    ),
    (
        "pattern_render_acc_golden.json",
        "amc m q pat clave32 rot 4 acc 0,-6,-3,-9 seed 24204",
    ),
    (
        "pattern_render_additive_golden.json",
        "amc m q pat +2,2,3 seed 24204",
    ),
    (
        "pattern_render_additive_cyc_acc_golden.json",
        "amc m q pat +2,2,3 cyc 2 acc -3 seed 24204",
    ),
    (
        "pattern_render_slot_cyc_rot_golden.json",
        "amc m q pat x..x..x. rot 2 cyc 2 seed 24204",
    ),
    (
        "rot_render_golden.json",
        "amc m q ek 3 en 8 cyc 4 rot 3 seed 24204",
    ),
];

fn reference_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn golden(name: &str) -> serde_json::Value {
    let path = reference_root().join("tests/reference").join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} is committed: {e}", path.display()));
    serde_json::from_str(&text).expect("golden is JSON")
}

/// The PCM payload of a WAV as Python's `wave` module reads it: whole frames of the data chunk.
fn pcm_i16(bytes: &[u8]) -> (u32, u64, Vec<u8>) {
    assert_eq!(&bytes[0..4], b"RIFF", "WAV starts with RIFF");
    assert_eq!(&bytes[8..12], b"WAVE", "WAV is a WAVE file");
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
    let block = channels as usize * 2;
    let frames = (data.len() / block) as u64;
    (rate, frames, data[..frames as usize * block].to_vec())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn every_pattern_render_matches_its_python_golden_exactly() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let src = reference_root().join("tests/reference/m1/m1_F1_canonical.wav");
    for (name, line) in CASES {
        let g = golden(name);
        assert_eq!(
            g["line"].as_str(),
            Some(*line),
            "{name}: the golden is this line"
        );
        let seed = g["config"]["seed"].as_u64().expect("seed");
        let dir = std::env::temp_dir().join(format!(
            "gk-pattern-golden-{}-{}-{}",
            std::process::id(),
            name,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("temp output dir");
        let out = Command::new(cli)
            .arg("--seed")
            .arg(seed.to_string())
            .arg(&src)
            .arg(&dir)
            .args(line.split_whitespace())
            .output()
            .expect("the CLI runs");
        assert!(
            out.status.success(),
            "{name}: `{line}` must run: {:?}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let wav = std::fs::read_dir(&dir)
            .expect("output dir")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "wav"))
            .unwrap_or_else(|| panic!("{name}: a WAV is written"));
        let bytes = std::fs::read(&wav).expect("the WAV reads");
        let _ = std::fs::remove_dir_all(&dir);

        let (rate, frames, pcm) = pcm_i16(&bytes);
        assert_eq!(
            rate as u64,
            g["frame_rate"].as_u64().unwrap(),
            "{name}: rate"
        );
        assert_eq!(frames, g["frames"].as_u64().unwrap(), "{name}: frames");
        assert_eq!(
            sha256_hex(&pcm),
            g["normalised_full_sha256_i16le_record_only"]
                .as_str()
                .unwrap(),
            "{name}: PCM sha256 of `{line}`"
        );
    }
}
