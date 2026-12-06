//! Seam 1 (audio I/O) oracle: decode each reference WAV with gk-audio and compare the
//! float32 samples with the soundfile golden (bit-identical: sha256 of little-endian f32 bytes).
//!
//! Verdicts per file: GREEN (match), RED (mismatch), UNKNOWN (missing or unreadable golden/input).
//! Exit: 0 all GREEN, 2 any RED, 3 any UNKNOWN (the duty convention: other codes are UNKNOWN).
//!
//! Usage: oracle-audio-io <reference-dir>   (defaults to tests/reference relative to the repo)

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sha2::{Digest, Sha256};

#[derive(PartialEq)]
enum Verdict {
    Green,
    Red,
    Unknown,
}

fn sha256_f32_le(samples: &[f32]) -> String {
    let mut h = Sha256::new();
    for s in samples {
        h.update(s.to_le_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn check(dir: &Path, file: &str, count: usize, want: &str) -> (Verdict, String) {
    let path = dir.join(file);
    let audio = match gk_audio::read_wav(&path) {
        Ok(a) => a,
        Err(e) => return (Verdict::Unknown, format!("decode failed: {e}")),
    };
    let got_count = audio.samples.len();
    let got = sha256_f32_le(&audio.samples);
    if got_count != count {
        return (Verdict::Red, format!("count {got_count} != golden {count}"));
    }
    if got != want {
        return (Verdict::Red, format!("sha256 {got} != golden {want}"));
    }
    (Verdict::Green, format!("{got_count} samples bit-identical"))
}

fn default_dir() -> PathBuf {
    // tests/reference/rust-oracle -> tests/reference
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn main() -> ExitCode {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(default_dir);
    let tsv = match std::fs::read_to_string(dir.join("audio_io_golden.tsv")) {
        Ok(t) => t,
        Err(e) => {
            println!("UNKNOWN golden: {e}");
            return ExitCode::from(3);
        }
    };
    let mut worst = Verdict::Green;
    for line in tsv.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 3 {
            println!("UNKNOWN malformed golden row: {line}");
            worst = Verdict::Unknown;
            continue;
        }
        let Ok(count) = cols[1].parse::<usize>() else {
            println!("UNKNOWN bad count in golden row: {line}");
            worst = Verdict::Unknown;
            continue;
        };
        let (v, msg) = check(&dir, cols[0], count, cols[2]);
        let tag = match v {
            Verdict::Green => "GREEN",
            Verdict::Red => "RED",
            Verdict::Unknown => "UNKNOWN",
        };
        println!("{tag} {} {msg}", cols[0]);
        if v == Verdict::Red && worst != Verdict::Unknown {
            worst = Verdict::Red;
        } else if v == Verdict::Unknown {
            worst = Verdict::Unknown;
        }
    }
    match worst {
        Verdict::Green => ExitCode::from(0),
        Verdict::Red => ExitCode::from(2),
        Verdict::Unknown => ExitCode::from(3),
    }
}
