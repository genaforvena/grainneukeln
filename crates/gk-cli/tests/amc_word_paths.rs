//! A path named `amc` is a path, not the removed `amc` command line: a script, output or grain-log
//! word that happens to equal `amc` must render normally, while `gk amc ...` still names its removal.

use std::path::{Path, PathBuf};
use std::process::Command;

fn gk(cwd: &Path, args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("the CLI runs")
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav")
        .canonicalize()
        .expect("click fixture")
}

#[test]
fn script_output_and_log_named_amc_render_normally() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-amc-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = fixture();
    let src_bytes = std::fs::read(&src).expect("read fixture");
    std::fs::write(dir.join("song.wav"), &src_bytes).expect("copy source");
    std::fs::write(dir.join("amc"), "grid 1\n").expect("script named amc");

    // Script file word `amc`.
    let run = gk(
        &dir,
        &[
            "run".as_ref(),
            "amc".as_ref(),
            "song.wav".as_ref(),
            "out.wav".as_ref(),
        ],
    );
    assert!(
        run.status.success(),
        "script named amc: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(dir.join("out.wav").exists() && dir.join("out.mp3").exists());

    // Output word `amc`.
    let run = gk(
        &dir,
        &[
            "-e".as_ref(),
            "grid 1".as_ref(),
            "song.wav".as_ref(),
            "amc".as_ref(),
        ],
    );
    assert!(
        run.status.success(),
        "output named amc: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(dir.join("amc.wav").exists() && dir.join("amc.mp3").exists());

    // Grain-log word `amc`.
    let run = gk(
        &dir,
        &[
            "-e".as_ref(),
            "grid 1".as_ref(),
            "song.wav".as_ref(),
            "out2.wav".as_ref(),
            "--dump-grains".as_ref(),
            "amc".as_ref(),
        ],
    );
    assert!(
        run.status.success(),
        "grain log named amc: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let log = std::fs::read_to_string(dir.join("amc")).expect("log written");
    assert!(!log.trim().is_empty(), "grain log has rows");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn amc_command_word_still_names_its_removal() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-amc-cmd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = gk(
        &dir,
        &["amc".as_ref(), "song.wav".as_ref(), "out.wav".as_ref()],
    );
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "refused: {err}");
    assert!(err.contains("amc command line was removed"), "{err}");
    for args in [
        [
            "--low-memory".as_ref(),
            "amc".as_ref(),
            "song.wav".as_ref(),
            "out.wav".as_ref(),
        ]
        .as_slice(),
        ["--low-memory".as_ref(), "cut".as_ref(), "song.wav".as_ref()].as_slice(),
        ["cut".as_ref(), "song.wav".as_ref()].as_slice(),
    ] {
        let run = gk(&dir, args);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "{args:?}: refused: {err}");
        let want = if args.contains(&"cut".as_ref()) {
            "interactive cutter was removed"
        } else {
            "amc command line was removed"
        };
        assert!(err.contains(want), "{args:?}: {err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
