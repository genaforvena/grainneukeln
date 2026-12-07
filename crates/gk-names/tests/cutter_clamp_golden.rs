//! Oracle comparison: `clamp_file_name` against `tests/reference/cutter_clamp_golden.tsv`, which
//! `tests/reference/make_cutter_clamp_reference.py` writes from Python's `_clamp_file_name`.
//! Tolerance: exact bytes. Owned by oracle; never edit the golden to match Rust.

use gk_names::clamp_file_name;
use std::path::PathBuf;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn clamp_matches_python_golden_bytes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_clamp_golden.tsv");
    let text = std::fs::read_to_string(&path).expect("golden present");
    let mut cases = 0;
    for (lineno, line) in text.lines().enumerate().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "line {}", lineno + 1);
        let ext: usize = cols[0].parse().expect("ext_bytes");
        let stem = String::from_utf8(unhex(cols[1])).expect("utf8 stem");
        let want = unhex(cols[2]);
        let got = clamp_file_name(&stem, ext);
        assert_eq!(
            got.as_bytes(),
            want.as_slice(),
            "line {}: stem of {} bytes, ext {}",
            lineno + 1,
            stem.len(),
            ext
        );
        cases += 1;
    }
    assert!(
        cases >= 11,
        "golden has {cases} cases, expected at least 11"
    );
}
