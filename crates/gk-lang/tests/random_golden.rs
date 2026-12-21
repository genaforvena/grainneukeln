//! Golden edit lists for `seed 7 | grid 2 | pick random | backwards P` (tests/reference/gk_lang_random_golden.tsv,
//! written by the Rust generator `oracle-lang-goldens random` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from splitmix64 written out there, not from gk-lang).

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_random_golden.tsv");

#[test]
fn pick_random_and_backwards_match_the_reference_golden() {
    let mut checked = 0;
    for p in ["0.5", "1"] {
        let script = format!("seed 7 | grid 2 | pick random | backwards {p}");
        let got = evaluate(&parse(&script), 500.0, 8000.0);
        let want: Vec<&str> = GOLDEN
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter(|l| l.split('\t').next() == Some(p))
            .collect();
        assert_eq!(got.len(), want.len(), "grain count for backwards {p}");
        for (e, line) in got.iter().zip(want) {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(e.place_ms, f[2].parse::<i64>().unwrap(), "place, {line}");
            assert_eq!(
                e.source_ms,
                Some(f[3].parse::<i64>().unwrap()),
                "src, backwards {p}: {line}"
            );
            assert_eq!(e.reversed, f[4] == "1", "reversed, backwards {p}: {line}");
            checked += 1;
        }
    }
    assert_eq!(checked, 16, "golden rows read");
}
