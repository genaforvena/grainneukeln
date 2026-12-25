//! Golden edit lists for `from C..D` material windows (seam 4). The TSV in tests/reference was
//! written from the rules and worked examples in docs/language.md ("Ranges" -> `from`), not from
//! gk-lang. A red run is a regression.
//!
//! The TSV has no onset input or note column, so `from` with `pick onset` and the whole-statement
//! drops (`from` misuse, bad `from`) are pinned here too.

use gk_lang::{evaluate_with_notes, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_ranges_from_golden.tsv");

struct Row<'a> {
    script: &'a str,
    beat_ms: f64,
    total_ms: f64,
    place_ms: i64,
    src_ms: i64,
    reversed: bool,
    len_ms: i64,
    fill_ms: Option<i64>,
    env_pct: i64,
    speed_milli: i64,
    gain: f64,
}

fn rows() -> Vec<Row<'static>> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 11, "golden columns in {l:?}");
            Row {
                script: f[0],
                beat_ms: f[1].parse().unwrap(),
                total_ms: f[2].parse().unwrap(),
                place_ms: f[3].parse().unwrap(),
                src_ms: f[4].parse().unwrap(),
                reversed: f[5] == "1",
                len_ms: f[6].parse().unwrap(),
                fill_ms: (f[7] != "-").then(|| f[7].parse().unwrap()),
                env_pct: f[8].parse().unwrap(),
                speed_milli: f[9].parse().unwrap(),
                gain: f[10].parse().unwrap(),
            }
        })
        .collect()
}

#[test]
fn from_material_windows_match_the_reference_golden() {
    let rows = rows();
    let mut checked = 0;
    let mut start = 0;
    while start < rows.len() {
        let script = rows[start].script;
        let beat_ms = rows[start].beat_ms;
        let total_ms = rows[start].total_ms;
        let end = start
            + rows[start..]
                .iter()
                .take_while(|r| {
                    r.script == script && r.beat_ms == beat_ms && r.total_ms == total_ms
                })
                .count();
        let want = &rows[start..end];
        let (got, notes) = evaluate_with_notes(&parse(script), beat_ms, total_ms, &[]);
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
            assert_eq!(e.env_pct, r.env_pct, "env, `{script}`");
            assert_eq!(e.speed_milli, r.speed_milli, "speed, `{script}`");
            assert_eq!(e.gain, r.gain, "gain, `{script}`");
            checked += 1;
        }
        start = end;
    }
    assert_eq!(checked, 306, "golden rows read");
}

#[test]
fn from_pick_onset_searches_only_inside_the_material_window() {
    // Fixture beat 510 ms, total 12000 ms. @ 25..50 is [3060, 6120), from 50..75 is
    // [6120, 9180). Onsets 5500 (inside @ but outside from), 7000 and 9000 (inside from).
    // Every in-range grain searches from max(its own source, 6120), so all six land on 7000.
    // Grains outside @ keep their source time.
    let onsets = [5500i64, 7000, 9000];
    let script = parse("grid 1 | pick onset @ 25..50 from 50..75");
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(edits.len(), 24);
    for e in &edits {
        let want = if (3060..6120).contains(&e.place_ms) {
            7000
        } else {
            e.place_ms
        };
        assert_eq!(e.source_ms, Some(want), "place {}", e.place_ms);
    }

    // A filled grain needs `o + len_ms <= D` (6630 here, not the track end). Grain length is one
    // beat (510 ms), so onset 6400 fails 6400 + 510 <= 6630; onset 6120 passes.
    let onsets = [6400i64];
    let script = parse("grid 1 fill | pick onset @ 25..50 from 50..55");
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
    for e in edits.iter().filter(|e| (3060..6120).contains(&e.place_ms)) {
        assert_eq!(e.source_ms, Some(e.place_ms), "place {}", e.place_ms);
    }
    assert!(
        notes
            .iter()
            .any(|n| n.contains("range 6120..6630 ms") && n.contains("keep their own source times")),
        "{notes:?}"
    );

    let onsets = [6120i64, 6400];
    let script = parse("grid 1 fill | pick onset @ 25..50 from 50..55");
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
    assert!(notes.is_empty(), "{notes:?}");
    for e in edits.iter().filter(|e| (3060..6120).contains(&e.place_ms)) {
        assert_eq!(e.source_ms, Some(6120), "place {}", e.place_ms);
    }

    // A grain whose source is already past D keeps it (search starts at max(source, C) > D).
    let onsets = [6500i64];
    let script = parse("grid 1 @ 0..25 from 75..100 | pick onset @ 0..25 from 50..55");
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
    assert_eq!(edits.len(), 6);
    for e in &edits {
        assert_eq!(e.source_ms, Some(9180 + e.place_ms), "place {}", e.place_ms);
    }
    assert!(
        notes
            .iter()
            .any(|n| n.contains("range 6120..6630 ms") && n.contains("keep their own source times")),
        "{notes:?}"
    );
}

#[test]
fn bad_or_misused_from_drops_the_whole_statement() {
    // `pat tresillo | grid 1 @ 0..25 from ...`: a bad `from` drops the grid statement and leaves
    // the tresillo list alone, never falling back to the whole-track `grid 1`.
    let base = evaluate_with_notes(&parse("pat tresillo"), 510.0, 12000.0, &[]).0;
    assert_eq!(base.len(), 36);
    for (src, expected) in [
        (
            "pat tresillo | grid 1 @ 0..25 from 50..150",
            "outside the track",
        ),
        (
            "pat tresillo | grid 1 @ 0..25 from 75..50",
            "start is after its end",
        ),
        (
            "pat tresillo | grid 1 @ 0..25 from 50..50",
            "range is empty",
        ),
    ] {
        let script = parse(src);
        assert!(script.notes.is_empty(), "{src}: {:?}", script.notes);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits, base, "{src}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains(expected) && n.contains("(dropped)")),
            "{src}: {notes:?}"
        );
    }

    // `from` misuse is refused when parsing: the whole statement is gone with a note, and the
    // earlier placements are untouched.
    for (src, expected) in [
        (
            "pat tresillo | backwards 0.5 @ 0..25 from 50..75",
            "from applies only to",
        ),
        (
            "pat tresillo | mix \"pat tresillo\" @ 0..25 from 50..75",
            "put from inside the quoted script of mix",
        ),
        (
            "pat tresillo | grid 1 from 50..75",
            "from needs a range before it",
        ),
    ] {
        let script = parse(src);
        assert_eq!(
            script.statements.len(),
            1,
            "{src}: only the tresillo statement should survive, kept {:?}",
            script.statements.iter().map(|s| &s.op).collect::<Vec<_>>()
        );
        assert!(
            script
                .notes
                .iter()
                .any(|n| n.contains(expected) && n.contains("(dropped)")),
            "{src}: {:?}",
            script.notes
        );
        let (edits, _) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits, base, "{src}");
    }
}
