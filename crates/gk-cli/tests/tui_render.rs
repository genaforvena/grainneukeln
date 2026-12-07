//! The TUI's Run panel renders through the CLI binary: a real WAV in, a real WAV out, same bytes as the CLI.

use std::path::{Path, PathBuf};

use gk_cli::tui_render::render_with_cli;

fn reference_wav() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/float32_mono_44100.wav")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-tui-render-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

#[test]
fn a_run_from_the_tui_writes_the_wav_the_cli_writes() {
    let cli = Path::new(env!("CARGO_BIN_EXE_grainneukeln-cli"));
    let tui_dir = scratch("tui");
    let cli_dir = scratch("cli");
    let tokens = words("amc m rw l 120 w 2 env 8 rv 0 seed 0");
    let src = reference_wav();

    let path = render_with_cli(
        cli,
        src.to_str().unwrap(),
        &tokens,
        tui_dir.to_str().unwrap(),
    )
    .expect("the TUI render writes a file");
    assert!(Path::new(&path).is_file(), "{path} is written");

    // The operator's own CLI run with the same words writes the same bytes.
    let status = std::process::Command::new(cli)
        .arg(&src)
        .arg(&cli_dir)
        .args(&tokens)
        .status()
        .expect("the CLI runs");
    assert!(status.success());
    let cli_file = std::fs::read_dir(&cli_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&cli_file).unwrap(),
        "TUI and CLI write identical bytes"
    );
    let _ = std::fs::remove_dir_all(&tui_dir);
    let _ = std::fs::remove_dir_all(&cli_dir);
}

#[test]
fn a_bad_amc_word_is_reported_with_the_cli_reason() {
    let cli = Path::new(env!("CARGO_BIN_EXE_grainneukeln-cli"));
    let dir = scratch("bad");
    let tokens = words("amc m nonsense");
    let err = render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &tokens,
        dir.to_str().unwrap(),
    )
    .unwrap_err();
    assert!(!err.is_empty(), "a refusal carries the CLI's reason");
    let _ = std::fs::remove_dir_all(&dir);
}
