//! Golden per-grain gains for the `gain R` operator (tests/reference/gk_lang_gain_golden.tsv,
//! written by the Rust generator `oracle-lang-goldens gain` (tests/reference/rust-oracle/src/bin/lang_goldens.rs) from the rule in docs/language.md,
//! not from gk-lang): setter last wins, invalid gain leaves the list unchanged, an inner `mix`
//! gain scales only that layer, a gain after `mix` scales all grains, and `gain` before a
//! placement in a quoted script is a no-op.

use gk_lang::{evaluate, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_gain_golden.tsv");

#[test]
fn gain_matches_the_reference_golden() {
    let rows: Vec<(&str, i64, f64)> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 3, "three columns: {l}");
            (f[0], f[1].parse().unwrap(), f[2].parse().unwrap())
        })
        .collect();
    let scripts: Vec<&str> = {
        let mut seen: Vec<&str> = Vec::new();
        for (script, _, _) in &rows {
            if !seen.contains(script) {
                seen.push(script);
            }
        }
        seen
    };
    assert_eq!(scripts.len(), 7, "golden scripts");
    let mut checked = 0;
    for script in scripts {
        let got = evaluate(&parse(script), 500.0, 2000.0);
        let want: Vec<&(&str, i64, f64)> = rows.iter().filter(|r| r.0 == script).collect();
        assert_eq!(got.len(), want.len(), "grain count for `{script}`");
        for (e, (_, place, gain)) in got.iter().zip(want) {
            assert_eq!((e.place_ms, e.gain), (*place, *gain), "`{script}`");
            checked += 1;
        }
    }
    assert_eq!(checked, 63, "golden rows read");
}

#[test]
fn gain_moves_no_other_field_of_the_list() {
    // The documented property: gain is only a per-grain level, so the edits are the same as the
    // plain tresillo apart from `gain`.
    let plain = evaluate(&parse("grid 1 | pat tresillo"), 500.0, 2000.0);
    let gained = evaluate(&parse("grid 1 | pat tresillo | gain 0.5"), 500.0, 2000.0);
    assert_eq!(plain.len(), gained.len());
    for (p, g) in plain.iter().zip(&gained) {
        assert_eq!(
            (
                p.place_ms,
                p.source_ms,
                p.reversed,
                p.len_ms,
                p.env_pct,
                p.fill_ms,
                p.speed_milli,
                p.accent_db,
            ),
            (
                g.place_ms,
                g.source_ms,
                g.reversed,
                g.len_ms,
                g.env_pct,
                g.fill_ms,
                g.speed_milli,
                g.accent_db,
            )
        );
        assert_eq!(p.gain, 1.0);
        assert_eq!(g.gain, 0.5);
    }
}

#[test]
fn an_invalid_gain_is_dropped_with_a_note_and_the_list_is_unchanged() {
    let base = evaluate(&parse("grid 1 | pat tresillo"), 500.0, 2000.0);
    for bad in [
        "gain 0",
        "gain -1",
        "gain 0.5 0.5",
        "gain",
        "gain x",
        "gain inf",
        "gain NaN",
    ] {
        let script = format!("grid 1 | pat tresillo | {bad}");
        let parsed = parse(&script);
        assert_eq!(
            parsed.notes.len(),
            1,
            "no note for `{script}`: {:?}",
            parsed.notes
        );
        assert!(
            parsed.notes[0].contains("(dropped)"),
            "not dropped for `{script}`: {:?}",
            parsed.notes
        );
        let got = evaluate(&parsed, 500.0, 2000.0);
        assert_eq!(got, base, "`{script}` must leave the list unchanged");
    }
}
