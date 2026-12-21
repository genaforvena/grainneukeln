//! Golden edit lists for `slice /2 env 12% | grid 2` (tests/reference/gk_lang_slice_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens slice` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md, not from gk-lang).

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_slice_golden.tsv");

#[test]
fn slice_grid_matches_the_reference_golden() {
    let got = evaluate(&parse("slice /2 env 12% | grid 2"), 500.0, 8000.0);
    let want: Vec<&str> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .collect();
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, line) in got.iter().zip(&want) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(e.place_ms, f[0].parse::<i64>().unwrap(), "place, {line}");
        assert_eq!(e.len_ms, f[1].parse::<i64>().unwrap(), "len, {line}");
        assert_eq!(e.env_pct, f[2].parse::<i64>().unwrap(), "env, {line}");
    }
    assert_eq!(want.len(), 8, "golden rows read");
}
