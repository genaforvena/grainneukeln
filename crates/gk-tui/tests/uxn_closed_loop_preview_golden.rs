// Oracle check for the TUI Uxn closed-loop preview (parity row 39, TUI half).
//
// The golden tests/reference/uxn_closed_loop_preview_golden.json holds the tick lines the Python
// ROM produces when each tick is fed the Python-measured feedback byte of the varied clip. This test
// loads the same clip into the Rust TUI, runs the preview with the closed loop on, and requires every
// plan line to match the golden exactly (line text and tick index; the mode marker may follow).
// Regenerate the golden only through tests/reference/make_uxn_closed_loop_preview_reference.py.

use gk_tui::app::App;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/uxn_closed_loop_preview_golden.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("read golden"))
        .expect("parse golden")
}

#[test]
fn closed_loop_preview_lines_match_the_python_rom_with_measured_feedback() {
    let g = golden();
    let ticks = g["ticks"].as_i64().expect("ticks");
    let lines: Vec<&str> = g["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|v| v.as_str().expect("line"))
        .collect();
    assert_eq!(lines.len() as i64, ticks);

    let mut app = App::new();
    app.handle_key(ctrl('6'));
    app.uxn_rom_text =
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../uxn_ctrl/paramgen.rom").to_string();
    app.uxn_ticks = ticks;
    app.uxn_feedback = true;
    app.source_loaded = true;
    app.source_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../",
        "tests/reference/uxn_feedback_varied_22050.wav"
    )
    .to_string();
    for _ in 0..2 {
        app.handle_key(key(KeyCode::Tab));
    }
    app.handle_key(key(KeyCode::Enter));

    assert!(
        !app.uxn_plan.iter().any(|l| l.contains("open-loop")),
        "closed loop expected: {:?}",
        app.uxn_plan
    );
    let plan: Vec<&String> = app.uxn_plan.iter().filter(|l| l.starts_with('[')).collect();
    assert_eq!(plan.len() as i64, ticks, "plan: {:?}", app.uxn_plan);
    for (i, line) in lines.iter().enumerate() {
        let want = format!("[{i:2}] {line}");
        let got = plan[i];
        assert!(
            got == &want || got == &format!("{want}  ← mode"),
            "tick {i}: want {want:?}, got {got:?}"
        );
    }
}
