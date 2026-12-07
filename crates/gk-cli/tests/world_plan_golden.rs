//! Parity row 183 (World grind, the per-clip decision), against the shell. Oracle, 2026-12-07.
//!
//! `tests/reference/world_plan_golden.tsv` is written by `make_world_plan_reference.sh`, which runs the
//! decision lines of `scripts/grinds/world_grind.sh` (jq select, pairing lookup, amc branch, cksum seed)
//! on a fixture manifest. Each row here is fed to `world_plan` and must match the shell's status, pattern
//! and amc line exactly. The render, ffprobe and verify steps are not compared.

use gk_cli::grind_presets::{world_plan, WorldClip, WorldPlan, WORLD_PATTERN_TABLE};

#[test]
fn world_plan_matches_the_shell_decision_on_the_fixture() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/world_plan_golden.tsv"))
        .expect("golden is committed");
    let mut checked = 0;
    for line in text.lines().filter(|l| !l.is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 8, "8 columns: {line}");
        let (slug, tradition, harvest, quarantined, verdict) =
            (cols[0], cols[1], cols[2], cols[3], cols[4]);
        let (status, pattern, amc) = (cols[5], cols[6], cols[7]);
        let clip = WorldClip {
            slug: slug.into(),
            tradition: tradition.into(),
            harvest_pattern: harvest.into(),
            quarantined: quarantined == "true",
            speech_verdict: (!verdict.is_empty()).then(|| verdict.to_string()),
        };
        let got = world_plan(&clip, WORLD_PATTERN_TABLE);
        let want = match status {
            "EXCLUDED" => WorldPlan::Excluded { slug: slug.into() },
            "GRIND" => WorldPlan::Grind {
                slug: slug.into(),
                pattern: pattern.into(),
                amc: amc.into(),
            },
            other => panic!("unknown status {other}"),
        };
        assert_eq!(got, want, "row {slug}");
        checked += 1;
    }
    assert_eq!(checked, 8, "all fixture rows are compared");
}
