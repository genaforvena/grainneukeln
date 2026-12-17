//! Golden edit gains for the `gain` operator (tests/reference/gk_lang_gain_golden.tsv,
//! written from the docs/language.md v1 rule, not from gk-lang): `gain R` sets the linear
//! amplitude factor of the grains already placed, last gain wins, a malformed gain is dropped
//! with the list unchanged, and a gain inside `mix "..."` changes only the inner grains.

use gk_lang::{evaluate, parse};

fn cases(text: &str) -> Vec<(&str, Vec<(i64, f64)>)> {
    let mut cases: Vec<(&str, Vec<(i64, f64)>)> = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let mut cols = line.split('\t');
        let script = cols.next().expect("script");
        let place: i64 = cols.next().expect("place_ms").parse().unwrap();
        let gain: f64 = cols.next().expect("gain").parse().unwrap();
        match cases.last_mut() {
            Some((last, rows)) if *last == script => rows.push((place, gain)),
            _ => cases.push((script, vec![(place, gain)])),
        }
    }
    cases
}

#[test]
fn gain_edit_list_matches_the_reference_golden() {
    let cases = cases(include_str!(
        "../../../tests/reference/gk_lang_gain_golden.tsv"
    ));
    assert_eq!(cases.len(), 7);
    for (script, want) in cases {
        let got = evaluate(&parse(script), 500.0, 2000.0);
        assert_eq!(got.len(), want.len(), "grain count for {script}");
        for (e, (place, gain)) in got.iter().zip(&want) {
            assert_eq!((e.place_ms, e.gain), (*place, *gain), "{script}");
        }
    }
}

#[test]
fn malformed_gain_is_dropped_with_a_note_and_the_gains_stay() {
    let base = evaluate(&parse("grid 1 | pat tresillo | gain 0.5"), 500.0, 2000.0);
    assert!(base.iter().all(|e| e.gain == 0.5));
    for bad in [
        "gain 0",
        "gain -2",
        "gain",
        "gain x",
        "gain 0.5 1",
        "gain inf",
        "gain NaN",
    ] {
        let src = format!("grid 1 | pat tresillo | gain 0.5 | {bad}");
        let script = parse(&src);
        assert_eq!(
            script.notes.len(),
            1,
            "no note for {src}: {:?}",
            script.notes
        );
        assert!(script.notes[0].contains("(dropped)"), "{:?}", script.notes);
        let got = evaluate(&script, 500.0, 2000.0);
        assert_eq!(got.len(), base.len());
        for (g, b) in got.iter().zip(&base) {
            assert_eq!((g.place_ms, g.gain), (b.place_ms, b.gain), "{src}");
        }
    }
}
