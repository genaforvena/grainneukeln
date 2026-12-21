//! Golden edit lists for `euclid K N` (tests/reference/gk_lang_euclid_golden.tsv, written by
//! the Rust generator `oracle-lang-goldens euclid` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from Bjorklund's algorithm, not from gk-mix).

use gk_lang::{euclid_places, Grain};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_euclid_golden.tsv");

#[test]
fn euclid_places_match_the_reference_golden() {
    let mut rows = 0;
    for line in GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "bad golden row: {line}");
        let k: i64 = f[0].parse().unwrap();
        let n: i64 = f[1].parse().unwrap();
        let beat: f64 = f[2].parse().unwrap();
        let total: f64 = f[3].parse().unwrap();
        let want: Vec<i64> = f[4].split(',').map(|s| s.parse().unwrap()).collect();
        let got: Vec<i64> = euclid_places(k, n, beat, total, Grain::default_for(beat))
            .expect("golden rows are far below the placement cap")
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(got, want, "E({k},{n}) over {total} ms");
        rows += 1;
    }
    assert_eq!(rows, 4, "golden rows read");
}
