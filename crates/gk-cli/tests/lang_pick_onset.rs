//! `pick onset` from the command line moves grains to the source's onsets. It was a silent no-op: `gk -e`
//! and `gk run` passed an empty onset list, so `grid 2 | pick onset` wrote the same grains as `grid 2`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Run `gk -e SCRIPT SRC OUT --dump-grains LOG` on the reference click track and return the grain log.
fn grain_log(script: &str, tag: &str) -> String {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src: PathBuf = manifest.join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-pick-onset-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the test directory");
    let out = dir.join("out.wav");
    let log = dir.join("grains.log");
    let status = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .status()
        .expect("run gk -e");
    assert!(status.success(), "gk -e {script:?} failed");
    let text = std::fs::read_to_string(&log).expect("read the grain log");
    let _ = std::fs::remove_dir_all(&dir);
    text
}

#[test]
fn pick_onset_from_the_cli_moves_the_grains() {
    let plain = grain_log("grid 2", "plain");
    let picked = grain_log("grid 2 | pick onset", "onset");
    assert!(!plain.is_empty(), "grid 2 placed no grains");
    assert_eq!(
        plain.lines().count(),
        picked.lines().count(),
        "pick onset must not add or drop grains"
    );
    assert_ne!(
        plain, picked,
        "pick onset left every grain at its own source time: the CLI passed no onsets"
    );
}

#[test]
fn pick_onset_inside_a_mix_layer_moves_the_grains() {
    let plain = grain_log("mix \"pat tresillo\"", "mix-plain");
    let picked = grain_log("mix \"pat tresillo | pick onset\"", "mix-onset");
    assert!(!plain.is_empty(), "the mix layer placed no grains");
    assert_eq!(
        plain.lines().count(),
        picked.lines().count(),
        "pick onset inside mix must not add or drop grains"
    );
    assert_ne!(
        plain, picked,
        "pick onset inside a mix layer was a silent no-op: onsets were not detected recursively"
    );
}
