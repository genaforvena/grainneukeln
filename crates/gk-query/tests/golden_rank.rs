//! Oracle comparison: the Rust ranking against `tests/reference/gk_query_rank_golden.json`, which
//! `tests/reference/make_gk_query_rank_reference.py` wrote from Python `youtube/search.py`.
//!
//! Tolerance (fixed before the comparison, see the generator docstring): strings, None, integers and
//! `_rank` are exact; every float (score) must match within an absolute 1e-12. A failing case
//! names its group, index and metric. Never loosen the tolerance to make a case pass.

use gk_query::ranking::{
    entry_score, normalize_url, rank_entries, variant_adjustment, video_id_of, Entry,
};
use serde_json::Value;

const FLOAT_ABS: f64 = 1e-12;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/gk_query_rank_golden.json"
    );
    let text = std::fs::read_to_string(path).expect("golden file present");
    serde_json::from_str(&text).expect("golden is JSON")
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn to_entry(v: &Value) -> Option<Entry> {
    if v.is_null() {
        return None;
    }
    Some(Entry {
        url: v.get("url").and_then(opt_str),
        id: v.get("id").and_then(opt_str),
        title: v.get("title").and_then(opt_str),
        channel: v.get("channel").and_then(opt_str),
        uploader: v.get("uploader").and_then(opt_str),
        duration: v.get("duration").and_then(Value::as_f64),
        view_count: v.get("view_count").and_then(Value::as_u64),
    })
}

fn check_float(
    group: &str,
    idx: usize,
    metric: &str,
    got: f64,
    want: f64,
    failures: &mut Vec<String>,
) {
    if (got - want).abs() > FLOAT_ABS {
        failures.push(format!(
            "{group}[{idx}] {metric}: got {got:?}, want {want:?}"
        ));
    }
}

#[test]
fn variant_adjustment_matches_python() {
    let g = golden();
    let mut failures = Vec::new();
    let cases = g["cases"]["variant_adjustment"].as_array().unwrap();
    for (i, c) in cases.iter().enumerate() {
        let got = variant_adjustment(
            c["title"].as_str().unwrap(),
            c["query_lc"].as_str().unwrap(),
        );
        check_float(
            "variant_adjustment",
            i,
            "out",
            got,
            c["out"].as_f64().unwrap(),
            &mut failures,
        );
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(cases.len(), 60);
}

#[test]
fn entry_score_matches_python() {
    let g = golden();
    let entries: Vec<Option<Entry>> = g["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(to_entry)
        .collect();
    let mut failures = Vec::new();
    let cases = g["cases"]["entry_score"].as_array().unwrap();
    for (i, c) in cases.iter().enumerate() {
        let e = entries[c["entry"].as_u64().unwrap() as usize].as_ref();
        let Some(e) = e else {
            failures.push(format!("entry_score[{i}]: golden points at a null entry"));
            continue;
        };
        // Python None artist/title: every use in `_title_score` and `_channel_score` is a truthiness
        // test (`if artist`, `if not title`), so None and "" behave the same.
        let artist = c["artist"].as_str().unwrap_or("");
        let title = c["title"].as_str().unwrap_or("");
        let query = c["query"].as_str().unwrap();
        let rank = c["orig_rank"].as_u64().unwrap() as usize;
        let got = entry_score(e, artist, title, query, rank);
        check_float(
            "entry_score",
            i,
            "out",
            got,
            c["out"].as_f64().unwrap(),
            &mut failures,
        );
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn normalize_url_and_video_id_match_python() {
    let g = golden();
    let mut failures = Vec::new();
    for (i, c) in g["cases"]["normalize_url"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let want = c["out"].as_str().map(str::to_string);
        let got = normalize_url(c["in"].as_str().unwrap());
        if got != want {
            failures.push(format!(
                "normalize_url[{i}] {:?}: got {got:?}, want {want:?}",
                c["in"]
            ));
        }
    }
    for (i, c) in g["cases"]["video_id_of"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let want = c["out"].as_str().map(str::to_string);
        let got = video_id_of(c["in"].as_str().unwrap());
        if got != want {
            failures.push(format!(
                "video_id_of[{i}] {:?}: got {got:?}, want {want:?}",
                c["in"]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn rank_entries_matches_python() {
    let g = golden();
    let entries: Vec<Option<Entry>> = g["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(to_entry)
        .collect();
    let mut failures = Vec::new();
    let cases = g["cases"]["rank_entries"].as_array().unwrap();
    for (i, c) in cases.iter().enumerate() {
        // Python None query: `_norm(None)` and `parse_query(None)` both act as the empty string.
        let query = c["query"].as_str().unwrap_or("");
        let want = c["out"].as_array().unwrap();
        let got = rank_entries(&entries, query);
        if got.len() != want.len() {
            failures.push(format!(
                "rank_entries[{i}] len: got {}, want {}",
                got.len(),
                want.len()
            ));
            continue;
        }
        for (j, (r, w)) in got.iter().zip(want).enumerate() {
            let tag = format!("rank_entries[{i}][{j}]");
            if r.url != w["url"].as_str().unwrap() {
                failures.push(format!("{tag} url: got {:?}", r.url));
            }
            if r.title != w["title"].as_str().unwrap() {
                failures.push(format!("{tag} title: got {:?}", r.title));
            }
            if r.channel != w["channel"].as_str().unwrap() {
                failures.push(format!("{tag} channel: got {:?}", r.channel));
            }
            if r.duration != w["duration"].as_f64() {
                failures.push(format!("{tag} duration: got {:?}", r.duration));
            }
            if r.view_count != w["view_count"].as_u64() {
                failures.push(format!("{tag} view_count: got {:?}", r.view_count));
            }
            if r.rank as u64 != w["_rank"].as_u64().unwrap() {
                failures.push(format!("{tag} _rank: got {}", r.rank));
            }
            check_float(
                "rank_entries",
                i * 100 + j,
                "score",
                r.score,
                w["score"].as_f64().unwrap(),
                &mut failures,
            );
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
