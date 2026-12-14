//! A script file given without `run` says how to run it, even when OUT is a `.wav`
//! (novice finding #2285, 2026-12-14: `gk typo.gk a.wav --` answered about DEST_DIR only).

use std::process::Command;

#[test]
fn a_script_file_without_run_points_at_gk_run() {
    let base = std::env::temp_dir().join(format!("gk-script-no-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let script = base.join("typo.gk");
    std::fs::write(&script, b"grid 2\n").expect("script file");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg(&script)
        .args(["a.wav", "--"])
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains("is a gk script") && stderr.contains("gk run"),
        "stderr does not point at gk run: {stderr}"
    );
    assert!(
        !stderr.contains("DEST_DIR"),
        "stderr still starts from DEST_DIR: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_script_file_and_one_file_argument_names_run_with_source_and_out() {
    // `gk typo.gk a.wav`: the second positional is OUT, not DEST_DIR (novice #2297).
    let base = std::env::temp_dir().join(format!("gk-script-no-run-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let script = base.join("typo.gk");
    std::fs::write(&script, b"grid 2\n").expect("script file");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg(&script)
        .arg("a.wav")
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains("gk run") && stderr.contains("a.wav") && stderr.contains("OUT.wav"),
        "the hint does not name the given path as SOURCE and an OUT: {stderr}"
    );
    assert!(
        !stderr.contains("not a directory"),
        "the note contradicts the hint: {stderr}"
    );
    assert!(
        !stderr.contains("DEST_DIR"),
        "stderr starts from DEST_DIR: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
