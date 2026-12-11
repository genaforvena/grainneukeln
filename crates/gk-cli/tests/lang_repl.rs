//! `gk repl SOURCE OUTDIR` keeps the session going after a bad line: the bad line prints its note, the
//! next script still renders as 001.wav (the numbering counts rendered scripts only), and `:q` leaves.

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

#[test]
fn a_bad_line_does_not_end_the_session() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let mut child = Command::new(cli)
        .arg("repl")
        .arg(&src)
        .arg(&outdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"frobnicate 9\ngrid 2\n:q\ngrid 1\n")
        .expect("write the session");
    let run = child.wait_with_output().expect("the session ends");
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    let rendered_first = outdir.join("001.wav").exists();
    let rendered_second = outdir.join("002.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "the session exits 0: {stderr}");
    assert!(
        stderr.contains("unknown operator 'frobnicate'"),
        "the bad line says why: {stderr}"
    );
    assert!(
        rendered_first,
        "the line after the bad one renders as 001.wav"
    );
    assert!(!rendered_second, ":q ends the session before the last line");
}
