//! Oracle check (parity rows 34-37, closed-loop half): the CLI's `--uxn-feedback` tick lines against
//! `tests/reference/uxn_closed_loop_preview_golden.json`.
//!
//! The golden holds the tick lines the Python ROM produces when each tick is fed the Python-measured
//! feedback byte of `uxn_feedback_varied_22050.wav`. This runs the Rust CLI on the same clip with
//! `--uxn-ctrl --uxn-ticks N --uxn-feedback` and requires every `[uxn tick i] <amc line>` to match the
//! golden exactly, in order: the feedback byte is measured from the source in Rust, so an equal line
//! means the measured byte reached the ROM as it does in Python. The golden is oracle data:
//! regenerate it only through `tests/reference/make_uxn_closed_loop_preview_reference.py`.

use std::process::Command;

#[test]
fn uxn_cli_closed_loop_tick_lines_match_the_python_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!(
        "{root}/tests/reference/uxn_closed_loop_preview_golden.json"
    ))
    .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden parses");
    let clip = format!(
        "{root}/{}",
        golden["source"].as_str().expect("golden names its source")
    );
    let ticks = golden["ticks"].as_i64().expect("ticks").to_string();
    let lines: Vec<&str> = golden["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|v| v.as_str().expect("line"))
        .collect();

    let out_dir = std::env::temp_dir().join(format!("gk-uxn-closed-loop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    let output = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg(&clip)
        .arg(&out_dir)
        .args([
            "--uxn-ctrl",
            &format!("{root}/uxn_ctrl/paramgen.rom"),
            "--uxn-ticks",
            &ticks,
            "--uxn-feedback",
        ])
        .output()
        .expect("run gk");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _ = std::fs::remove_dir_all(&out_dir);
    assert!(
        output.status.success(),
        "gk failed: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let got: Vec<&str> = stdout
        .lines()
        .filter_map(|l| l.strip_prefix("[uxn tick "))
        .filter_map(|l| l.split_once("] "))
        .map(|(_, line)| line)
        .collect();
    assert_eq!(got, lines, "tick lines differ from the Python golden");
}
