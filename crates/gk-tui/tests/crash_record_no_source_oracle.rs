//! Oracle check for the `no_source` crash record (`tests/reference/crash_record_golden.json`, `records.no_source`,
//! generator `make_crash_record_reference.py` case `q_pattern_cycle_acc` with source None). One block, the
//! source reads `(unknown)`. The port's record is reduced the way the generator reduces it before the exact
//! comparison. Read-only on the golden.

use gk_tui::crash_log::{format_record, CrashRecord};
use serde_json::Value;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/crash_record_golden.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("golden present")).expect("JSON")
}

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

#[test]
fn the_no_source_record_is_one_block_with_unknown_source() {
    let g = golden();
    let expected: Vec<String> = g["records"]["no_source"]
        .as_array()
        .expect("list")
        .iter()
        .map(|v| v.as_str().expect("string").to_string())
        .collect();
    let recipe = g["recipes"]["q_pattern_cycle_acc"]
        .as_str()
        .expect("recipe string");
    let traceback = "Traceback (most recent call last):\n  File \"gen.py\", line 1, in <module>\nValueError: golden exception text\n";
    let text = format_record(&CrashRecord {
        stamp: "2026-12-07T10:00:00",
        recipe,
        source: None,
        audio_samples: 0,
        beats: 0,
        exception_type: "ValueError",
        exception_msg: "golden exception text",
        traceback,
    });
    assert_eq!(reduce(&text), expected);
    assert_eq!(
        expected.iter().filter(|l| l.contains("] CRASH")).count(),
        1,
        "golden holds one block"
    );
}
