//! An OUT that is an existing directory gets `out.wav` (and `out.mp3`) inside it, like the amc
//! form's output dir (novice PROGRAM finding: `gk -e 'grid 1' sample.wav out/` wrote `out.wav`
//! beside an empty `out/`). A `.wav`/`.mp3` OUT swaps the other extension; any other OUT gets
//! both extensions appended.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn run_in(base: &Path, out: &Path) -> std::process::Output {
    let src = base.join("src.wav");
    write_silent_wav(&src, 44100);
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(out)
        .output()
        .expect("the CLI runs")
}

#[test]
fn an_existing_directory_out_gets_the_file_inside_it() {
    let base: PathBuf = std::env::temp_dir().join(format!("gk-lang-outdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("out");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = run_in(&base, &dir);
    assert!(run.status.success(), "run: {run:?}");
    assert!(dir.join("out.wav").exists(), "out/out.wav written");
    assert!(dir.join("out.mp3").exists(), "out/out.mp3 written");
    assert!(!base.join("out.wav").exists(), "nothing beside out/");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains(&dir.join("out.wav").display().to_string())
            && stdout.contains(&dir.join("out.mp3").display().to_string()),
        "the run reports both files: {stdout:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_named_out_file_keeps_its_replaced_extension() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-outname-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let run = run_in(&base, &base.join("take.mp3"));
    assert!(run.status.success(), "run: {run:?}");
    assert!(base.join("take.wav").exists(), "take.wav written");
    assert!(base.join("take.mp3").exists(), "take.mp3 written");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains(&base.join("take.wav").display().to_string())
            && stdout.contains(&base.join("take.mp3").display().to_string()),
        "the run reports both files: {stdout:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
