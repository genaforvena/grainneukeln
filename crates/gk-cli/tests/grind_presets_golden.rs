//! Parity row 177 (Sasha Vnov grind batches): the ported `SASHA_VNOV_B` table equals the oracle's golden for
//! `scripts/grinds/sasha_vnov_grind.sh`, label by label and token by token. The golden is the shell's PARAMS
//! table as the oracle reads it; the Rust side is `gk_cli::grind_presets::SASHA_VNOV_B`.

use gk_cli::grind_presets::SASHA_VNOV_B;

#[test]
fn sasha_vnov_b_matches_the_oracle_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!(
        "{root}/tests/reference/sasha_grind_presets_golden.json"
    ))
    .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let batch = &golden["sasha_vnov_grind"];
    let entries = batch["entries"].as_array().expect("entries");
    assert_eq!(batch["count"].as_u64(), Some(25));
    assert_eq!(SASHA_VNOV_B.len(), entries.len(), "same number of renders");
    for (i, (ported, want)) in SASHA_VNOV_B.iter().zip(entries).enumerate() {
        let want_label = want["label"].as_str().expect("label");
        let want_tokens: Vec<&str> = want["amc_tokens"]
            .as_array()
            .expect("amc_tokens")
            .iter()
            .map(|t| t.as_str().expect("token"))
            .collect();
        assert_eq!(ported.0, want_label, "row {i} label");
        assert_eq!(
            ported.1.split_whitespace().collect::<Vec<_>>(),
            want_tokens,
            "row {i} ({want_label}) tokens"
        );
    }
}
