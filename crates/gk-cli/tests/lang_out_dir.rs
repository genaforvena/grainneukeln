//! An OUT that is an existing directory gets `out.wav` (and `out.mp3`) inside it, like the amc
//! form's output dir (novice PROGRAM finding: `gk -e 'grid 1' sample.wav out/` wrote `out.wav`
//! beside an empty `out/`). A `.wav`/`.mp3` OUT swaps the other extension; any other OUT gets
//! both extensions appended.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn run_in(base: &Path, out: &Path) -> std::process::Output {
    let src = base.join("src.wav");
    write_silent_wav(&src, 44100);
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(out)
        .output()
        .expect("the CLI runs")
}

#[test]
fn an_existing_directory_out_gets_the_file_inside_it() {
    let base: PathBuf = std::env::temp_dir().join(format!("gk-lang-outdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("out");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = run_in(&base, &dir);
    assert!(run.status.success(), "run: {run:?}");
    assert!(dir.join("out.wav").exists(), "out/out.wav written");
    assert!(dir.join("out.mp3").exists(), "out/out.mp3 written");
    assert!(!base.join("out.wav").exists(), "nothing beside out/");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains(&dir.join("out.wav").display().to_string())
            && stdout.contains(&dir.join("out.mp3").display().to_string()),
        "the run reports both files: {stdout:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_named_out_file_keeps_its_replaced_extension() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-outname-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let run = run_in(&base, &base.join("take.mp3"));
    assert!(run.status.success(), "run: {run:?}");
    assert!(base.join("take.wav").exists(), "take.wav written");
    assert!(base.join("take.mp3").exists(), "take.mp3 written");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains(&base.join("take.wav").display().to_string())
            && stdout.contains(&base.join("take.mp3").display().to_string()),
        "the run reports both files: {stdout:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Serve a WAV body on localhost once; returns its URL and a join handle reporting whether the
/// request arrived. The request headers are read to their end and the response is closed with a
/// FIN after the client closes; closing with unread request bytes makes Windows send an RST that
/// aborts the client before it reads the response (CI error 10053).
fn serve_once(body: Vec<u8>) -> (String, std::thread::JoinHandle<bool>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local server");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let port = listener.local_addr().expect("server address").port();
    let handle = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // Windows' accept inherits the listener's nonblocking mode, so a request
                    // split across reads would hit WouldBlock, break out with headers still
                    // unread, and make the close send an RST (CI error 10053 on the client).
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    let mut req = Vec::with_capacity(1024);
                    let mut chunk = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") && req.len() < 64 * 1024 {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => req.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    let mut sink = [0u8; 256];
                    while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
                    return true;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => return false,
            }
        }
    });
    (format!("http://127.0.0.1:{port}/remote.wav"), handle)
}

#[test]
fn an_existing_directory_out_downloads_a_url_source_inside_it() {
    // SOURCE resolution used to receive raw OUT; for an existing folder OUT the URL downloaded
    // into `downloads/` in the parent instead of `OUT/downloads/` beside the takes. Both `-e`
    // and `lib` must put the download with the render.
    let base: PathBuf = std::env::temp_dir().join(format!("gk-lang-outurl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    let fixture = base.join("fixture.wav");
    write_silent_wav(&fixture, 44100);
    let body = std::fs::read(&fixture).expect("read fixture");
    for (tag, pre) in [("script", vec!["-e", "grid 2"]), ("lib", vec!["lib"])] {
        let dir = base.join(format!("takes-{tag}"));
        std::fs::create_dir_all(&dir).expect("out dir");
        let (url, server) = serve_once(body.clone());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gk"));
        cmd.args(&pre).arg(&url).arg(&dir);
        let run = cmd.output().expect("the CLI runs");
        let served = server.join().unwrap_or(false);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{tag}: run succeeded: {stderr}");
        assert!(
            served,
            "{tag}: the local server received the download: {stderr}"
        );
        assert!(
            dir.join("downloads").join("remote.wav").exists(),
            "{tag}: the URL source is saved in OUT/downloads: {stderr}"
        );
        assert!(
            !base.join("downloads").exists(),
            "{tag}: no downloads/ beside OUT in its parent"
        );
        assert!(
            dir.join("out.wav").exists() && dir.join("out.mp3").exists(),
            "{tag}: the render lands inside OUT"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}
