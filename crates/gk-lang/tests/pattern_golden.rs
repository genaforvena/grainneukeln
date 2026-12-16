//! Cyclic pattern resolver against the Python reference (`tests/reference/pattern_golden.json`, written by
//! `tests/reference/make_pattern_reference.py` from `automixer/iterators/patterns.py` `resolve_pattern`).
//!
//! Owned by oracle. Covers all 38 named patterns at rot 0 and rot 2, with `cyc` and `acc` left to the
//! library default. Tolerance fixed before the first run: exact equality for the slot list and
//! cycle_beats, exact f64 equality for accents (the Python source holds short decimal literals).
//! A mismatch means the Rust side is wrong; never regenerate the golden to match.

use gk_lang::pattern::{resolve_pattern, NAMED_PATTERNS};

#[test]
fn resolve_matches_python_golden_for_every_named_pattern() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/pattern_golden.json"))
        .expect("pattern golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let cases = golden["cases"].as_array().expect("cases array");

    assert_eq!(
        cases.len(),
        NAMED_PATTERNS.len() * 2,
        "golden covers every named pattern at rot 0 and rot 2"
    );
    assert_eq!(golden["count"].as_u64(), Some(NAMED_PATTERNS.len() as u64));

    for case in cases {
        let name = case["name"].as_str().expect("name");
        let rot = case["rot"].as_i64().expect("rot");
        let want_pattern: Vec<u8> = case["pattern"]
            .as_array()
            .expect("pattern")
            .iter()
            .map(|v| v.as_u64().expect("slot") as u8)
            .collect();
        let want_cycle = case["cycle_beats"].as_f64().expect("cycle_beats");
        let want_accents: Option<Vec<f64>> = match &case["accents"] {
            serde_json::Value::Null => None,
            arr => Some(
                arr.as_array()
                    .expect("accents")
                    .iter()
                    .map(|v| v.as_f64().expect("dB"))
                    .collect(),
            ),
        };

        let (got_pattern, got_cycle, got_accents) = resolve_pattern(name, None, rot, None)
            .unwrap_or_else(|e| panic!("{name} rot {rot}: {e}"));

        assert_eq!(got_pattern, want_pattern, "{name} rot {rot}: slot list");
        assert_eq!(got_cycle, want_cycle, "{name} rot {rot}: cycle_beats");
        assert_eq!(got_accents, want_accents, "{name} rot {rot}: accents");
    }
}
