//! `gk --record` stops its recorder child when gk is told to terminate (SIGTERM or SIGINT sent
//! to gk alone, e.g. by `timeout` or a service manager): the child previously outlived gk and
//! kept the microphone open.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn stops_recorder_on(tag: &str, signal: &str, exit_code: i32) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-record-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).expect("temp bin dir");
    let pidfile = dir.join("recorder.pid");
    let fake = dir.join("bin/pw-record");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n",
            pidfile.display()
        ),
    )
    .expect("write fake recorder");
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755))
        .expect("make fake recorder executable");
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = dir.join("out.wav");
    let mut gk = Command::new(cli)
        .env("PATH", path)
        .args([
            "--record",
            "10",
            "--record-backend",
            "pw-record",
            "-e",
            "grid 1",
        ])
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn gk");
    let start = Instant::now();
    let recorder_pid: i32 = loop {
        if let Ok(text) = std::fs::read_to_string(&pidfile) {
            if let Ok(pid) = text.trim().parse() {
                break pid;
            }
        }
        if start.elapsed() > Duration::from_secs(5) {
            let _ = gk.kill();
            panic!("fake recorder did not start");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let sent = Command::new("kill")
        .args([signal, &gk.id().to_string()])
        .status()
        .expect("run kill")
        .success();
    assert!(sent, "kill {signal} gk failed");
    let deadline = Instant::now() + Duration::from_secs(8);
    let status = loop {
        if let Some(s) = gk.try_wait().expect("wait gk") {
            break s;
        }
        if Instant::now() > deadline {
            let _ = gk.kill();
            let _ = Command::new("kill")
                .args(["-KILL", &recorder_pid.to_string()])
                .status();
            panic!("gk did not exit after {signal}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    std::thread::sleep(Duration::from_millis(200));
    let alive = Command::new("kill")
        .args(["-0", &recorder_pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if alive {
        let _ = Command::new("kill")
            .args(["-KILL", &recorder_pid.to_string()])
            .status();
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(status.code(), Some(exit_code), "exit status: {status:?}");
    assert!(!alive, "recorder child {recorder_pid} outlived gk");
    assert!(!out.exists(), "an aborted take must not be rendered");
}

#[test]
fn sigterm_stops_the_recorder_child_and_exits_143() {
    stops_recorder_on("term", "-TERM", 143);
}

#[test]
fn sigint_stops_the_recorder_child_and_exits_130() {
    stops_recorder_on("int", "-INT", 130);
}
