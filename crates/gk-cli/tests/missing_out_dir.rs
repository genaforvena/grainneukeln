//! An output under a directory that cannot be created says which directory failed, not just
//! "permission denied" on the file (novice finding #1004, 2026-12-09).

use std::process::Command;

#[test]
fn unmakeable_output_directory_is_named_in_the_error() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/float32_mono_44100.wav"
    );
    // A file sits where the directory should be, so create_dir_all fails on every platform.
    let base = std::env::temp_dir().join(format!("gk-missing-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let out_path = blocker.join("out.wav");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg(source)
        .arg(&out_path)
        .arg("amc")
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "the directory {} could not be created",
            blocker.display()
        )),
        "stderr does not name the directory: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
