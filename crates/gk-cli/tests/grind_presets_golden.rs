//! Parity row 177 (Sasha Vnov grind batches): the ported preset tables equal the oracle's golden for the three
//! scripts, label by label and token by token. The golden is the shell's PARAMS table as the oracle reads it;
//! the Rust side is `gk_cli::grind_presets`.

use gk_cli::grind_presets::{SASHA_DONTBESAD, SASHA_VNOV_B, SASHA_VNOV_C};

fn check(golden: &serde_json::Value, batch_name: &str, ported: &[(&str, &str)]) {
    let batch = &golden[batch_name];
    let entries = batch["entries"].as_array().expect("entries");
    assert_eq!(batch["count"].as_u64(), Some(25), "{batch_name} count");
    assert_eq!(
        ported.len(),
        entries.len(),
        "{batch_name}: same number of renders"
    );
    for (i, (got, want)) in ported.iter().zip(entries).enumerate() {
        let want_label = want["label"].as_str().expect("label");
        let want_tokens: Vec<&str> = want["amc_tokens"]
            .as_array()
            .expect("amc_tokens")
            .iter()
            .map(|t| t.as_str().expect("token"))
            .collect();
        assert_eq!(got.0, want_label, "{batch_name} row {i} label");
        assert_eq!(
            got.1.split_whitespace().collect::<Vec<_>>(),
            want_tokens,
            "{batch_name} row {i} ({want_label}) tokens"
        );
    }
}

#[test]
fn sasha_presets_match_the_oracle_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!(
        "{root}/tests/reference/sasha_grind_presets_golden.json"
    ))
    .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    check(&golden, "sasha_vnov_grind", SASHA_VNOV_B);
    check(&golden, "sasha_vnov_c_grind", SASHA_VNOV_C);
    check(&golden, "sasha_dontbesad_grind", SASHA_DONTBESAD);
}

#[test]
fn gong_and_ethnic_recipes_match_the_oracle_golden() {
    use gk_cli::grind_presets::{ETHNIC, GONG};
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    for (file, ported) in [
        ("gong_grind_presets_golden.json", GONG),
        ("ethnic_grind_presets_golden.json", ETHNIC),
    ] {
        let text = std::fs::read_to_string(format!("{root}/tests/reference/{file}"))
            .expect("golden is committed");
        let golden: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let recipes = golden["recipes"].as_array().expect("recipes");
        assert_eq!(
            golden["count"].as_u64(),
            Some(recipes.len() as u64),
            "{file} count"
        );
        assert_eq!(
            ported.len(),
            recipes.len(),
            "{file}: same number of recipes"
        );
        for (i, (got, want)) in ported.iter().zip(recipes).enumerate() {
            assert_eq!(
                got.0,
                want["slug"].as_str().expect("slug"),
                "{file} row {i} slug"
            );
            assert_eq!(
                got.1,
                want["source"].as_str().expect("source"),
                "{file} row {i} source"
            );
            let want_tokens: Vec<&str> = want["amc_tokens"]
                .as_array()
                .expect("amc_tokens")
                .iter()
                .map(|t| t.as_str().expect("token"))
                .collect();
            assert_eq!(
                got.2.split_whitespace().collect::<Vec<_>>(),
                want_tokens,
                "{file} row {i} tokens"
            );
        }
    }
}

#[test]
fn obscura_treatments_match_the_oracle_golden() {
    use gk_cli::grind_presets::{OBSCURA_GRIND, SC_OBSCURA_GRIND};
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!(
        "{root}/tests/reference/obscura_grind_presets_golden.json"
    ))
    .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let ob = golden["obscura_grind"]["treatments"]
        .as_array()
        .expect("treatments");
    assert_eq!(OBSCURA_GRIND.len(), ob.len(), "obscura_grind count");
    for (i, (got, want)) in OBSCURA_GRIND.iter().zip(ob).enumerate() {
        let tokens: Vec<&str> = want["amc_tokens"]
            .as_array()
            .expect("amc_tokens")
            .iter()
            .map(|t| t.as_str().expect("token"))
            .collect();
        assert_eq!(
            got.0.split_whitespace().collect::<Vec<_>>(),
            tokens,
            "obscura row {i} tokens"
        );
        assert_eq!(
            got.1,
            want["caption"].as_str().expect("caption"),
            "obscura row {i} caption"
        );
        assert_eq!(
            Some(got.2),
            want["feed_ms"].as_i64(),
            "obscura row {i} feed_ms"
        );
    }
    let sc = golden["sc_obscura_grind"]["treatments"]
        .as_array()
        .expect("treatments");
    assert_eq!(SC_OBSCURA_GRIND.len(), sc.len(), "sc_obscura_grind count");
    for (i, (got, want)) in SC_OBSCURA_GRIND.iter().zip(sc).enumerate() {
        let tokens: Vec<&str> = want["amc_tokens"]
            .as_array()
            .expect("amc_tokens")
            .iter()
            .map(|t| t.as_str().expect("token"))
            .collect();
        assert_eq!(
            got.0.split_whitespace().collect::<Vec<_>>(),
            tokens,
            "sc row {i} tokens"
        );
        assert_eq!(
            got.1,
            want["caption"].as_str().expect("caption"),
            "sc row {i} caption"
        );
    }
}

#[test]
fn yycz_segments_and_recipes_match_the_oracle_golden() {
    use gk_cli::grind_presets::{YYCZ_FULL_RECIPES, YYCZ_SEGMENTS};
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |f: &str| -> serde_json::Value {
        let text = std::fs::read_to_string(format!("{root}/tests/reference/{f}"))
            .expect("golden is committed");
        serde_json::from_str(&text).expect("golden is JSON")
    };
    let seg = read("yycz_closed_loop_segments_golden.json");
    let segs = seg["segments"].as_array().expect("segments");
    assert_eq!(YYCZ_SEGMENTS.len(), segs.len(), "yyCZ segments count");
    for (i, (got, want)) in YYCZ_SEGMENTS.iter().zip(segs).enumerate() {
        assert_eq!(
            (got.0, got.1),
            (
                want["start_s"].as_i64().unwrap(),
                want["len_s"].as_i64().unwrap()
            ),
            "segment {i}"
        );
    }
    let rec = read("yycz_full_closed_loop_recipes_golden.json");
    let recs = rec["recipes"].as_array().expect("recipes");
    assert_eq!(YYCZ_FULL_RECIPES.len(), recs.len(), "yyCZ recipes count");
    for (i, (got, want)) in YYCZ_FULL_RECIPES.iter().zip(recs).enumerate() {
        assert_eq!(got.0, want["tick"].as_i64().unwrap(), "recipe {i} tick");
        assert_eq!(got.1, want["line"].as_str().unwrap(), "recipe {i} line");
    }
}

#[test]
fn world_pattern_table_matches_the_oracle_golden() {
    use gk_cli::grind_presets::WORLD_PATTERN_TABLE;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!(
        "{root}/tests/reference/world_pattern_table_golden.tsv"
    ))
    .expect("golden is committed");
    let want: Vec<(&str, &str)> = text
        .lines()
        .map(|line| {
            let mut cols = line.split('\t');
            (
                cols.next().expect("tradition"),
                cols.next().expect("pattern"),
            )
        })
        .collect();
    assert_eq!(WORLD_PATTERN_TABLE.len(), 41, "41 tradition rows");
    assert_eq!(WORLD_PATTERN_TABLE, want.as_slice());
}
