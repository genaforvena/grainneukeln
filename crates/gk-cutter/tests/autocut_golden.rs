//! Oracle comparison: `autocut` without a count, the start sequence, against
//! `tests/reference/cutter_autocut_golden.json` (Python `SampleCutter.autocut`, generator
//! `tests/reference/make_cutter_autocut_reference.py`). Each start is compared by Python `repr` (int `100`,
//! float `333.5`, `667.0`). Exact equality. The Python `autocut N` form is random and has no golden here.

use gk_cutter::{autocut_starts, Num};
use serde_json::Value;
use std::path::PathBuf;

fn num(v: &Value) -> Num {
    if v.is_f64() {
        Num::Float(v.as_f64().unwrap())
    } else {
        Num::Int(v.as_i64().unwrap())
    }
}

#[test]
fn autocut_starts_match_python_golden() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_autocut_golden.json");
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = g["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for c in cases {
        let input = &c["input"];
        let audio_ms = input["audio_ms"].as_i64().unwrap();
        let got: Vec<String> = autocut_starts(audio_ms, num(&input["step"]), num(&input["length"]))
            .into_iter()
            .map(|s| s.py_str())
            .collect();
        let want: Vec<String> = c["output"]["starts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, want, "starts for {input}");
    }
}
