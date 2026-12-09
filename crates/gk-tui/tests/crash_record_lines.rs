//! The crash record's lines against the oracle's Python golden (`tests/reference/crash_record_golden.json`,
//! the `records` map from `make_crash_record_reference.py`). The generator reduces the traceback block to its
//! first line and its exception line and replaces the stamp, so the port's record is reduced the same way
//! before the exact comparison. Read-only on the golden.

use gk_tui::crash_log::{append_record, format_record, CrashRecord};
use serde_json::Value;

fn golden_records() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/crash_record_golden.json"
    );
    let text = std::fs::read_to_string(path).expect("oracle golden is present");
    let g: Value = serde_json::from_str(&text).expect("golden is JSON");
    g["records"].clone()
}

/// The generator's reduction (`_record`): the stamp becomes `<STAMP>`, and inside the traceback only its
/// unindented lines (the header and the exception line) are kept; blank lines are dropped.
fn reduce(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_tb = false;
    for line in text.split('\n') {
        if line.starts_with('[') && line.contains("] CRASH") {
            out.push("[<STAMP>] CRASH".to_string());
            continue;
        }
        if line == "  traceback:" {
            in_tb = true;
            out.push(line.to_string());
            continue;
        }
        if in_tb {
            if !line.is_empty() && !line.starts_with(' ') {
                out.push(line.to_string());
            }
            continue;
        }
        out.push(line.to_string());
    }
    out.into_iter().filter(|l| !l.is_empty()).collect()
}

fn golden_lines(key: &str) -> Vec<String> {
    golden_records()[key]
        .as_array()
        .unwrap_or_else(|| panic!("golden record {key} is a list"))
        .iter()
        .map(|v| v.as_str().expect("line is a string").to_string())
        .collect()
}

/// The generator's `_record(CASES["rw_default"], "/music/a.wav")` case: a ValueError with a fixed text.
#[test]
fn the_rw_default_record_matches_the_python_golden_line_for_line() {
    let traceback = "Traceback (most recent call last):\n  File \"gen.py\", line 1, in <module>\nValueError: golden exception text\n";
    let text = format_record(&CrashRecord {
        stamp: "2026-12-07T10:00:00",
        recipe: "m-rw l250 w2",
        source: Some("/music/a.wav"),
        audio_samples: 0,
        beats: 0,
        exception_type: "ValueError",
        exception_msg: "golden exception text",
        traceback,
    });
    assert_eq!(reduce(&text), golden_lines("rw_default_source"));
}

/// The generator's `_record(CASES["no_source"], None)` case, the golden's second record: no source is
/// printed as `(unknown)`, and the q pattern recipe is carried whole.
#[test]
fn the_no_source_record_matches_the_python_golden_line_for_line() {
    let traceback = "Traceback (most recent call last):\n  File \"gen.py\", line 1, in <module>\nValueError: golden exception text\n";
    let text = format_record(&CrashRecord {
        stamp: "2026-12-07T10:00:00",
        recipe: "m-q l250 w2 pat-clave32 cyc2 acc",
        source: None,
        audio_samples: 0,
        beats: 0,
        exception_type: "ValueError",
        exception_msg: "golden exception text",
        traceback,
    });
    assert_eq!(reduce(&text), golden_lines("no_source"));
}

#[test]
fn a_missing_or_empty_source_reads_unknown() {
    let rec = |source| CrashRecord {
        stamp: "s",
        recipe: "m-rw l250 w2",
        source,
        audio_samples: 3,
        beats: 2,
        exception_type: "MemoryError",
        exception_msg: "",
        traceback: "Traceback (most recent call last):\n",
    };
    assert!(format_record(&rec(None)).contains("\n  source: (unknown)\n"));
    assert!(format_record(&rec(Some(""))).contains("\n  source: (unknown)\n"));
    assert!(format_record(&rec(None)).contains("\n  audio_samples: 3\n  beats: 2\n"));
    assert!(format_record(&rec(None)).contains("\n  exception: MemoryError: \n"));
}

#[test]
fn records_append_and_keep_history() {
    let dir = std::env::temp_dir().join(format!("crash-lines-{}", std::process::id()));
    let path = dir.join("nested").join("crash.log");
    let rec = |msg: &'static str| CrashRecord {
        stamp: "s",
        recipe: "m-rw l250 w2",
        source: None,
        audio_samples: 0,
        beats: 0,
        exception_type: "RuntimeError",
        exception_msg: msg,
        traceback: "Traceback (most recent call last):\n",
    };
    append_record(&path, &rec("first")).expect("first record writes");
    append_record(&path, &rec("second")).expect("second record writes");
    let text = std::fs::read_to_string(&path).expect("log is there");
    assert_eq!(text.matches("] CRASH").count(), 2);
    assert!(text.contains("exception: RuntimeError: first\n"));
    assert!(text.contains("exception: RuntimeError: second\n"));
    let _ = std::fs::remove_dir_all(&dir);
}
