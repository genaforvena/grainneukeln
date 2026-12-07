//! Oracle comparison: the network-free surface against `tests/reference/gk_query_golden.json`, written
//! by `tests/reference/make_gk_query_reference.py` from Python `youtube/search.py` (yt_dlp stubbed).
//!
//! Tolerance (fixed before the comparison, see the generator docstring): strings, None and
//! booleans are exact; floats must match within an absolute 1e-12. A Python `None` input is passed as
//! `""`: every Python use of those inputs is a truthiness test or `or`, so the two agree (the golden
//! records them, and a mismatch names its case).

use gk_query::ranking::{channel_score, duration_score, title_score};
use gk_query::similarity::similarity;
use gk_query::{
    format_duration, format_result_line, format_views, is_local_path, is_url, parse_query,
};
use serde_json::Value;

const FLOAT_ABS: f64 = 1e-12;

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/gk_query_golden.json"
    );
    let text = std::fs::read_to_string(path).expect("golden file present");
    serde_json::from_str(&text).expect("golden is JSON")
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn cases<'a>(g: &'a Value, name: &str) -> &'a Vec<Value> {
    g["cases"][name]
        .as_array()
        .unwrap_or_else(|| panic!("golden group {name}"))
}

#[test]
fn bool_and_parse_surface_matches_python() {
    let g = golden();
    let mut failures = Vec::new();
    for (i, c) in cases(&g, "is_url").iter().enumerate() {
        let got = is_url(c["in"].as_str().unwrap_or(""));
        if Some(got) != c["out"].as_bool() {
            failures.push(format!("is_url[{i}] {:?}: got {got}", c["in"]));
        }
    }
    for (i, c) in cases(&g, "is_local_path").iter().enumerate() {
        let got = is_local_path(c["in"].as_str().unwrap_or(""));
        if Some(got) != c["out"].as_bool() {
            failures.push(format!("is_local_path[{i}] {:?}: got {got}", c["in"]));
        }
    }
    for (i, c) in cases(&g, "parse_query").iter().enumerate() {
        let (a, t) = parse_query(c["in"].as_str().unwrap_or(""));
        let want: Vec<Option<String>> = c["out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().map(str::to_string))
            .collect();
        if want != vec![a.clone(), t.clone()] {
            failures.push(format!(
                "parse_query[{i}] {:?}: got ({a:?}, {t:?}), want {want:?}",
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
fn score_surface_matches_python() {
    let g = golden();
    let mut failures = Vec::new();
    let check = |group: &str, i: usize, got: f64, want: f64, f: &mut Vec<String>| {
        if (got - want).abs() > FLOAT_ABS {
            f.push(format!("{group}[{i}]: got {got:?}, want {want:?}"));
        }
    };
    for (i, c) in cases(&g, "similarity").iter().enumerate() {
        let got = similarity(s(c, "a"), s(c, "b"));
        check(
            "similarity",
            i,
            got,
            c["out"].as_f64().unwrap(),
            &mut failures,
        );
    }
    for (i, c) in cases(&g, "title_score").iter().enumerate() {
        let got = title_score(s(c, "entry_title"), s(c, "artist"), s(c, "title"));
        check(
            "title_score",
            i,
            got,
            c["out"].as_f64().unwrap(),
            &mut failures,
        );
    }
    for (i, c) in cases(&g, "channel_score").iter().enumerate() {
        let got = channel_score(s(c, "channel"), s(c, "uploader"), s(c, "artist"));
        check(
            "channel_score",
            i,
            got,
            c["out"].as_f64().unwrap(),
            &mut failures,
        );
    }
    for (i, c) in cases(&g, "duration_score").iter().enumerate() {
        let got = duration_score(c["in"].as_f64());
        check(
            "duration_score",
            i,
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
fn format_surface_matches_python() {
    let g = golden();
    let mut failures = Vec::new();
    for (i, c) in cases(&g, "format_duration").iter().enumerate() {
        let got = format_duration(c["in"].as_f64());
        if got != s(c, "out") {
            failures.push(format!("format_duration[{i}] {:?}: got {got:?}", c["in"]));
        }
    }
    for (i, c) in cases(&g, "format_views").iter().enumerate() {
        let got = format_views(c["in"].as_u64());
        if got != s(c, "out") {
            failures.push(format!("format_views[{i}] {:?}: got {got:?}", c["in"]));
        }
    }
    for (i, c) in cases(&g, "format_result_line").iter().enumerate() {
        let idx = c["idx"].as_u64().map(|n| n as usize);
        let got = format_result_line(
            s(c, "title"),
            s(c, "channel"),
            c["duration"].as_f64(),
            c["view_count"].as_u64(),
            idx,
        );
        if got != s(c, "out") {
            failures.push(format!(
                "format_result_line[{i}]: got {got:?}, want {:?}",
                s(c, "out")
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
