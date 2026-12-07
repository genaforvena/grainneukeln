//! Oracle comparison: the `cut` output file name against `tests/reference/cutter_cut_golden.json`, written by
//! `tests/reference/make_cutter_cut_reference.py` from Python `SampleCutter._cut_track`. Exact equality.
//! The sample and stdout comparison is added when the Rust cut lands (the golden already holds them).
//! Owned by oracle; never edit the golden to match Rust.

use gk_cutter::{sample_file_name, sample_stem, Num};
use serde_json::Value;
use std::path::PathBuf;

fn golden() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_cut_golden.json");
    let text = std::fs::read_to_string(&path).expect("golden present");
    serde_json::from_str(&text).expect("golden is JSON")
}

/// A JSON number keeps Python's int/float distinction: `240` is Int, `240.0` is Float.
fn num(v: &Value) -> Num {
    if v.is_f64() {
        Num::Float(v.as_f64().unwrap())
    } else {
        Num::Int(v.as_i64().unwrap())
    }
}

#[test]
fn cut_file_names_match_python_golden() {
    let g = golden();
    let cases = g["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 9);
    for c in cases {
        let input = &c["input"];
        let source = input["source"].as_str().unwrap();
        let stem = sample_stem(source);
        let got = sample_file_name(stem, num(&input["begin"]), num(&input["length"]));
        let want = c["output"]["filename"].as_str().unwrap();
        assert_eq!(got, want, "cut file name for {input}");
    }
}
