//! Golden edit lists for `pat`, `grid` and `backwards`, the three operators without a golden until now.
//! The TSVs in tests/reference are written from the rules in docs/language.md, not from gk-lang.
//! A red run is a regression.

use gk_lang::{evaluate, parse};

fn rows(text: &str) -> Vec<Vec<i64>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split('\t').map(|f| f.parse::<i64>().unwrap()).collect())
        .collect()
}

#[test]
fn pat_tresillo_matches_the_reference_golden() {
    let got = evaluate(&parse("grid 1 | pat tresillo"), 500.0, 2000.0);
    let want = rows(include_str!(
        "../../../tests/reference/gk_lang_pat_golden.tsv"
    ));
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, w) in got.iter().zip(&want) {
        assert_eq!((e.place_ms, e.speed_milli), (w[0], w[1]));
    }
}

#[test]
fn grid_2_matches_the_reference_golden() {
    let got = evaluate(&parse("grid 2"), 500.0, 2000.0);
    let want = rows(include_str!(
        "../../../tests/reference/gk_lang_grid_golden.tsv"
    ));
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, w) in got.iter().zip(&want) {
        assert_eq!((e.place_ms, e.speed_milli), (w[0], w[1]));
    }
}

#[test]
fn backwards_on_tresillo_matches_the_reference_golden() {
    let got = evaluate(&parse("grid 1 | pat tresillo | backwards"), 500.0, 2000.0);
    let want = rows(include_str!(
        "../../../tests/reference/gk_lang_backwards_golden.tsv"
    ));
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, w) in got.iter().zip(&want) {
        assert_eq!((e.place_ms, e.reversed as i64), (w[0], w[1]));
    }
}
