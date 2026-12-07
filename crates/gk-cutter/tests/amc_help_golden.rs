//! Oracle comparison: `AMC_HELP_TEXT` (the `amchelp` output) against `tests/reference/cutter_amc_help_golden.txt`,
//! which `tests/reference/make_cutter_amc_help_reference.py` writes by running Python `show_automix_help`.
//! Tolerance: exact bytes. Owned by oracle; never edit the golden to match Rust.

use gk_cutter::AMC_HELP_TEXT;
use std::path::PathBuf;

#[test]
fn amc_help_text_matches_python_golden_bytes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_amc_help_golden.txt");
    let golden = std::fs::read(&path).expect("golden present");
    assert_eq!(AMC_HELP_TEXT.as_bytes(), golden.as_slice());
}
