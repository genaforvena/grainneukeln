//! Odd source files must render, not panic: a 0-frame WAV (silence by contract) and a 1-frame WAV, under the
//! quantized and library mixers. Found by running odd inputs by hand (porter, 2026-12-09); a crash here is a
//! regression in the grid or the render, never a reason to drop the output.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Write a mono 16-bit 22050 Hz WAV with `frames` zero samples (a plain 44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn render_ok(frames: u32, amc: &[&str], tag: &str) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("odd.wav");
    write_silent_wav(&src, frames);
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("3")
        .arg(&src)
        .arg(&out_dir)
        .arg("amc")
        .args(amc)
        .output()
        .expect("the CLI runs");
    assert!(
        out.status.success(),
        "{frames}-frame source with amc {amc:?} must render: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let rendered =
        std::fs::metadata(out_dir.join("odd_rw.wav")).expect("the render writes odd_rw.wav");
    assert!(rendered.len() > 44, "the render has samples");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_source_renders_under_quantized_mixer() {
    render_ok(0, &["l", "120", "m", "q"], "q0");
}

#[test]
fn one_frame_source_renders_under_quantized_mixer() {
    render_ok(1, &["l", "120", "m", "q"], "q1");
}

#[test]
fn empty_source_renders_under_library_mixer_with_reverse() {
    render_ok(0, &["l", "120", "m", "lib", "rv", "0.5"], "lib0");
}

#[test]
fn one_frame_source_renders_under_library_mixer_with_reverse() {
    render_ok(1, &["l", "120", "m", "lib", "rv", "0.5"], "lib1");
}

/// `--dump-grains` writes its file for a render with no grains too (an empty file), as the rw path does. A
/// caller that reads the log after the render (the gk-bot video step) needs the file to exist.
#[test]
fn one_frame_source_writes_an_empty_grain_log_under_quantized_mixer() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("odd.wav");
    write_silent_wav(&src, 1);
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let log = dir.join("grains.txt");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("3")
        .arg("--dump-grains")
        .arg(&log)
        .arg(&src)
        .arg(&out_dir)
        .args(["amc", "l", "120", "m", "q"])
        .output()
        .expect("the CLI runs");
    assert!(out.status.success(), "must render: {:?}", out.status);
    assert!(
        log.exists(),
        "the grain log file is written even with no grains"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rw path writes its grain log before the output; that log must survive the output step (a 1-second
/// sine gives grains, so an empty file here would mean the output step overwrote them).
#[test]
fn rw_grain_log_keeps_its_grains() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-rw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("tone.wav");
    let frames: u32 = 22050 * 2;
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + frames * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(frames * 2).to_le_bytes());
    for i in 0..frames {
        let v = ((i as f64 * 2.0 * std::f64::consts::PI * 220.0 / 22050.0).sin() * 12000.0) as i16;
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(&src, b).expect("write the tone");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let log = dir.join("grains.txt");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("7")
        .arg("--dump-grains")
        .arg(&log)
        .arg(&src)
        .arg(&out_dir)
        .arg("amc")
        .output()
        .expect("the CLI runs");
    assert!(out.status.success(), "must render: {:?}", out.status);
    let text = std::fs::read_to_string(&log).expect("the grain log exists");
    assert!(!text.trim().is_empty(), "the rw grain log keeps its grains");
    let _ = std::fs::remove_dir_all(&dir);
}
