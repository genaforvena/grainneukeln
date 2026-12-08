//! The `librosa.effects` import word: Python draws it once per process, and the TUI renders every mix in one
//! Python process, so the TUI's second and later renders are CLI processes started with `--effects-imported`.
//! Its own test binary, because the TUI's "already rendered" state is process-wide.

use std::path::{Path, PathBuf};
use std::process::Command;

use gk_cli::tui_render::render_with_cli;

const TOKENS: &str = "amc m q pat bembe ss 1.3 seed 5";

fn reference_wav() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/float32_mono_44100.wav")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-effects-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The WAV the CLI writes for `TOKENS`, with `flags` before the source.
fn cli_wav(flags: &[&str], name: &str) -> Vec<u8> {
    let dir = scratch(name);
    let status = Command::new(env!("CARGO_BIN_EXE_grainneukeln-cli"))
        .args(flags)
        .arg(reference_wav())
        .arg(&dir)
        .args(TOKENS.split_whitespace())
        .output()
        .expect("the CLI starts");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    std::fs::read(dir.join("float32_mono_44100_rw.wav")).expect("the CLI writes the WAV")
}

#[test]
fn the_effects_import_flag_changes_the_draw_of_a_seeded_mix() {
    // `pat bembe ss 1.3` draws the import word, so the flag must change the bytes; without it the output is
    // the one the goldens pin (this test does not touch those goldens).
    assert_ne!(
        cli_wav(&[], "plain"),
        cli_wav(&["--effects-imported"], "flagged")
    );
}

#[test]
fn the_tui_sends_the_flag_from_its_second_render_on() {
    // The first render in this process is a fresh Python process (no flag); the second is the same Python
    // process, so it must match the CLI run with the flag and not the one without.
    let cli = Path::new(env!("CARGO_BIN_EXE_grainneukeln-cli"));
    let words: Vec<String> = TOKENS.split_whitespace().map(str::to_string).collect();
    let first = scratch("tui-first");
    let second = scratch("tui-second");
    render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &words,
        first.to_str().unwrap(),
        None,
        true,
    )
    .expect("the first render");
    render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &words,
        second.to_str().unwrap(),
        None,
        true,
    )
    .expect("the second render");
    let first_bytes = std::fs::read(first.join("float32_mono_44100_rw.wav")).unwrap();
    let second_bytes = std::fs::read(second.join("float32_mono_44100_rw.wav")).unwrap();
    assert_eq!(first_bytes, cli_wav(&[], "cmp-plain"));
    assert_eq!(
        second_bytes,
        cli_wav(&["--effects-imported"], "cmp-flagged")
    );
    assert_ne!(first_bytes, second_bytes);
}
