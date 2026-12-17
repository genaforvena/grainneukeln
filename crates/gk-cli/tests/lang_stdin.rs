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
