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

#[test]
fn an_over_cap_mix_line_in_the_repl_is_refused_and_the_session_continues() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("repl-mix-cap");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let outdir = dir.join("takes");
    // A mix line under the 16 MiB line cap whose inner script pushes the total past the
    // statement cap: it must be refused like any other over-cap script, without ending the
    // session, and the next valid line still writes take 001.
    let bad = format!(
        "mix \"{}grid 2\"",
        "mirror|".repeat(gk_lang::MAX_SCRIPT_STATEMENTS)
    );
    let mut child = Command::new(cli)
        .arg("repl")
        .arg(&source)
        .arg(&outdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    {
        use std::io::Write;
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(format!("{bad}\ngrid 2\n").as_bytes())
            .expect("write repl lines");
    }
    let run = child.wait_with_output().expect("wait");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains("more than 100000 statements"),
        "stderr: {stderr}"
    );
    let names: Vec<String> = std::fs::read_dir(&outdir)
        .expect("read takes")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().any(|n| n == "001.wav"), "takes: {names:?}");
    assert!(names.iter().any(|n| n == "001.mp3"), "takes: {names:?}");
    assert!(
        !names.iter().any(|n| n.starts_with("002")),
        "takes: {names:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_script_over_the_statement_cap_is_refused_before_source_or_output() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("statements");
    let script_text = format!(
        "{}{}",
        "mirror|".repeat(gk_lang::MAX_SCRIPT_STATEMENTS),
        "mirror"
    );
    let script = dir.join("many.gk");
    std::fs::write(&script, &script_text).expect("write many-statement script");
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
        stderr.contains("more than 100000 statements"),
        "stderr: {stderr}"
    );
    assert!(!out.exists() && !dir.join("out.mp3").exists());

    // `--record` refuses the line from stdin before opening the mic.
    let mut child = Command::new(cli)
        .current_dir(&dir)
        .args(["--record", "1", "-e", "-"])
        .arg(&out)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    {
        use std::io::Write;
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(script_text.as_bytes())
            .expect("write script");
    }
    let recorded = child.wait_with_output().expect("wait");
    let stderr = String::from_utf8_lossy(&recorded.stderr);
    assert_eq!(recorded.status.code(), Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("more than 100000 statements"),
        "stderr: {stderr}"
    );
    assert!(!out.exists() && !dir.join("out.mp3").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_long_dropped_statement_note_is_bounded_but_still_names_the_operator() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir("note-cap");
    let script = dir.join("long-bad.gk");
    std::fs::write(&script, format!("bogus {}\n", "a".repeat(200_000))).expect("script");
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
        stderr.len() <= 16 * 1024,
        "note echoed the whole statement ({} bytes)",
        stderr.len()
    );
    assert!(stderr.contains("note: 'bogus aaa"), "stderr: {stderr}");
    assert!(
        stderr.contains("unknown operator 'bogus' (dropped)"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("bytes omitted"), "stderr: {stderr}");
    assert!(!out.exists() && !dir.join("out.mp3").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
