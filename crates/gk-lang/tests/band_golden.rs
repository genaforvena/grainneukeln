//! Golden band settings for `band LOW HIGH` / `band raw` (tests/reference/gk_lang_band_golden.tsv,
//! written by the Rust generator `oracle-lang-goldens band` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md, not
//! from gk-lang).

use gk_lang::{evaluate_with_band, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_band_golden.tsv");

#[test]
fn band_setting_matches_the_reference_golden() {
    let mut checked = 0;
    for line in GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let (script, want) = line.split_once('\t').expect("script and band");
        let ((edits, _notes), band) = evaluate_with_band(&parse(script), 500.0, 8000.0, &[]);
        let got = match band {
            None => "none".to_string(),
            Some(b) => format!("{} {}", b.low, b.high),
        };
        assert_eq!(got, want, "band for `{script}`");
        // The band moves no edit: the same script's list is the plain grid list.
        let plain = gk_lang::evaluate(
            &parse(script.split(" | band").next().unwrap()),
            500.0,
            8000.0,
        );
        if !script.contains("mix") {
            assert_eq!(edits.len(), plain.len(), "grain count for `{script}`");
        }
        checked += 1;
    }
    assert_eq!(checked, 14, "golden rows read");
}
