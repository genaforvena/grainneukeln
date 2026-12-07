//! Pins the numpy default_rng draws used by the library mixer to tests/reference/rng_golden.json
//! (oracle, numpy 2.4.6). Exact equality: a pure-Rust PCG64 port must reproduce every value.
//! Unlike the inline copies in npgen.rs, this reads the committed golden file itself.

use gk_mix::npgen::DefaultRng;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/rng_golden.json"
);

fn seed_of(key: &str) -> u64 {
    // keys look like "seed0_n2" or "seed1_m9"
    key.strip_prefix("seed")
        .unwrap()
        .split('_')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn size_of(key: &str) -> u32 {
    // the part after the underscore: "n2", "m9"
    key.split('_').nth(1).unwrap()[1..].parse().unwrap()
}

fn draws(v: &serde_json::Value) -> Vec<u32> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u32)
        .collect()
}

#[test]
fn integers_match_numpy_golden_file() {
    let text = std::fs::read_to_string(GOLDEN).expect("rng golden is committed");
    let v: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let cases = v["integers"].as_object().unwrap();
    assert!(!cases.is_empty());
    for (key, want) in cases {
        let seed = seed_of(key);
        let n = size_of(key);
        let want = draws(want);
        let mut rng = DefaultRng::new(seed);
        let got: Vec<u32> = (0..want.len()).map(|_| rng.integers(n)).collect();
        assert_eq!(got, want, "{key}: integers({n}) seed {seed}");
    }
}

#[test]
fn choice_match_numpy_golden_file() {
    let text = std::fs::read_to_string(GOLDEN).expect("rng golden is committed");
    let v: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let cases = v["choice"].as_object().unwrap();
    assert!(!cases.is_empty());
    for (key, want) in cases {
        let seed = seed_of(key);
        let m = size_of(key);
        let want = draws(want);
        let mut rng = DefaultRng::new(seed);
        let got: Vec<u32> = (0..want.len()).map(|_| rng.choice_index(m)).collect();
        assert_eq!(got, want, "{key}: choice over {m} items, seed {seed}");
    }
}
