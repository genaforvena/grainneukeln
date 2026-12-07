//! Parity row 183 (World grind), the deterministic part of `scripts/grinds/world_grind.sh`: which manifest rows
//! are excluded by declaration, which pattern each clip takes (current pairing first, harvest-time grid only as
//! the fallback) and the amc line with its cksum seed. Expected seeds were computed with the shell's `cksum`
//! (`printf '%s' SLUG | cksum | cut -d' ' -f1`, then `% 9000 + 1000`). The rendering, ffprobe and verify steps
//! are not ported here (row 183 stays todo).

use gk_cli::grind_presets::{posix_cksum, world_plan, WorldClip, WorldPlan, WORLD_PATTERN_TABLE};

fn clip(slug: &str, tradition: &str, harvest: &str) -> WorldClip {
    WorldClip {
        slug: slug.into(),
        tradition: tradition.into(),
        harvest_pattern: harvest.into(),
        quarantined: false,
        speech_verdict: None,
    }
}

#[test]
fn posix_cksum_matches_the_shell_cksum() {
    // Vectors from `printf '%s' ... | cksum` on this host: the CRC field of each.
    assert_eq!(posix_cksum(b""), 4_294_967_295);
    assert_eq!(posix_cksum(b"123456789"), 930_766_865);
    assert_eq!(posix_cksum(b"abc"), 1_219_131_554);
    assert_eq!(posix_cksum(b"gnawa-x"), 4_284_209_960);
    assert_eq!(posix_cksum(b"euclid-slug"), 3_942_258_847);
}

#[test]
fn quarantined_and_measured_speech_are_excluded_music_is_not() {
    let mut q = clip("q1", "gnawa", "gnawa");
    q.quarantined = true;
    assert_eq!(
        world_plan(&q, WORLD_PATTERN_TABLE),
        WorldPlan::Excluded { slug: "q1".into() }
    );

    let mut s = clip("s1", "gnawa", "gnawa");
    s.speech_verdict = Some("speech".into());
    assert_eq!(
        world_plan(&s, WORLD_PATTERN_TABLE),
        WorldPlan::Excluded { slug: "s1".into() }
    );

    let mut m = clip("m1", "gnawa", "gnawa");
    m.speech_verdict = Some("music".into());
    assert!(matches!(
        world_plan(&m, WORLD_PATTERN_TABLE),
        WorldPlan::Grind { .. }
    ));
}

#[test]
fn current_pairing_beats_the_harvest_time_grid() {
    // fado was repointed to habanera in the table; the manifest still names its old grid.
    let c = clip("gnawa-x", "fado", "aksak7");
    assert_eq!(
        world_plan(&c, WORLD_PATTERN_TABLE),
        WorldPlan::Grind {
            slug: "gnawa-x".into(),
            pattern: "habanera".into(),
            amc: "m q pat habanera snap s 0.95 env 12 seed 3960".into(),
        }
    );
}

#[test]
fn a_tradition_missing_from_the_table_falls_back_to_the_harvest_grid() {
    let c = clip("gnawa-x", "nowhere", "aksak7");
    match world_plan(&c, WORLD_PATTERN_TABLE) {
        WorldPlan::Grind { pattern, amc, .. } => {
            assert_eq!(pattern, "aksak7");
            assert_eq!(amc, "m q pat aksak7 snap s 0.95 env 12 seed 3960");
        }
        other => panic!("expected a grind, got {other:?}"),
    }
}

#[test]
fn euclid_names_no_pat_at_all() {
    let c = clip("euclid-slug", "joik", "euclid");
    assert_eq!(
        world_plan(&c, WORLD_PATTERN_TABLE),
        WorldPlan::Grind {
            slug: "euclid-slug".into(),
            pattern: "euclid".into(),
            amc: "m q snap s 0.95 env 12 seed 7847".into(),
        }
    );
}
