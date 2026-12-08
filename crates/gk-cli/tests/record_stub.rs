//! Oracle check: the real `gk --record` path, with a stub recorder on PATH.
//!
//! The binary runs `plan_take` (which finds the recorder on PATH) and `record_take` (which spawns it). PATH
//! holds only a stub `pw-record` (the first rung of the ladder) and no pactl, so no default source is filled
//! and the argv is exactly the rung's own builder output. The stub logs its argv to a file, copies a fixed
//! WAV onto its last argument and rewrites it on SIGINT, as the real recorder finishes on SIGINT.
//! Expected (from `tests/reference/capture_argv_golden.json` pw-record builder, 44100 mono, and the Python
//! refusal text in `main.py`): the logged argv is `--rate 44100 --channels 1 --format s16 <take path>`;
//! a loud take prints `Source ←` and a silent take prints the refusal and exits 1.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-cli-record-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A 16-bit mono WAV of `frames` frames at `rate` Hz; a square wave when `loud`, zeros when not.
fn wav(rate: u32, frames: u32, loud: bool) -> Vec<u8> {
    let data = frames * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let v: i16 = if loud && (i / 50) % 2 == 0 {
            12000
        } else if loud {
            -12000
        } else {
            0
        };
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

/// Absolute path of a host tool, so the stub can run with PATH holding only the stub.
fn host_tool(name: &str) -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| panic!("{name} not on the test PATH"))
        .to_string_lossy()
        .into_owned()
}

/// Writes `bin/<name>`. It logs its argv (one per line) to `log`, copies `src` onto its last argument at
/// start and on SIGINT, then waits.
fn stub_recorder(dir: &Path, name: &str, src: &Path, log: &Path) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{log}'\nfor last; do :; done\n\
         '{cp}' '{src}' \"$last\"\ntrap '\"{cp}\" \"{src}\" \"$last\"; exit 0' INT\n\
         while :; do '{sleep}' 0.05; done\n",
        log = log.display(),
        src = src.display(),
        cp = host_tool("cp"),
        sleep = host_tool("sleep"),
    );
    let exe = bin.join(name);
    fs::write(&exe, script).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn run_record(bin: &Path, dest: &Path, secs: &str, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .env("PATH", bin)
        .arg(format!("--record={secs}"))
        .args(extra)
        .arg(bin.join("unused-source.wav"))
        .arg(dest)
        .arg("amc")
        .output()
        .expect("run gk")
}

/// The argv the stub recorder logged, minus the take path (checked separately, its name is stamped).
fn logged_argv(log: &Path) -> (Vec<String>, String) {
    let mut argv: Vec<String> = fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    let take = argv.pop().unwrap_or_default();
    (argv, take)
}

#[test]
fn record_with_the_stub_runs_the_golden_argv_and_makes_a_loud_take_the_source() {
    let dir = tmp("loud");
    let src = dir.join("src.wav");
    let log = dir.join("argv.log");
    let dest = dir.join("out");
    fs::write(&src, wav(44100, 44100, true)).unwrap();
    let bin = stub_recorder(&dir, "pw-record", &src, &log);

    // Pinned to pw-record: without a pin the native rung wins on macOS and Windows and the stub never runs.
    let out = run_record(&bin, &dest, "0.3", &["--record-backend=pw-record"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (argv, take) = logged_argv(&log);

    assert_eq!(
        argv,
        ["--rate", "44100", "--channels", "1", "--format", "s16"],
        "argv"
    );
    assert!(
        take.contains("/recordings/rec-") && take.ends_with(".wav"),
        "take path: {take}"
    );
    assert!(
        stdout.contains("Source ← "),
        "a loud take becomes the source; stdout: {stdout}"
    );
    assert!(!stdout.contains("Refusing to grind it"), "stdout: {stdout}");
}

#[test]
fn record_with_the_stub_refuses_a_silent_take_and_keeps_it() {
    let dir = tmp("silent");
    let src = dir.join("src.wav");
    let log = dir.join("argv.log");
    let dest = dir.join("out");
    fs::write(&src, wav(44100, 44100, false)).unwrap();
    let bin = stub_recorder(&dir, "pw-record", &src, &log);

    // Pinned to pw-record: without a pin the native rung wins on macOS and Windows and the stub never runs.
    let out = run_record(&bin, &dest, "0.3", &["--record-backend=pw-record"]);
    let stdout = String::from_utf8_lossy(&out.stdout);

    assert_eq!(out.status.code(), Some(1), "stdout: {stdout}");
    assert!(
        stdout.contains("Refusing to grind it. Kept at "),
        "stdout: {stdout}"
    );
    assert!(!stdout.contains("Source ← "), "stdout: {stdout}");
}

#[test]
fn record_device_pick_reaches_the_recorder_as_the_golden_target() {
    // Golden pw-record/device_44100_mono: the named source is passed as `--target`. No pactl on the test PATH,
    // so the server lists nothing and the named source is not refused.
    let dir = tmp("device");
    let src = dir.join("src.wav");
    let log = dir.join("argv.log");
    fs::write(&src, wav(44100, 44100, true)).unwrap();
    let bin = stub_recorder(&dir, "pw-record", &src, &log);

    let out = run_record(
        &bin,
        &dir.join("out"),
        "0.3",
        &["--record-device=alsa_input.usb-camera.analog-mono"],
    );
    let (argv, _take) = logged_argv(&log);

    assert_eq!(
        argv,
        [
            "--rate",
            "44100",
            "--channels",
            "1",
            "--format",
            "s16",
            "--target",
            "alsa_input.usb-camera.analog-mono",
        ],
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn record_backend_pin_runs_the_pinned_rung_with_its_golden_argv() {
    // The golden's arecord builder (no device, so no -D) at 44100 mono: `-f S16_LE -r 44100 -c 1 -t wav <take>`.
    // capture_argv_golden.json has no 44100 mono nodevice row, so this is the builder's output, not a golden row.
    // The stub is named arecord and is the only recorder on the test PATH, so the pin is what runs.
    let dir = tmp("backend");
    let src = dir.join("src.wav");
    let log = dir.join("argv.log");
    fs::write(&src, wav(44100, 44100, true)).unwrap();
    let bin = stub_recorder(&dir, "arecord", &src, &log);

    let out = run_record(&bin, &dir.join("out"), "0.3", &["--record-backend=arecord"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (argv, take) = logged_argv(&log);

    assert_eq!(
        argv,
        ["-f", "S16_LE", "-r", "44100", "-c", "1", "-t", "wav"],
        "stdout: {stdout}"
    );
    assert!(take.ends_with(".wav"), "take path: {take}");
    assert!(stdout.contains("Source ← "), "stdout: {stdout}");
}
