//! The CLI's `amc` export is levelled as Python's `_save_mix` and `engine.run` level it: `normalize_loudness`
//! caps the peak at -1 dBFS. On the seam 2 click render (seed 7) the peak binds, and the Python render
//! `tests/reference/seam2_click_120bpm_22050.wav` gives peak 29204 of 32768 (-1.0 dBFS) with a 1.32 dB lift.

use std::path::Path;
use std::process::Command;

#[test]
fn a_grind_export_is_peak_levelled_to_minus_one_dbfs() {
    let cli = Path::new(env!("CARGO_BIN_EXE_grainneukeln-cli"));
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let dir = std::env::temp_dir().join(format!("gk-grind-level-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(cli)
        .arg("--seed")
        .arg("7")
        .arg(&src)
        .arg(&dir)
        .args(["amc", "m", "rw", "l", "510", "w", "2"])
        .status()
        .expect("the CLI runs");
    assert!(status.success());
    let out = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "wav"))
        .unwrap();
    let audio = gk_audio::read_wav(&out).unwrap();
    let peak = audio
        .samples
        .iter()
        .fold(0.0_f64, |m, s| m.max((*s as f64).abs()));
    let peak_db = 20.0 * peak.log10();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        (peak_db - (-1.0)).abs() < 0.05,
        "peak {peak_db} dBFS, Python levels this render to -1.0"
    );
}
