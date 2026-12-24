//! SOURCE names a local file literally when it exists: a file whose name begins or ends with a
//! space (`" song.wav"`, `"song.wav "`) is read under that exact name, not trimmed into a
//! different missing path. `gk -e`, `gk lib` and `gk repl` share the resolver.

#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header).
#[cfg(unix)]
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

#[cfg(unix)]
fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-source-name-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[cfg(unix)]
#[test]
fn a_source_filename_with_edge_spaces_is_read_under_its_exact_name() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    // Surrounded by whitespace in the shell argument; macOS and Linux allow both in a file name.
    for (tag, name) in [("lead", " lead.wav"), ("trail", "trail.wav ")] {
        let dir = workdir(tag);
        let src = dir.join(name);
        write_silent_wav(&src, 44100);

        let out = dir.join("out.wav");
        let run = Command::new(cli)
            .current_dir(&dir)
            .args(["-e", "grid 2", name])
            .arg(&out)
            .output()
            .expect("the CLI runs");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success() && out.exists(),
            "{tag}: gk -e must read the literal source name: {stderr}"
        );

        let lib_out = dir.join("lib.wav");
        let run = Command::new(cli)
            .current_dir(&dir)
            .args(["lib", name])
            .arg(&lib_out)
            .output()
            .expect("the CLI runs");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success() && lib_out.exists(),
            "{tag}: gk lib must read the literal source name: {stderr}"
        );

        let outdir = dir.join("takes");
        let mut child = Command::new(cli)
            .current_dir(&dir)
            .args(["repl", name])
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
            .write_all(b"grid 2\n")
            .expect("write the session");
        let run = child.wait_with_output().expect("the session ends");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success() && outdir.join("001.wav").exists(),
            "{tag}: gk repl must read the literal source name: {stderr}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
