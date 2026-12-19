//! A command-line argument that is not valid UTF-8 is refused with exit 2, not a Rust panic.

#[cfg(unix)]
#[test]
fn non_utf8_argument_is_refused_cleanly() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::process::Command;

    let dir = std::env::temp_dir().join(format!("gk-argv-utf8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let bad = OsString::from_vec(b"grid 1\xff".to_vec());
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg(&bad)
        .arg(dir.join("src.wav"))
        .arg(dir.join("out.wav"))
        .output()
        .expect("the CLI runs");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("argument 2 is not valid UTF-8") && stderr.contains("grid 1\u{fffd}"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("panicked"), "stderr: {stderr}");
    assert!(!dir.join("out.wav").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
