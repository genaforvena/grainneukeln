//! Oracle check for parity row 65 (Series field in Run panel): a two-axis series `w [2,4] s [0.9,1.1]` run through
//! the TUI's worker and the real CLI renderer writes four labelled files, one per combination, as Python's
//! `tui/test_series_tui.py` expects (4 renders for the same spec).

use std::path::{Path, PathBuf};

use gk_cli::tui_render::render_with_cli;

fn reference_wav() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/float32_mono_44100.wav")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-oracle-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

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
fn a_two_axis_series_from_the_tui_writes_four_labelled_files() {
    let dir = scratch("cartesian");
    let mut app = gk_tui::App::with_engine(accept_line, accept_source, cli_renderer);
    app.output_dir = dir.clone();
    app.source_text = reference_wav().to_string_lossy().into_owned();
    app.submit_source();
    app.wait_source();
    assert!(app.source_loaded, "source: {:?}", app.source_status);
    app.params_text[3] = "120".to_string();
    app.series_text = "w [2,4] s [0.9,1.1]".to_string();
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
    let done: Vec<String> = app
        .run
        .log
        .iter()
        .filter(|l| l.contains(" done → "))
        .cloned()
        .collect();
    assert_eq!(done.len(), 4, "log: {:?}", app.run.log);
    for label in ["w2_s0.9", "w2_s1.1", "w4_s0.9", "w4_s1.1"] {
        assert!(
            done.iter().any(|l| l.contains(&format!("_{label}_"))),
            "no file named {label}: {done:?}"
        );
    }
    for line in &done {
        let path = line
            .split(" done → ")
            .nth(1)
            .expect("a done line names its file");
        assert!(Path::new(path).is_file(), "{path} was not written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Row 66, the keypress: the series is typed on the Run panel's series field through `handle_key` (focus on
/// panel 5, cursor on the field, then Ctrl+R), not set directly, and the CLI renderer writes the four files.
#[test]
fn a_series_typed_on_the_run_panel_keys_writes_four_labelled_files() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let dir = scratch("typed");
    let mut app = gk_tui::App::with_engine(accept_line, accept_source, cli_renderer);
    app.output_dir = dir.clone();
    app.source_text = reference_wav().to_string_lossy().into_owned();
    app.submit_source();
    app.wait_source();
    assert!(app.source_loaded, "source: {:?}", app.source_status);
    app.params_text[3] = "120".to_string();
    app.focus = gk_tui::Focus::Panel('5');
    app.run_cursor = 4;
    app.series_text.clear();
    for c in "w [2,4] s [0.9,1.1]".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(app.series_text, "w [2,4] s [0.9,1.1]");
    app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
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
    let done: Vec<String> = app
        .run
        .log
        .iter()
        .filter(|l| l.contains(" done → "))
        .cloned()
        .collect();
    assert_eq!(done.len(), 4, "log: {:?}", app.run.log);
    for label in ["w2_s0.9", "w2_s1.1", "w4_s0.9", "w4_s1.1"] {
        assert!(
            done.iter().any(|l| l.contains(&format!("_{label}_"))),
            "no file named {label}: {done:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
