//! The crash-record recipe against the oracle's Python golden (`tests/reference/crash_record_golden.json`, the
//! `recipes` map from `make_crash_record_reference.py`). Exact string equality for each config. Read-only on the golden.

use gk_tui::recipe::{config_to_recipe, Channel, RecipeConfig};
use serde_json::Value;

fn golden_recipes() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/crash_record_golden.json"
    );
    let text = std::fs::read_to_string(path).expect("oracle golden is present");
    let g: Value = serde_json::from_str(&text).expect("golden is JSON");
    g["recipes"].clone()
}

fn named(low: i64, high: i64) -> Channel {
    Channel {
        low_pass: low,
        high_pass: high,
        bypass: false,
    }
}

#[test]
fn every_recipe_case_matches_the_python_golden_exactly() {
    let g = golden_recipes();
    let cases: Vec<(&str, RecipeConfig)> = vec![
        ("rw_default", RecipeConfig::default()),
        (
            "rw_window_and_speed",
            RecipeConfig {
                window_divider: 1,
                sample_speed: 0.5,
                speed: 2.0,
                ..Default::default()
            },
        ),
        (
            "rw_named_band_and_seed",
            RecipeConfig {
                channels: vec![named(200, 4000)],
                seed: Some(7),
                ..Default::default()
            },
        ),
        (
            "q_euclid",
            RecipeConfig {
                mode: "q".into(),
                euclid_k: 5,
                euclid_n: 12,
                fill: false,
                fill_gain_db: -3.0,
                ..Default::default()
            },
        ),
        (
            "q_pattern_cycle_acc",
            RecipeConfig {
                mode: "q".into(),
                pattern: Some(vec![true, false, true, false]),
                pattern_label: Some("clave32".into()),
                cycle_beats: Some(2.0),
                accents: vec![0.0, -6.0],
                ..Default::default()
            },
        ),
        (
            "q_pattern_no_label",
            RecipeConfig {
                mode: "q".into(),
                pattern: Some(vec![true, false, false, true]),
                cycle_beats: Some(1.0),
                ..Default::default()
            },
        ),
        (
            "poly_streams",
            RecipeConfig {
                mode: "poly".into(),
                streams: Some("2,2,3".into()),
                ..Default::default()
            },
        ),
        (
            "lib_policy",
            RecipeConfig {
                mode: "lib".into(),
                lib_policy: "contrast".into(),
                lib_clusters: 4,
                ..Default::default()
            },
        ),
        (
            "snap_swing",
            RecipeConfig {
                snap: true,
                swing: 66.0,
                ..Default::default()
            },
        ),
    ];
    assert_eq!(
        cases.len(),
        g.as_object().unwrap().len(),
        "every golden case is covered"
    );
    for (name, cfg) in cases {
        assert_eq!(
            Value::String(config_to_recipe(&cfg)),
            g[name],
            "recipe for {name}"
        );
    }
}
