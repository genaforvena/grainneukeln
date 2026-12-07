//! Oracle comparison: the pure functions of Python `youtube/search.py` against
//! `tests/reference/youtube_pure_golden.json`, which `tests/reference/make_youtube_reference.py` writes by
//! calling the Python functions. Tolerance: exact equality; JSON `null` is `None`. A JSON `null` input
//! is passed to Rust as `""`, which the Python `None` input matches for every function here (checked by
//! the golden itself). Owned by oracle; never edit the golden to match Rust.

use gk_youtube::{
    format_duration, format_views, is_local_path, is_url, normalize_url, parse_query, video_id_of,
};
use serde_json::Value;
use std::path::PathBuf;

fn golden() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/youtube_pure_golden.json");
    let text = std::fs::read_to_string(&path).expect("golden present");
    serde_json::from_str(&text).expect("golden is JSON")
}

fn cases<'a>(g: &'a Value, section: &str) -> &'a Vec<Value> {
    g[section]
        .as_array()
        .unwrap_or_else(|| panic!("section {section} missing"))
}

fn str_input(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

#[test]
fn parse_query_matches_python_golden() {
    let g = golden();
    let cs = cases(&g, "parse_query");
    assert_eq!(cs.len(), 24);
    for c in cs {
        let got = parse_query(str_input(&c["input"]));
        let want = (opt_str(&c["output"][0]), opt_str(&c["output"][1]));
        assert_eq!(got, want, "parse_query({})", c["input"]);
    }
}

#[test]
fn is_url_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "is_url") {
        assert_eq!(
            is_url(str_input(&c["input"])),
            c["output"].as_bool().unwrap(),
            "is_url({})",
            c["input"]
        );
    }
}

#[test]
fn is_local_path_matches_python_golden() {
    let g = golden();
    let cs = cases(&g, "is_local_path");
    assert_eq!(cs.len(), 18);
    for c in cs {
        assert_eq!(
            is_local_path(str_input(&c["input"])),
            c["output"].as_bool().unwrap(),
            "is_local_path({})",
            c["input"]
        );
    }
}

#[test]
fn video_id_of_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "video_id_of") {
        assert_eq!(
            video_id_of(str_input(&c["input"])),
            opt_str(&c["output"]),
            "video_id_of({})",
            c["input"]
        );
    }
}

#[test]
fn normalize_url_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "normalize_url") {
        assert_eq!(
            normalize_url(str_input(&c["input"])),
            opt_str(&c["output"]),
            "normalize_url({})",
            c["input"]
        );
    }
}

#[test]
fn format_duration_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "format_duration") {
        let input = c["input"].as_f64();
        assert_eq!(
            format_duration(input),
            c["output"].as_str().unwrap(),
            "format_duration({})",
            c["input"]
        );
    }
}

#[test]
fn format_views_matches_python_golden() {
    let g = golden();
    for c in cases(&g, "format_views") {
        let input = c["input"].as_u64();
        assert_eq!(
            format_views(input),
            c["output"].as_str().unwrap(),
            "format_views({})",
            c["input"]
        );
    }
}
