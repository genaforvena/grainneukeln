//! Oracle comparison: the scoring half of Python `youtube/search.py` against
//! `tests/reference/youtube_scoring_golden.json`, written by `tests/reference/make_youtube_scoring_reference.py`
//! from the Python functions. Tolerance: scores within 1e-9 absolute; ordering, strings, urls, durations and
//! view counts exact. An empty string or JSON null maps to Python's falsy/None. Owned by oracle; never edit
//! the golden to match Rust.

use gk_youtube::score::{
    channel_score, duration_score, entry_score, norm, rank_entries, similarity, title_score,
    variant_adjustment, Entry,
};
use serde_json::Value;
use std::path::PathBuf;

const TOL: f64 = 1e-9;

fn golden() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/youtube_scoring_golden.json");
    let text = std::fs::read_to_string(&path).expect("golden present");
    serde_json::from_str(&text).expect("golden is JSON")
}

fn section<'a>(g: &'a Value, name: &str) -> &'a Vec<Value> {
    g[name]
        .as_array()
        .unwrap_or_else(|| panic!("section {name} missing"))
}

/// Python falsy/None string -> Rust None; any other string -> Some.
fn opt(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

/// Python `str or ""`: None and "" both become the empty string.
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn entry_from(v: &Value) -> Entry {
    let f = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|x| !x.is_empty())
            .map(String::from)
    };
    Entry {
        url: f("url"),
        id: f("id"),
        title: f("title"),
        channel: f("channel"),
        uploader: f("uploader"),
        duration: v.get("duration").and_then(Value::as_f64),
        view_count: v.get("view_count").and_then(Value::as_u64),
    }
}

fn close(got: f64, want: f64, what: &str) {
    assert!(
        (got - want).abs() <= TOL,
        "{}: got {:?}, want {:?} (diff {})",
        what,
        got,
        want,
        (got - want).abs()
    );
}

#[test]
fn norm_matches_python_golden() {
    let g = golden();
    let cs = section(&g, "norm");
    assert_eq!(cs.len(), 14);
    for c in cs {
        assert_eq!(
            norm(s(&c["input"])),
            c["output"].as_str().unwrap(),
            "_norm({})",
            c["input"]
        );
    }
}

#[test]
fn similarity_matches_python_golden() {
    let g = golden();
    for c in section(&g, "similarity") {
        let inp = c["input"].as_array().unwrap();
        close(
            similarity(s(&inp[0]), s(&inp[1])),
            c["output"].as_f64().unwrap(),
            &format!("_similarity({})", c["input"]),
        );
    }
}

#[test]
fn title_score_matches_python_golden() {
    let g = golden();
    for c in section(&g, "title_score") {
        let inp = c["input"].as_array().unwrap();
        close(
            title_score(s(&inp[0]), opt(&inp[1]), opt(&inp[2])),
            c["output"].as_f64().unwrap(),
            &format!("_title_score({})", c["input"]),
        );
    }
}

#[test]
fn channel_score_matches_python_golden() {
    let g = golden();
    for c in section(&g, "channel_score") {
        let inp = c["input"].as_array().unwrap();
        close(
            channel_score(&entry_from(&inp[0]), opt(&inp[1])),
            c["output"].as_f64().unwrap(),
            &format!("_channel_score({})", c["input"]),
        );
    }
}

#[test]
fn duration_score_matches_python_golden() {
    let g = golden();
    for c in section(&g, "duration_score") {
        close(
            duration_score(c["input"].as_f64()),
            c["output"].as_f64().unwrap(),
            &format!("_duration_score({})", c["input"]),
        );
    }
}

#[test]
fn variant_adjustment_matches_python_golden() {
    let g = golden();
    for c in section(&g, "variant_adjustment") {
        let inp = c["input"].as_array().unwrap();
        close(
            variant_adjustment(s(&inp[0]), s(&inp[1])),
            c["output"].as_f64().unwrap(),
            &format!("_variant_adjustment({})", c["input"]),
        );
    }
}

#[test]
fn entry_score_matches_python_golden() {
    let g = golden();
    for c in section(&g, "entry_score") {
        let i = &c["input"];
        let got = entry_score(
            &entry_from(&i["entry"]),
            opt(&i["artist"]),
            opt(&i["title"]),
            s(&i["query"]),
            i["rank"].as_u64().unwrap() as usize,
        );
        close(
            got,
            c["output"].as_f64().unwrap(),
            &format!("_entry_score({i})"),
        );
    }
}

#[test]
fn rank_entries_matches_python_golden() {
    let g = golden();
    for fx in section(&g, "rank_entries") {
        let name = fx["name"].as_str().unwrap();
        let entries: Vec<Option<Entry>> = fx["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                if e.is_null() {
                    None
                } else {
                    Some(entry_from(e))
                }
            })
            .collect();
        let got = rank_entries(&entries, s(&fx["query"]));
        let want = fx["output"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name}: result count");
        for (i, (r, w)) in got.iter().zip(want).enumerate() {
            let ctx = format!("{name}[{i}]");
            assert_eq!(r.url, s(&w["url"]), "{ctx} url");
            assert_eq!(r.title, s(&w["title"]), "{ctx} title");
            assert_eq!(r.channel, s(&w["channel"]), "{ctx} channel");
            assert_eq!(r.duration, w["duration"].as_f64(), "{ctx} duration");
            assert_eq!(r.view_count, w["view_count"].as_u64(), "{ctx} view_count");
            assert_eq!(r.rank as u64, w["_rank"].as_u64().unwrap(), "{ctx} _rank");
            close(
                r.score,
                w["score"].as_f64().unwrap(),
                &format!("{ctx} score"),
            );
        }
    }
}
