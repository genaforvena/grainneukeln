//! Golden edit lists for `grid 2 | pick onset` (tests/reference/gk_lang_onset_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens onset` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md, not from gk-lang).

use gk_lang::{evaluate_with_onsets, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_onset_golden.tsv");
const ONSETS: [i64; 5] = [250, 1700, 3100, 5000, 7600];

#[test]
fn pick_onset_matches_the_reference_golden() {
    let got = evaluate_with_onsets(&parse("grid 2 | pick onset"), 500.0, 8000.0, &ONSETS);
    let want: Vec<&str> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect();
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, line) in got.iter().zip(&want) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(e.place_ms, f[0].parse::<i64>().unwrap(), "place, {line}");
        assert_eq!(
            e.source_ms,
            Some(f[1].parse::<i64>().unwrap()),
            "src, {line}"
        );
    }
    assert_eq!(want.len(), 8, "golden rows read");
}
