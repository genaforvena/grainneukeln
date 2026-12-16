//! `amc pat list` table against the Python reference (`tests/reference/pattern_list_golden.txt`, the 38
//! rows Python `config_automix("amc pat list")` prints, written by `tests/reference/make_pattern_list_reference.py`).
//!
//! Tolerance: exact string equality per line, same order. A mismatch means the Rust table or `describe` is
//! wrong; never regenerate the golden to match.

use gk_lang::pattern::pattern_list;

#[test]
fn pattern_list_matches_python_table_byte_for_byte() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let golden = std::fs::read_to_string(format!("{root}/tests/reference/pattern_list_golden.txt"))
        .expect("pattern list golden is committed");
    let rows = pattern_list().expect("every named pattern describes");
    let want: Vec<&str> = golden.lines().collect();
    assert_eq!(want.len(), 38);
    assert_eq!(rows.len(), want.len());
    for (got, exp) in rows.iter().zip(want.iter()) {
        assert_eq!(got, exp);
    }
}
