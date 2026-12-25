//! Golden edit lists and per-grain band overrides for ranged `band` (seam 5). The TSV in
//! tests/reference was written from the rules in docs/language.md ("Ranges" -> `band`
//! precedence and the operator table), not from gk-lang. A red run is a regression.
//!
//! The TSV has no note column, so the no-selection note and the whole-statement drops are
//! pinned here too.

use gk_lang::{evaluate_with_band, parse, Band};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_ranges_band_golden.tsv");

struct Row<'a> {
    script: &'a str,
    beat_ms: f64,
    total_ms: f64,
    place_ms: i64,
    src_ms: i64,
    len_ms: i64,
    override_band: &'a str,
    render_band: &'a str,
}

fn rows() -> Vec<Row<'static>> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 8, "golden columns in {l:?}");
            Row {
                script: f[0],
                beat_ms: f[1].parse().unwrap(),
                total_ms: f[2].parse().unwrap(),
                place_ms: f[3].parse().unwrap(),
                src_ms: f[4].parse().unwrap(),
                len_ms: f[5].parse().unwrap(),
                override_band: f[6],
                render_band: f[7],
            }
        })
        .collect()
}

fn fmt_band(b: Option<Band>) -> String {
    match b {
        None => "none".to_string(),
        Some(b) => format!("{} {}", b.low, b.high),
    }
}

fn fmt_override(b: Option<Option<Band>>) -> String {
    match b {
        None => "none".to_string(),
        Some(None) => "raw".to_string(),
        Some(Some(b)) => fmt_band(Some(b)),
    }
}

#[test]
fn ranged_band_overrides_match_the_reference_golden() {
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
        let ((got, notes), band) = evaluate_with_band(&parse(script), beat_ms, total_ms, &[]);
        assert_eq!(
            got.len(),
            want.len(),
            "grain count for `{script}` at {total_ms} ms; notes {notes:?}"
        );
        let got_band = fmt_band(band);
        for (e, r) in got.iter().zip(want) {
            assert_eq!(e.place_ms, r.place_ms, "place, `{script}`");
            assert_eq!(e.source_ms, Some(r.src_ms), "source, `{script}`");
            assert_eq!(e.len_ms, r.len_ms, "len, `{script}`");
            assert_eq!(
                fmt_override(e.band),
                r.override_band,
                "override at {}, `{script}`",
                e.place_ms
            );
            assert_eq!(got_band, r.render_band, "render band, `{script}`");
            checked += 1;
        }
        start = end;
    }
    assert_eq!(checked, 276, "golden rows read");
}

#[test]
fn a_ranged_band_selecting_no_grains_notes_and_changes_nothing() {
    // grid 4 places at 0, 2040, 4080, 6120, 8160, 10200; @ 7s..8s is [7140, 8160), which
    // starts after 6120 and ends before 8160 (exclusive), so it selects none.
    let script = parse("grid 4 | band 300 4000 @ 7s..8s");
    let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
    assert_eq!(edits.len(), 6);
    assert_eq!(band, None);
    assert!(edits.iter().all(|e| e.band.is_none()), "{edits:?}");
    assert!(
        notes.iter().any(|n| n.contains("(statement 2)")
            && n.contains("no grains start in that range, so it changes nothing")),
        "{notes:?}"
    );

    // `band raw @` selecting no grains also leaves the grain as "no override", not `Some(None)`.
    let script = parse("grid 4 | band raw @ 7s..8s");
    let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
    assert_eq!(edits.len(), 6);
    assert_eq!(band, None);
    assert!(edits.iter().all(|e| e.band.is_none()), "{edits:?}");
    assert!(
        notes.iter().any(|n| n.contains("(statement 2)")
            && n.contains("no grains start in that range, so it changes nothing")),
        "{notes:?}"
    );

    // Empty list before the placement: the ranged band notes and does not set the render band.
    let script = parse("band 300 4000 @ 0..25 | grid 1");
    let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
    assert_eq!(edits.len(), 24);
    assert_eq!(band, None);
    assert!(edits.iter().all(|e| e.band.is_none()), "{edits:?}");
    assert!(
        notes.iter().any(|n| n.contains("(statement 1)")
            && n.contains("no grains start in that range, so it changes nothing")),
        "{notes:?}"
    );
}

#[test]
fn bad_or_misused_band_range_drops_the_whole_statement() {
    let base = evaluate_with_band(&parse("grid 1"), 510.0, 12000.0, &[]);
    assert_eq!(base.0 .0.len(), 24);

    // A bad range drops the whole `band` statement: it never falls back to the render-wide
    // band and never sets overrides on the whole track.
    for (src, expected) in [
        ("grid 1 | band 300 4000 @ 50..25", "start is after its end"),
        ("grid 1 | band 300 4000 @ 50..50", "range is empty"),
        ("grid 1 | band raw @ 0s..30s", "outside the track"),
    ] {
        let script = parse(src);
        assert!(script.notes.is_empty(), "{src}: {:?}", script.notes);
        let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits, base.0 .0, "{src}");
        assert_eq!(band, None, "{src}");
        assert!(edits.iter().all(|e| e.band.is_none()), "{src}: {edits:?}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains(expected) && n.contains("(dropped)")),
            "{src}: {notes:?}"
        );
    }

    // `from` on `band` is refused when parsing: the whole statement is gone with a note and the
    // earlier placement is untouched (no override, no render band).
    let script = parse("pat tresillo | band 300 4000 @ 0..25 from 50..75");
    assert_eq!(
        script.statements.len(),
        1,
        "only the tresillo statement survives"
    );
    assert!(
        script
            .notes
            .iter()
            .any(|n| n.contains("from applies only to") && n.contains("(dropped)")),
        "{:?}",
        script.notes
    );
    let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
    assert_eq!(edits.len(), 36, "{notes:?}");
    assert_eq!(band, None);
    assert!(edits.iter().all(|e| e.band.is_none()), "{edits:?}");
}
