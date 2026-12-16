//! A plain `gk SRC DEST` with no command is a usage error, but it must show a
//! working form instead of a dead end (novice PROGRAM #2607: `gk sample.wav t01.wav`
//! then `gk sample.wav out` each failed with a message that named no valid command).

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

fn run(args: &[&Path]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(args)
        .output()
        .expect("the CLI runs")
}

#[test]
fn a_file_dest_shows_the_working_forms() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-plain-hints-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let src = base.join("sample.wav");
    write_silent_wav(&src, 44100);
    let dest = base.join("t01.wav");
    let out = run(&[&src, &dest]);
    assert_eq!(out.status.code(), Some(2), "run: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("DEST_DIR must be a directory, not a file"),
        "first clause kept: {stderr}"
    );
    // Both working forms, built from the user's own source.
    let src_s = src.display().to_string();
    assert!(
        stderr.contains(&format!("gk {src_s} <out-dir>/ amc")),
        "amc form with the user's source: {stderr}"
    );
    assert!(
        stderr.contains(&format!("gk -e 'grid 2 | pick random' {src_s}")),
        "script form with the user's source: {stderr}"
    );
    assert!(
        stderr.contains("t01.wav"),
        "script form keeps the user's out name: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_bare_dest_dir_shows_the_working_forms() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-plain-hints-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let src = base.join("sample.wav");
    write_silent_wav(&src, 44100);
    let dest = base.join("out");
    let out = run(&[&src, &dest]);
    assert_eq!(out.status.code(), Some(2), "run: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("no commands after DEST_DIR"),
        "first clause kept: {stderr}"
    );
    let src_s = src.display().to_string();
    let dest_s = dest.display().to_string();
    assert!(
        stderr.contains(&format!("gk {src_s} {dest_s}/ amc")),
        "amc form with the user's dest dir: {stderr}"
    );
    assert!(
        stderr.contains(&format!("gk -e 'grid 2 | pick random' {src_s} out.wav")),
        "script form: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_uppercase_file_dest_still_shows_the_file_hint() {
    // Novice #2609: `T01.WAV` (no such file) fell to the no-commands clause because the
    // extension check was case-sensitive; it must take the file branch like `t01.wav`.
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-plain-hints-upper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let src = base.join("sample.wav");
    write_silent_wav(&src, 44100);
    let dest = base.join("T01.WAV");
    let out = run(&[&src, &dest]);
    assert_eq!(out.status.code(), Some(2), "run: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("DEST_DIR must be a directory, not a file"),
        "uppercase .WAV takes the file clause: {stderr}"
    );
    assert!(
        stderr.contains("T01.WAV"),
        "script form keeps the user's out name: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_hinted_amc_form_actually_renders() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-plain-hints-render-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let src = base.join("sample.wav");
    write_silent_wav(&src, 44100);
    let dest = base.join("out");
    let amc = Path::new("amc");
    let out = run(&[&src, &dest, amc]);
    assert!(out.status.success(), "run: {out:?}");
    assert!(
        dest.join("sample_rw.wav").exists(),
        "the hinted form writes sample_rw.wav into out/"
    );
    let _ = std::fs::remove_dir_all(&base);
}
