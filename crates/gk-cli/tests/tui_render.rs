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
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let tui_dir = scratch("tui");
    let cli_dir = scratch("cli");
    let tokens = words("amc m rw l 120 w 2 env 8 rv 0 seed 0");
    let src = reference_wav();

    let path = render_with_cli(
        cli,
        src.to_str().unwrap(),
        &tokens,
        tui_dir.to_str().unwrap(),
        None,
        true,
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
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "wav"))
        .unwrap();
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
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = scratch("bad");
    let tokens = words("amc m nonsense");
    let err = render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &tokens,
        dir.to_str().unwrap(),
        None,
        true,
    )
    .unwrap_err();
    assert!(!err.is_empty(), "a refusal carries the CLI's reason");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two series renders into one directory, each named by its combination label, write two files: a plain render
/// would write the same `<stem>_rw.wav` twice and keep only the last one.
#[test]
fn series_renders_with_different_labels_write_distinct_files() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = scratch("series_labels");
    let src = reference_wav();
    let mut written = Vec::new();
    for label in ["l120", "l250"] {
        let tokens = words("amc m rw l 120 w 2 env 8 rv 0 seed 0");
        let path = render_with_cli(
            cli,
            src.to_str().unwrap(),
            &tokens,
            dir.to_str().unwrap(),
            Some(label),
            true,
        )
        .expect("a labelled series render writes a file");
        written.push(path);
    }
    assert_eq!(written.len(), 2);
    assert_ne!(
        written[0], written[1],
        "the two renders must not share a file name"
    );
    for path in &written {
        assert!(Path::new(path).is_file(), "{path} was not written");
        let name = Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with("grain_cut"), "{name}");
    }
    assert!(
        written[0].contains("_l120_") && written[1].contains("_l250_"),
        "{written:?}"
    );
}

/// The engine the TUI gets from `gk-cli`'s `render_for_tui`, here with the CLI binary of this test build.
fn cli_renderer(
    source: &str,
    tokens: &[String],
    dest_dir: &str,
    label: Option<&str>,
    wav_export: bool,
) -> Result<String, String> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    render_with_cli(cli, source, tokens, dest_dir, label, wav_export)
}

fn accept_line(line: &str) -> Result<String, String> {
    Ok(line.to_string())
}

fn accept_source(path: &str) -> Result<(String, i64), String> {
    Ok((path.to_string(), 0))
}

#[test]
fn a_series_run_from_the_tui_worker_writes_one_wav_per_combination() {
    // The Run panel with a series spec, through the worker thread and the real CLI renderer: each combination
    // lands as its own labelled file, in the order the log names them.
    let dir = scratch("series_worker");
    let mut app = gk_tui::App::with_engine(accept_line, accept_source, cli_renderer);
    app.output_dir = dir.clone();
    app.source_text = reference_wav().to_string_lossy().into_owned();
    app.submit_source();
    app.wait_source();
    assert!(app.source_loaded, "source: {:?}", app.source_status);
    app.params_text[3] = "120".to_string();
    app.series_text = "l [120,250]".to_string();
    app.run_grind();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while app.series.is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "series did not finish: {:?}",
            app.run.log
        );
        app.poll_series();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let done: Vec<&String> = app
        .run
        .log
        .iter()
        .filter(|l| l.contains(" done → "))
        .collect();
    assert_eq!(done.len(), 2, "log: {:?}", app.run.log);
    assert!(
        done[0].contains("_l120_") && done[1].contains("_l250_"),
        "{done:?}"
    );
    for line in done {
        let path = line
            .split(" done → ")
            .nth(1)
            .expect("a done line names its file");
        assert!(Path::new(path).is_file(), "{path} was not written");
    }
}

