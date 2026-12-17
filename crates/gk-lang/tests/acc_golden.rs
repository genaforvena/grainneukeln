//! Golden accents for `pat SPEC acc K,...` (`tests/reference/gk_lang_acc_golden.tsv` and
//! `gk_lang_acc_cycle_golden.tsv`, written from the rule in docs/language.md, not from gk-lang):
//! the map expands over the cycle's slots, and each hit takes its own slot's entry.

use gk_lang::{evaluate, parse};

fn rows(text: &str) -> Vec<(i64, f64)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let (place, acc) = l.split_once('\t').expect("place and accent");
            (place.parse().unwrap(), acc.parse().unwrap())
        })
        .collect()
}

#[test]
fn pat_acc_sets_each_hit_accent_by_slot() {
    let got = evaluate(&parse("grid 1 | pat tresillo acc 0,-9"), 500.0, 2000.0);
    let want = rows(include_str!(
        "../../../tests/reference/gk_lang_acc_golden.tsv"
    ));
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, (place, acc)) in got.iter().zip(&want) {
        assert_eq!((e.place_ms, e.accent_db), (*place, *acc));
    }
}

#[test]
fn pat_acc_map_shorter_than_the_pattern_does_not_drift_across_cycles() {
    let got = evaluate(&parse("grid 1 | pat x.x. acc 0,-9,-3"), 500.0, 2000.0);
    let want = rows(include_str!(
        "../../../tests/reference/gk_lang_acc_cycle_golden.tsv"
    ));
    assert_eq!(got.len(), want.len(), "grain count");
    for (e, (place, acc)) in got.iter().zip(&want) {
        assert_eq!((e.place_ms, e.accent_db), (*place, *acc));
    }
}

#[test]
fn acc_moves_no_grain_just_its_gain() {
    // The documented property: the accent is a gain on the grain, so the edit list is the same with
    // and without it apart from `accent_db`.
    let plain = evaluate(&parse("grid 1 | pat tresillo"), 500.0, 2000.0);
    let accented = evaluate(&parse("grid 1 | pat tresillo acc 0,-9"), 500.0, 2000.0);
    assert_eq!(plain.len(), accented.len());
    for (p, a) in plain.iter().zip(&accented) {
        assert_eq!(
            (p.place_ms, p.source_ms, p.len_ms),
            (a.place_ms, a.source_ms, a.len_ms)
        );
    }
}

#[test]
fn a_library_name_brings_its_accent_map() {
    // bembe's map is 0,-9,-5 (docs/PARAMETERS.md); with none written the hits carry it.
    let named = evaluate(&parse("grid 1 | pat bembe"), 500.0, 2000.0);
    assert!(named.iter().any(|e| e.accent_db != 0.0), "{named:?}");
    // An explicit map wins over the library's.
    let explicit = evaluate(&parse("grid 1 | pat bembe acc 0"), 500.0, 2000.0);
    assert!(explicit.iter().all(|e| e.accent_db == 0.0));
}

#[test]
fn a_malformed_accent_map_is_dropped_and_the_grid_stays() {
    let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
    assert_eq!(
        evaluate(&parse("grid 1 | pat tresillo acc x,-9"), 500.0, 2000.0),
        grid
    );
}
