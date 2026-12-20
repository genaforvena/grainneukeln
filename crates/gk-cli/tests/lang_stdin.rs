//! `gk -e - SOURCE OUT` and `gk run - SOURCE OUT` read the script from stdin and write OUT, the same as the
//! script given on the command line.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

/// Runs `gk ARGS` with `script` on stdin; returns (exit success, stderr, OUT bytes if written).
fn run_with_stdin(
    args: &[&str],
    script: &[u8],
    src: &Path,
    out: &Path,
) -> (bool, String, Option<Vec<u8>>) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let mut child = Command::new(cli)
        .args(args)
        .arg(src)
        .arg(out)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(script)
        .expect("write the script");
    let run = child.wait_with_output().expect("the run ends");
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    (run.status.success(), stderr, std::fs::read(out).ok())
}

#[test]
fn dash_e_reads_the_script_from_stdin() {
    let dir = std::env::temp_dir().join(format!("gk-stdin-e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let (ok, stderr, bytes) = run_with_stdin(&["-e", "-"], b"seed 1 | grid 2\n", &src, &out);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "gk -e - exits 0: {stderr}");
    assert!(bytes.is_some(), "gk -e - writes OUT: {stderr}");
}

#[test]
fn run_dash_reads_the_script_from_stdin() {
    let dir = std::env::temp_dir().join(format!("gk-stdin-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let (ok, stderr, bytes) = run_with_stdin(&["run", "-"], b"seed 1 | grid 2\n", &src, &out);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "gk run - exits 0: {stderr}");
    assert!(bytes.is_some(), "gk run - writes OUT: {stderr}");
}

/// A NUL byte is valid UTF-8 but not script text: before this guard `grid 2\0` was reported as
/// `grid needs a whole number of beats, not '2'`, hiding the damaged file. A script file or
/// stdin script is refused with exit 2 naming the line; a REPL line is dropped like bad UTF-8
/// and the session goes on.
#[test]
fn a_nul_byte_in_a_script_is_refused_as_text_naming_its_line() {
    let dir = std::env::temp_dir().join(format!("gk-nul-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);

    let script_file = dir.join("nul.gk");
    std::fs::write(&script_file, b"seed 1 | grid 2\npick random\0\n").expect("NUL script");
    let file_out = dir.join("file.wav");
    let file_run = Command::new(Path::new(env!("CARGO_BIN_EXE_gk")))
        .arg("run")
        .arg(&script_file)
        .arg(&src)
        .arg(&file_out)
        .output()
        .expect("the CLI runs");
    let file_err = String::from_utf8_lossy(&file_run.stderr).into_owned();
    assert_eq!(file_run.status.code(), Some(2), "{file_err}");
    assert!(
        file_err.contains("NUL byte on line 2"),
        "names the line: {file_err}"
    );
    assert!(!file_out.exists(), "writes nothing: {file_err}");

    let stdin_out = dir.join("stdin.wav");
    let (ok, stdin_err, bytes) = run_with_stdin(
        &["-e", "-"],
        b"seed 1 | grid 2\npick random\0\n",
        &src,
        &stdin_out,
    );
    assert!(!ok, "stdin NUL script is refused: {stdin_err}");
    assert!(
        stdin_err.contains("NUL byte on line 2"),
        "names the line: {stdin_err}"
    );
    assert!(bytes.is_none(), "writes nothing: {stdin_err}");

    // A lone CR is a line ending too (gk-lang normalize_newlines), so the NUL is on line 2.
    let cr_file = dir.join("cr.gk");
    std::fs::write(&cr_file, b"seed 1\rpick random\0\r").expect("CR NUL script");
    let cr_out = dir.join("cr.wav");
    let cr_run = Command::new(Path::new(env!("CARGO_BIN_EXE_gk")))
        .arg("run")
        .arg(&cr_file)
        .arg(&src)
        .arg(&cr_out)
        .output()
        .expect("the CLI runs");
    let cr_err = String::from_utf8_lossy(&cr_run.stderr).into_owned();
    assert_eq!(cr_run.status.code(), Some(2), "{cr_err}");
    assert!(
        cr_err.contains("NUL byte on line 2"),
        "CR-only line endings name line 2: {cr_err}"
    );
    assert!(!cr_out.exists(), "writes nothing: {cr_err}");

    let expr_cr_out = dir.join("expr_cr.wav");
    let (expr_cr_ok, expr_cr_err, expr_cr_bytes) =
        run_with_stdin(&["-e", "-"], b"seed 1\rpick random\0\r", &src, &expr_cr_out);
    assert!(
        !expr_cr_ok,
        "CR-only stdin script is refused: {expr_cr_err}"
    );
    assert!(
        expr_cr_err.contains("NUL byte on line 2"),
        "CR-only -e - names line 2: {expr_cr_err}"
    );
    assert!(expr_cr_bytes.is_none(), "writes nothing: {expr_cr_err}");

    let repl_dir = dir.join("takes");
    let mut child = Command::new(Path::new(env!("CARGO_BIN_EXE_gk")))
        .arg("repl")
        .arg(&src)
        .arg(&repl_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"grid 2\0\nseed 1 | grid 2\n:q\n")
        .expect("write the REPL input");
    let repl = child.wait_with_output().expect("the REPL ends");
    let repl_err = String::from_utf8_lossy(&repl.stderr).into_owned();
    assert!(
        repl.status.success(),
        "the REPL keeps going after a NUL line: {repl_err}"
    );
    assert!(
        repl_err.contains("contains a NUL byte; dropped"),
        "the NUL line is reported and dropped: {repl_err}"
    );
    assert!(
        repl_dir.join("001.wav").exists(),
        "the next good line rendered: {repl_err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Windows editors often save a script with a UTF-8 BOM; the first statement must not be dropped
/// (`unknown operator '\u{feff}grid'`), in a script file and on stdin alike.
#[test]
fn a_leading_bom_is_ignored_in_script_files_and_stdin() {
    let dir = std::env::temp_dir().join(format!("gk-bom-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let script = "seed 1 | grid 2\n";
    let plain_file = dir.join("plain.gk");
    let bom_file = dir.join("bom.gk");
    std::fs::write(&plain_file, script).expect("plain script");
    std::fs::write(&bom_file, format!("\u{feff}{script}")).expect("BOM script");
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let run_file = |file: &Path, out: &Path| {
        let run = Command::new(cli)
            .arg("run")
            .arg(file)
            .arg(&src)
            .arg(out)
            .output()
            .expect("the CLI runs");
        assert!(
            run.status.success(),
            "gk run {} exits 0: {}",
            file.display(),
            String::from_utf8_lossy(&run.stderr)
        );
        std::fs::read(out).expect("writes OUT")
    };
    let plain_bytes = run_file(&plain_file, &dir.join("plain.wav"));
    let bom_bytes = run_file(&bom_file, &dir.join("bom.wav"));
    let stdin_out = dir.join("stdin.wav");
    let (ok, stderr, stdin_bytes) = run_with_stdin(
        &["run", "-"],
        format!("\u{feff}{script}").as_bytes(),
        &src,
        &stdin_out,
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        bom_bytes, plain_bytes,
        "a BOM in a script file changes no bytes"
    );
    assert!(ok, "gk run - with a BOM exits 0: {stderr}");
    assert_eq!(
        stdin_bytes.expect("stdin OUT"),
        plain_bytes,
        "a BOM on stdin changes no bytes"
    );
}