/// Row 52 (Run panel): the Run action itself, through `App::run_grind` with the real CLI renderer and the sample
/// length typed on the params panel, writes the same WAV bytes as the CLI run of the same recipe.
#[test]
fn a_ctrl_r_run_from_the_tui_matches_the_cli_bytes_for_the_same_recipe() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = scratch("ctrl_r");
    let mut app = gk_tui::App::with_engine(accept_line, accept_source, cli_renderer);
    app.output_dir = dir.clone();
    app.source_text = reference_wav().to_string_lossy().into_owned();
    app.submit_source();
    app.wait_source();
    assert!(app.source_loaded, "source: {:?}", app.source_status);
    app.params_text[3] = "120".to_string();
    // WAV on (Python `wav_export`): the TUI writes the same WAV bytes as the CLI. With WAV off it writes the MP3 only.
    app.run_options[0] = true;
    app.run_grind();
    let done = app
        .run
        .log
        .iter()
        .find_map(|l| l.strip_prefix("Done: ").map(str::to_string))
        .unwrap_or_else(|| panic!("no Done line: {:?}", app.run.log));
    let tui_bytes = std::fs::read(&done).expect("the TUI render is written");

    let cli_dir = scratch("ctrl_r_cli");
    let tokens = words("amc m rw l 120 w 2 env 8 rv 0 seed 0");
    let cli_path = render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &tokens,
        cli_dir.to_str().unwrap(),
        None,
        true,
    )
    .expect("the CLI render writes a file");
    let cli_bytes = std::fs::read(&cli_path).expect("the CLI render is readable");
    assert_eq!(
        tui_bytes.len(),
        cli_bytes.len(),
        "TUI {done} vs CLI {cli_path}: length"
    );
    assert!(
        tui_bytes == cli_bytes,
        "TUI {done} and CLI {cli_path} differ"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cli_dir);
}

/// Python `wav_export` off: the render writes the MP3 alone, and the path it reports is the MP3 it wrote.
#[test]
fn wav_export_off_writes_the_mp3_only() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = scratch("wav_off");
    let tokens = words("amc m rw l 120 w 2 env 8 rv 0 seed 0");
    let path = render_with_cli(
        cli,
        reference_wav().to_str().unwrap(),
        &tokens,
        dir.to_str().unwrap(),
        Some(""),
        false,
    )
    .expect("the MP3-only render writes a file");
    assert!(path.ends_with(".mp3"), "reported path: {path}");
    assert!(Path::new(&path).is_file(), "{path} was not written");
    let wavs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
        .collect();
    assert!(wavs.is_empty(), "WAV written with wav_export off: {wavs:?}");
}

/// The engine `gk-cli`'s `script_for_tui` gives the TUI: the same gk-lang evaluator as `gk -e`.
fn cli_script(script: &str, source: &str, dest_dir: &str) -> Result<(String, Vec<String>), String> {
    gk_cli::lang::run_script_to_dir(script, source, dest_dir)
        .map(|o| (o.wav.display().to_string(), o.notes))
}

#[test]
fn a_script_line_from_the_run_panel_writes_a_wav_and_shows_a_dropped_statement() {
    // The Run panel's Script route with the real script engine: a good statement renders, a bad one is
    // dropped with its note in the Run log, and the session goes on.
    let dir = scratch("script_route");
    let mut app = gk_tui::App::with_engine(accept_line, accept_source, cli_renderer)
        .with_script_runner(cli_script);
    app.output_dir = dir.clone();
    // The short reference has no beat window for a placement; this 8 s rhythm reference has.
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/hallucination/real_rhythm_100bpm.wav");
    app.source_text = src.to_string_lossy().into_owned();
    app.submit_source();
    app.wait_source();
    assert!(app.source_loaded, "source: {:?}", app.source_status);
    // A good placement, then a misspelt statement that is dropped with a note while the run goes on.
    app.script_text = "pat tresillo | eucld 3 8".to_string();
    app.run_grind();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while app.series.is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "script did not finish: {:?}",
            app.run.log
        );
        app.poll_series();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let log = &app.run.log;
    assert!(
        log.iter().any(|l| l.contains("did you mean 'euclid'")),
        "the dropped statement's note is in the Run log: {log:?}"
    );
    let done = log
        .iter()
        .find(|l| l.starts_with("Done: "))
        .unwrap_or_else(|| panic!("no done line: {log:?}"));
    let path = done.trim_start_matches("Done: ");
    assert!(Path::new(path).is_file(), "{path} was not written");
    assert_eq!(Path::new(path).parent(), Some(dir.as_path()));
    assert!(
        Path::new(path).with_extension("mp3").is_file(),
        "the MP3 is written beside the WAV"
    );
}
