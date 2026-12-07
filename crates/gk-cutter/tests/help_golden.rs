//! Oracle comparison: `HELP_TEXT` against `tests/reference/cutter_help_golden.txt`, which
//! `tests/reference/make_cutter_help_reference.py` writes by running Python `print_help`.
//! Tolerance: exact bytes. Owned by oracle; never edit the golden to match Rust.

use gk_cutter::HELP_TEXT;
use std::path::PathBuf;

#[test]
fn help_text_matches_python_golden_bytes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_help_golden.txt");
    let golden = std::fs::read(&path).expect("golden present");
    assert_eq!(HELP_TEXT.as_bytes(), golden.as_slice());
}
