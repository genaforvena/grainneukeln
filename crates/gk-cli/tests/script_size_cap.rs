//! A script file, stdin script or REPL line larger than `MAX_SCRIPT_BYTES` is refused with exit 2
//! before the source is resolved or any output is written, instead of buffering an unlimited
//! media file or `/dev/zero` until memory runs out.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-script-cap-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn oversized_sparse(path: &Path) {
    let file = File::create(path).expect("create oversized script");
    file.set_len(gk_cli::lang::MAX_SCRIPT_BYTES as u64 + 1)
        .expect("size oversized script");
}

#[test]
fn a_script_file_over_the_cap_is_refused_before_source_or_output() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("file");
    let script = dir.join("huge.bin");
    oversized_sparse(&script);
    let out = dir.join("out.wav");

    let run = Command::new(cli)
        .current_dir(&dir)
        .arg("run")
        .arg(&script)
        .args(["missing-source.wav"])
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("cannot read script")
            && stderr.contains("the script is larger than 16 MiB"),
        "stderr: {stderr}"
    );
    assert!(!out.exists() && !dir.join("out.mp3").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stdin_script_over_the_cap_is_refused_in_run_and_record() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("stdin");
    let oversized = dir.join("huge.bin");
    oversized_sparse(&oversized);

    for (tag, args) in [
        ("run", vec!["run", "-", "missing-source.wav"]),
        ("record", vec!["--record", "1", "-e", "-"]),
    ] {
        let out = dir.join(format!("{tag}.wav"));
        let input = File::open(&oversized).expect("open oversized input");
        let run = Command::new(cli)
            .current_dir(&dir)
            .args(&args)
            .arg(&out)
            .stdin(Stdio::from(input))
            .output()
            .expect("the CLI runs");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "{tag}: stderr: {stderr}");
        assert!(
            stderr.contains("cannot read the script from stdin")
                && stderr.contains("the script is larger than 16 MiB"),
            "{tag}: stderr: {stderr}"
        );
        assert!(
            !out.exists() && !dir.join(format!("{tag}.mp3")).exists(),
            "{tag}: nothing written"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_repl_line_over_the_cap_is_refused() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("repl");
    let oversized = dir.join("huge.bin");
    oversized_sparse(&oversized);
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let outdir = dir.join("takes");
    let input = File::open(&oversized).expect("open oversized input");

    let run = Command::new(cli)
        .arg("repl")
        .arg(&source)
        .arg(&outdir)
        .stdin(Stdio::from(input))
        .output()
        .expect("the CLI runs");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("cannot read the script line")
            && stderr.contains("the line is larger than 16 MiB"),
        "stderr: {stderr}"
    );
    if outdir.exists() {
        assert_eq!(
            std::fs::read_dir(&outdir).expect("read takes").count(),
            0,
            "no take written"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
