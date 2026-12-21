//! Golden edit list for `poly 4 against 3` (tests/reference/gk_lang_poly_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens poly` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md, not from gk-lang).

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_poly_golden.tsv");

#[test]
fn poly_4_against_3_matches_the_reference_golden() {
    let got = evaluate(&parse("poly 4 against 3"), 500.0, 1000.0);
    let want: Vec<&str> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect();
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, line) in got.iter().zip(&want) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(e.place_ms, f[0].parse::<i64>().unwrap(), "place, {line}");
        assert_eq!(e.speed_milli, f[1].parse::<i64>().unwrap(), "speed, {line}");
    }
    assert_eq!(want.len(), 12, "golden rows read");
}
