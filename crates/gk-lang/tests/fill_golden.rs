//! Golden edit list for `grid N fill` (tests/reference/gk_lang_fill_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens fill` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md, not from gk-lang).

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_fill_golden.tsv");

#[test]
fn filled_grid_matches_the_reference_golden() {
    // The slice length each case's script sets (the generator resolves it the same way).
    let cases: [(&str, f64); 5] = [
        ("slice /3 | grid 1 fill", 1100.0),
        ("slice *2 | grid 1 fill", 1000.0),
        ("slice /2 | grid 2 fill", 2000.0),
        ("grid 1 fill", 800.0),
        ("slice 120 | grid 2 fill", 3000.0),
    ];
    let rows: Vec<(&str, f64, i64, i64, i64)> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (
                f[0],
                f[1].parse::<f64>().unwrap(),
                f[2].parse::<i64>().unwrap(),
                f[3].parse::<i64>().unwrap(),
                f[4].parse::<i64>().unwrap(),
            )
        })
        .collect();
    let mut checked = 0;
    for (script, total_ms) in cases {
        let got = evaluate(&parse(script), 500.0, total_ms);
        let want: Vec<_> = rows
            .iter()
            .filter(|r| r.0 == script && r.1 == total_ms)
            .collect();
        assert_eq!(
            got.len(),
            want.len(),
            "grain count, {script} at {total_ms} ms"
        );
        for (e, r) in got.iter().zip(want) {
            assert_eq!(
                (e.place_ms, e.len_ms, e.fill_ms),
                (r.2, r.3, Some(r.4)),
                "{script} at {total_ms} ms"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 45, "golden rows read");
}
