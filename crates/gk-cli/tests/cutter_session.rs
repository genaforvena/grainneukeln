//! The interactive cutter session (`gk cut`, Python `sample_cut_tool.py` `run()`): stdin
//! commands in, Python's printed text out. Runs the real binary on a checked-in WAV.

use std::io::Write;
use std::process::{Command, Stdio};

fn run_session(stdin_text: &str, dest: &std::path::Path) -> (String, String, bool) {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/float32_mono_44100.wav"
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("cut")
        .arg(fixture)
        .arg(dest)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gk cut");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_text.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        out.status.success(),
    )
}

#[test]
fn session_prints_help_then_state_and_cut_lines_and_quits_on_q() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (stdout, stderr, ok) = run_session("l 120\nb 100\ncut\nzz\nq\nl 5\n", &dir);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.starts_with("Usage:\n"), "help first: {stdout}");
    assert!(stdout.contains("Sample length: 120.0\n"));
    assert!(stdout.contains("Saved float32_mono_44100_100_120.0.wav to "));
    // `q` ends the session: the `l 5` after it prints nothing.
    assert!(!stdout.contains("Sample length: 5.0"));
    assert!(dir.join("float32_mono_44100_100_120.0.wav").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn amchelp_prints_the_python_automix_help() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-amchelp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (stdout, stderr, ok) = run_session("amchelp\nq\n", &dir);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.contains("AutoMixer commands:\n  m <mode>: set the mode"));
    assert!(stdout.ends_with("  2: (inside c): band prefix that cuts the band's grains from the src2 file, wrapping modulo its length. Example: amc c 0,250;2:250,15000\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_resets_the_session_and_reports_like_python() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/float32_mono_44100.wav"
    );
    let script = format!("l 120\nload {fixture}\nload /no/such/file.wav\nq\n");
    let (stdout, stderr, ok) = run_session(&script, &dir);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.contains(&format!("Loaded file: {fixture}\n")));
    assert!(stdout.contains(&format!("File loaded from {fixture}\n")));
    // Python prints the missing-file message and changes nothing.
    assert!(stdout.contains("File doesn't exist\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unported_commands_are_reported_on_stderr_not_dropped() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-unported-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (stdout, stderr, ok) = run_session("aminf\naminf\nam\nplot\namc l 100\nq\n", &dir);
    // Python flip_self_feed: toggles and prints the new value.
    assert!(stdout.contains("Self feed: True\nSelf feed: False\n"));
    assert!(ok);
    assert!(stderr.contains("UNSUPPORTED: `am` is not available in cut"));
    assert!(stderr.contains("UNSUPPORTED: `plot` is not available in cut"));
    assert!(stderr.contains("UNSUPPORTED: amc is not available in cut; use gk SRC DIR amc ..."));
    assert!(!stderr.contains("parity-matrix"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `info` block after a load matches Python `SampleCutter` byte for byte (oracle golden, from
/// `tests/reference/make_cutter_load_reference.py`). Only the `File path` line is skipped: the golden
/// was made with the path relative to the repository root, and this test passes an absolute path.
#[test]
fn info_after_load_matches_python_golden_bytes() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (stdout, stderr, ok) = run_session("info\nq\n", &dir);
    assert!(ok, "stderr: {stderr}");
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cutter_load_info_golden.txt"
    ))
    .unwrap();
    let block = &stdout[stdout.find("File path:").expect("info block")..];
    let want: Vec<&str> = golden.lines().skip(1).collect();
    let got: Vec<&str> = block.lines().skip(1).take(want.len()).collect();
    assert_eq!(got, want, "info after load differs from the Python golden");
}

/// `aminf` toggles the self-feed flag and prints it, as Python `flip_self_feed` does (oracle golden
/// `tests/reference/cutter_aminf_golden.txt`), and `info` then reports the same flag.
#[test]
fn aminf_toggles_match_python_golden_and_info_reports_it() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-aminf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (stdout, stderr, ok) = run_session("aminf\naminf\naminf\nq\n", &dir);
    assert!(ok, "stderr: {stderr}");
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cutter_aminf_golden.txt"
    ))
    .unwrap();
    let got: Vec<&str> = stdout
        .lines()
        .filter(|l| l.starts_with("Self feed: "))
        .collect();
    let want: Vec<&str> = golden.lines().collect();
    assert_eq!(got, want);
    let (stdout, stderr, ok) = run_session("aminf\ninfo\nq\n", &dir);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.ends_with("Self feed enabled: True\n"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cut_to_a_missing_directory_says_so_and_exits_non_zero() {
    let dir = std::env::temp_dir().join(format!("gk-cutter-nodir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (_stdout, stderr, ok) = run_session("cut\nq\n", &dir);
    assert!(!ok, "a save that could not be written must exit non-zero");
    assert!(
        stderr.contains("no such directory") && !stderr.contains("Io("),
        "a person must see the directory is missing, got: {stderr}"
    );
}
