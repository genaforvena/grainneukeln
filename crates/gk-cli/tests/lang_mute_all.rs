//! A `mute` that removes every grain says so (novice PROGRAM #1278): `grid 2 | mute 1,2` placed grains
//! and mute emptied them, which is not the same as a script with no placement at all (`slice`).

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

/// Run `gk -e SCRIPT SRC OUT` on a 2-second source and return (exit success, stderr).
fn run_script(script: &str, tag: &str) -> (bool, String) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-mute-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let _ = std::fs::remove_dir_all(&dir);
    (
        run.status.success(),
        String::from_utf8_lossy(&run.stderr).into_owned(),
    )
}

#[test]
fn mute_that_removes_every_grain_says_so() {
    let (ok, err) = run_script("grid 2 | mute 1,2", "all");
    assert!(!ok, "nothing to write must exit non-zero");
    assert!(
        err.contains("mute removed every grain"),
        "stderr was: {err}"
    );
    assert!(!err.contains("placed no grains"), "stderr was: {err}");
}

#[test]
fn a_script_with_no_placement_still_says_so() {
    let (ok, err) = run_script("slice", "none");
    assert!(!ok);
    assert!(err.contains("placed no grains"), "stderr was: {err}");
    assert!(!err.contains("mute removed"), "stderr was: {err}");
}

#[test]
fn a_dropped_statement_note_comes_before_the_reason() {
    // The note explains the line; printing the reason first read as if it belonged to the next line.
    let (ok, err) = run_script("bogus op", "order");
    assert!(!ok);
    let note = err
        .find("unknown operator 'bogus'")
        .expect("the note is printed");
    let reason = err.find("placed no grains").expect("the reason is printed");
    assert!(note < reason, "stderr was: {err}");
}

#[test]
fn an_empty_or_comment_only_script_says_it_is_empty() {
    // Novice DOCS #1769: an empty script is not "a script that placed no grains": say it is empty.
    for (script, tag) in [("", "empty"), ("# only a comment", "comment")] {
        let (ok, err) = run_script(script, tag);
        assert!(!ok, "{tag}: nothing to write must exit non-zero");
        assert!(
            err.contains("the script is empty"),
            "{tag}: stderr was: {err}"
        );
        assert!(
            !err.contains("placed no grains"),
            "{tag}: stderr was: {err}"
        );
    }
}

#[test]
fn the_unwritten_grain_log_is_named() {
    // Novice PROGRAM #2263: with --dump-grains, a mute that empties the run writes no log; say so instead of
    // leaving the path silently absent. The log itself is not created: the run wrote nothing.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-mute-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let log = dir.join("grains.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2 | mute 1,2")
        .arg(&src)
        .arg(dir.join("out.wav"))
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(!run.status.success(), "nothing to write must exit non-zero");
    assert!(
        err.contains("the grain log") && err.contains("was not written"),
        "stderr was: {err}"
    );
    assert!(!log.exists(), "a failed run must not leave a log behind");
    let _ = std::fs::remove_dir_all(&dir);
}
