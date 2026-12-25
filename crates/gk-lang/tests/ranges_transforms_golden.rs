//! Golden edit lists for ranged transforms (`@ A..B`, seam 3: `pick`, `backwards`,
//! `speed`/`ss`, `snap`, `gain`, `mute`, `mirror`, `slice`). The TSV in tests/reference was
//! written from the rules and worked examples in docs/language.md ("Ranges"), not from gk-lang.
//! A red run is a regression.
//!
//! The no-selection note and ranged `pick onset` are pinned here too, since the TSV has no
//! onset input or note column.

use gk_lang::{evaluate_with_notes, parse};

const GOLDEN: &str = include_str!("../../../tests/reference/gk_lang_ranges_transform_golden.tsv");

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
fn ranged_transforms_match_the_reference_golden() {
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
    assert_eq!(checked, 175, "golden rows read");
}

#[test]
fn ranged_transform_selecting_no_grains_notes_and_changes_nothing() {
    // grid 1 @ 0..25 on the 510 ms / 12000 ms fixture places beats 0..2550 (6 grains);
    // backwards @ 75..100 selects none of them, so it takes no draw and changes no grain.
    let script = parse("grid 1 @ 0..25 | backwards 1 @ 75..100");
    let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
    assert_eq!(
        edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(),
        vec![0, 510, 1020, 1530, 2040, 2550]
    );
    assert!(edits.iter().all(|e| !e.reversed), "{edits:?}");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("no grains start in that range, so it changes nothing")),
        "{notes:?}"
    );
}

#[test]
fn ranged_pick_onset_searches_only_inside_the_range() {
    // slice 100 | grid 1 fill packs 100 ms filled grains every 100 ms over 2000 ms.
    // Range @ 25..50 is [500, 1000). Onsets 100 (outside), 550, 850, 950.
    // Grain 500 -> 550 (550 + 100 <= 1000). Grains 600, 700, 800 -> 850 (850 + 100 <= 1000).
    // Grain 900: only onset at/after 900 is 950, and 950 + 100 > 1000, so it keeps 900.
    let onsets = [100i64, 550, 850, 950];
    let script = parse("slice 100 | grid 1 fill | pick onset @ 25..50");
    let (edits, notes) = evaluate_with_notes(&script, 500.0, 2000.0, &onsets);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(edits.len(), 20);
    let got: Vec<(i64, i64)> = edits
        .iter()
        .map(|e| (e.place_ms, e.source_ms.unwrap()))
        .collect();
    let mut want = Vec::new();
    for p in (0..2000).step_by(100) {
        let src = match p {
            500 => 550,
            600 | 700 | 800 => 850,
            _ => p,
        };
        want.push((p, src));
    }
    assert_eq!(got, want);
}
