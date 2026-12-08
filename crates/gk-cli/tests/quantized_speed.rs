//! `amc m q … s <x>` applies the whole-track speed to the finished mix, as Python `AutoMixerRunner.run` does for
//! every mode. `s 2` halves the length of the same render; per-grain `ss` with `m q` is covered by the golden test in gk-cli/tests/mq_ss_golden.rs.

use std::path::{Path, PathBuf};
use std::process::Command;

fn render(extra: &[&str], tag: &str) -> (std::process::ExitStatus, Option<PathBuf>, PathBuf) {
    let cli = Path::new(env!("CARGO_BIN_EXE_grainneukeln-cli"));
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let dir = std::env::temp_dir().join(format!("gk-q-speed-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut cmd = Command::new(cli);
    cmd.arg("--seed").arg("7").arg(&src).arg(&dir);
    cmd.args(["amc", "m", "q", "ek", "3", "en", "8"]);
    cmd.args(extra);
    let status = cmd.status().expect("the CLI runs");
    let out = std::fs::read_dir(&dir).ok().and_then(|d| {
        d.flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == "wav"))
    });
    (status, out, dir)
}

#[test]
fn whole_track_speed_two_halves_an_m_q_render() {
    let (s1, plain, dir1) = render(&[], "plain");
    assert!(s1.success());
    let (s2, fast, dir2) = render(&["s", "2"], "fast");
    assert!(s2.success(), "amc m q with s must run, not refuse");
    let a = gk_audio::read_wav(plain.expect("plain output")).unwrap();
    let b = gk_audio::read_wav(fast.expect("fast output")).unwrap();
    let _ = std::fs::remove_dir_all(&dir1);
    let _ = std::fs::remove_dir_all(&dir2);
    let ratio = b.samples.len() as f64 / a.samples.len() as f64;
    assert!(
        (ratio - 0.5).abs() < 0.05,
        "s 2 should halve the length; got ratio {ratio}"
    );
}

#[test]
fn per_grain_speed_with_m_q_renders() {
    let (status, out, dir) = render(&["ss", "2"], "ss");
    assert!(status.success(), "amc m q with ss must run, not refuse");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.is_some());
}
