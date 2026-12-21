//! Golden edit list for `grid 1 | slice /2 | euclid 3 8 | stretch 0.5` (tests/reference/gk_lang_stretch_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens stretch` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rules in docs/language.md, not from gk-lang).

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_stretch_golden.tsv");

#[test]
fn stretch_matches_the_reference_golden() {
    let got = evaluate(
        &parse("grid 1 | slice /2 | euclid 3 8 | stretch 0.5"),
        500.0,
        500.0,
    );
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
    assert_eq!(want.len(), 3, "golden rows read");
}
