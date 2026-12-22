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

#[test]
fn a_binary_script_file_or_stdin_says_it_is_not_text() {
    // `gk run take.wav SOURCE OUT` (audio passed where the script belongs) used to print Rust's
    // raw `stream did not contain valid UTF-8`.
    let base = std::env::temp_dir().join(format!("gk-script-binary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let audio = base.join("take.wav");
    std::fs::write(&audio, [0u8, 0xff, 0xfe, 0x80]).expect("binary file");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("run")
        .arg(&audio)
        .args(["a.wav", "out.wav"])
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains("not UTF-8 text") && stderr.contains("pass audio as SOURCE"),
        "binary script error is not named plainly: {stderr}"
    );
    assert!(
        !stderr.contains("stream did not contain valid UTF-8"),
        "raw std error leaked: {stderr}"
    );

    // The same through `-e -`: a binary piped as the script.
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "-", "a.wav", "out.wav"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(&[0u8, 0xff, 0x80])?;
            child.wait_with_output()
        })
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains("the script from stdin") && stderr.contains("not UTF-8 text"),
        "binary stdin script error is not named plainly: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
