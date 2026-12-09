//! Parity rows 182-184 (grind tokens): the three gong graft recipes (golden `gong_grind_presets_golden.json`,
//! recipes 12-14) are accepted by the release `gk amc` when rendered on their real stereo primary. The earlier
//! refusals came from rendering them on the mono probe fixture, not from a Rust gap.
//!
//! Ignored by default: each render takes about 200-235 s on the debug build.
//! Run: `cargo test -p gk-cli --test grind_token_probe -- --ignored --nocapture`.
//! A missing primary clip panics with "UNKNOWN", never passes.

use std::path::{Path, PathBuf};
use std::process::Command;

const GOLDEN: &str = "tests/reference/gong_grind_presets_golden.json";
const RECIPES: [usize; 3] = [12, 13, 14];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn recipe(index: usize) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(repo_root().join(GOLDEN))
        .unwrap_or_else(|e| panic!("UNKNOWN: cannot read {GOLDEN}: {e}"));
    let golden: serde_json::Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("UNKNOWN: {GOLDEN} is not JSON: {e}"));
    let entry = &golden["recipes"][index];
    let source = entry["source"]
        .as_str()
        .unwrap_or_else(|| panic!("UNKNOWN: recipe {index} has no source"))
        .to_string();
    let tokens = entry["amc_tokens"]
        .as_array()
        .unwrap_or_else(|| panic!("UNKNOWN: recipe {index} has no amc_tokens"))
        .iter()
        .map(|t| t.as_str().expect("token is a string").to_string())
        .collect();
    (source, tokens)
}

#[test]
#[ignore = "about 200-235 s per recipe on the debug build: run with --ignored"]
fn gong_graft_tokens_render_on_their_stereo_primary() {
    let out_dir: PathBuf =
        std::env::temp_dir().join(format!("gk-grind-probe-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).expect("temp dir");
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    for index in RECIPES {
        let (source, tokens) = recipe(index);
        let primary = repo_root().join(format!("downloads/ethnic/gong/full/{source}.wav"));
        assert!(
            primary.is_file(),
            "UNKNOWN: primary clip missing for recipe {index}: {}",
            primary.display()
        );
        // The `src2` token is repo-relative, so gk runs from the repo root.
        let recipe_out = out_dir.join(format!("r{index}"));
        std::fs::create_dir_all(&recipe_out).expect("recipe out dir");
        let status = Command::new(cli)
            .current_dir(repo_root())
            .arg(&primary)
            .arg(&recipe_out)
            .arg("amc")
            .args(&tokens)
            .status()
            .expect("run gk");
        assert!(
            status.success(),
            "recipe {index} ({source}) exited with {status}"
        );
        let wrote = std::fs::read_dir(&recipe_out)
            .expect("read out dir")
            .filter_map(Result::ok)
            .count();
        assert!(wrote > 0, "recipe {index} wrote no output file");
    }
    let _ = std::fs::remove_dir_all(&out_dir);
}
