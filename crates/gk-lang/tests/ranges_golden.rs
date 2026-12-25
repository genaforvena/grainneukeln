//! Golden edit lists for ranged placements (`@ A..B`, seam 2: `grid` including `fill`, `euclid`,
//! `pat`, `poly` and `mix`). The TSV in tests/reference was written by hand from the rules in
//! docs/language.md ("Ranges"), not from gk-lang. A red run is a regression.
//!
//! The bad-range drops (`@ 50..25`, empty after snapping, no grid) are asserted here too: a bad
//! range drops the whole statement and must never fall back to the whole track.

use gk_lang::{evaluate, evaluate_with_notes, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_ranges_golden.tsv");

struct Row<'a> {
    script: &'a str,
    total_ms: f64,
    place_ms: i64,
    src_ms: i64,
    reversed: bool,
    len_ms: i64,
    fill_ms: Option<i64>,
}

fn rows() -> Vec<Row<'static>> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Row {
                script: f[0],
                total_ms: f[1].parse().unwrap(),
                place_ms: f[2].parse().unwrap(),
                src_ms: f[3].parse().unwrap(),
                reversed: f[4] == "1",
                len_ms: f[5].parse().unwrap(),
                fill_ms: (f[6] != "-").then(|| f[6].parse().unwrap()),
            }
        })
        .collect()
}

#[test]
fn ranged_placements_match_the_reference_golden() {
    let rows = rows();
    let mut checked = 0;
    let mut start = 0;
    while start < rows.len() {
        let script = rows[start].script;
        let total_ms = rows[start].total_ms;
        let end = start
            + rows[start..]
                .iter()
                .take_while(|r| r.script == script && r.total_ms == total_ms)
                .count();
        let want = &rows[start..end];
        let (got, notes) = evaluate_with_notes(&parse(script), 500.0, total_ms, &[]);
        assert_eq!(
            got.len(),
            want.len(),
            "grain count for `{script}` at {total_ms} ms; notes {notes:?}"
        );
        for (e, r) in got.iter().zip(want) {
            assert_eq!(e.place_ms, r.place_ms, "place, `{script}`");
            assert_eq!(e.source_ms, Some(r.src_ms), "source, `{script}`");
            assert_eq!(e.reversed, r.reversed, "reversed, `{script}`");
            assert_eq!(e.len_ms, r.len_ms, "len, `{script}`");
            assert_eq!(e.fill_ms, r.fill_ms, "fill, `{script}`");
            checked += 1;
        }
        start = end;
    }
    assert_eq!(checked, 60, "golden rows read");
}

#[test]
fn seam_two_part_of_worked_example_a_matches_the_design_log() {
    // docs/language.md worked example A: grid 1 | pat tresillo | grid 4 @ 75..100 on a 510 ms
    // beat, 12000 ms source. The ranged backwards that follows example A is a seam-3 operator
    // and changes no place time, so the 28 places are the seam-2 result. The log lists
    // `place source reversed`; source equals place here and every grain is forward.
    let script = parse("grid 1 | pat tresillo | grid 4 @ 75..100");
    assert!(script.notes.is_empty(), "{:?}", script.notes);
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
    assert!(notes.is_empty(), "{notes:?}");
    let want = [
        0, 383, 765, 1020, 1403, 1785, 2040, 2423, 2805, 3060, 3443, 3825, 4080, 4463, 4845, 5100,
        5483, 5865, 6120, 6503, 6885, 7140, 7523, 7905, 8160, 8543, 8925, 10200,
    ];
    assert_eq!(edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(), want);
    assert!(edits
        .iter()
        .all(|e| e.source_ms == Some(e.place_ms) && !e.reversed));
}

#[test]
fn bad_ranges_drop_the_placement_and_leave_the_list_alone() {
    // grid 1 alone on a 500 ms beat, 2000 ms source.
    let base = vec![0i64, 500, 1000, 1500];

    // Reversed raw edges: never falls back to the whole-track grid 2 (`0, 1000`).
    let script = parse("grid 1 | grid 2 @ 50..25");
    assert!(script.notes.is_empty(), "{:?}", script.notes);
    let (edits, notes) = evaluate_with_notes(&script, 500.0, 2000.0, &[]);
    assert_eq!(edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(), base);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("start is after its end") && n.contains("(dropped)")),
        "{notes:?}"
    );

    // Empty after snapping: 10% of 2000 ms = 200 ms snaps to beat 0, same as 0%.
    let script = parse("grid 1 | grid 2 @ 0..10");
    let (edits, notes) = evaluate_with_notes(&script, 500.0, 2000.0, &[]);
    assert_eq!(edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(), base);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("snaps to an empty range") && n.contains("(dropped)")),
        "{notes:?}"
    );

    // No beat grid: even `@ 0..100` drops on a source with no grid, never runs whole-track.
    // (On such a source the un-ranged grid 2 places nothing either, so the drop is shown by its
    // note and by leaving the list empty.)
    let script = parse("grid 1 | grid 2 @ 0..100");
    assert!(script.notes.is_empty(), "{:?}", script.notes);
    let (edits, notes) = evaluate_with_notes(&script, 0.0, 2000.0, &[]);
    assert!(edits.is_empty(), "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("no beat grid") && n.contains("(dropped)")),
        "{notes:?}"
    );

    // The public `evaluate` (no notes) keeps the same surviving list.
    assert_eq!(
        evaluate(&parse("grid 1 | grid 2 @ 50..25"), 500.0, 2000.0)
            .iter()
            .map(|e| e.place_ms)
            .collect::<Vec<_>>(),
        base
    );
}
