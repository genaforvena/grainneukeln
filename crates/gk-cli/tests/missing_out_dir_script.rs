//! The script form (`gk -e`) names the directory it could not create, as the amc form does
//! (novice finding #1004, 2026-12-09; the script path was still saying only "permission denied").

use std::process::Command;

#[test]
fn script_output_under_an_unmakeable_directory_names_the_directory() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    // A file sits where the directory should be, so create_dir_all fails on every platform.
    let base = std::env::temp_dir().join(format!("gk-script-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let out_path = blocker.join("out.wav");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2", source])
        .arg(&out_path)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a file, not a folder; remove it or choose another path",
            blocker.display()
        )),
        "stderr does not say the blocking file is not a folder: {stderr}"
    );
    assert!(!stderr.contains("os error"), "raw errno in: {stderr}");
    assert!(!stderr.contains("File exists"), "raw errno in: {stderr}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_grain_log_under_a_file_says_the_file_is_not_a_folder() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let base = std::env::temp_dir().join(format!("gk-log-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let log = blocker.join("grains.tsv");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2", source])
        .arg(base.join("out.wav"))
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a file, not a folder; remove it or choose another path",
            blocker.display()
        )),
        "stderr does not say the blocking file is not a folder: {stderr}"
    );
    assert!(
        !base.join("out.wav").exists() && !base.join("out.mp3").exists(),
        "no audio is written when the grain log path is blocked: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
