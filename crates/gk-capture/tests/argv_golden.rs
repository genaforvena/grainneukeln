//! Oracle check: `plan_take` argv against `tests/reference/capture_argv_golden.json`.
//!
//! The golden's argv (Python `capture/mic.py` builders, fixed transcript, fixed `which` table) is
//! copied here as literals; the rung binary is compared by basename because `plan_take` resolves it
//! to a full path (`/usr/bin/pw-record` in the fake which table). Exact equality of every argument.
//! Regenerate the golden with `tests/reference/make_capture_argv_reference.py` only, never to match
//! a Rust result.

use gk_capture::plan_take;

const PACTL: &str = "0\talsa_output.pci-0000_00_1f.3.analog-stereo.monitor\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tRUNNING\n\
1\talsa_input.pci-0000_2d_00.4.analog-stereo\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tSUSPENDED\n\
2\talsa_input.usb-camera.analog-mono\tmodule-alsa-card.c\ts16le 1ch 16000Hz\tIDLE\n";

fn which(name: &str) -> Option<String> {
    matches!(
        name,
        "pw-record" | "pactl" | "arecord" | "parecord" | "ffmpeg"
    )
    .then(|| format!("/usr/bin/{name}"))
}

fn run(binary: &str, args: &[&str]) -> Option<String> {
    (binary == "pactl" && args == ["list", "short", "sources"]).then(|| PACTL.to_string())
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[test]
fn pw_record_with_device_at_44100_mono_matches_the_golden() {
    let plan = plan_take(
        None,
        Some("alsa_input.usb-camera.analog-mono"),
        44100,
        1,
        "/tmp/take.wav",
        which,
        run,
    )
    .expect("plan_take");
    assert_eq!(plan.rung.name, "pw-record");
    assert_eq!(basename(&plan.argv[0]), "pw-record");
    assert_eq!(
        plan.argv[1..],
        [
            "--rate",
            "44100",
            "--channels",
            "1",
            "--format",
            "s16",
            "--target",
            "alsa_input.usb-camera.analog-mono",
            "/tmp/take.wav",
        ]
    );
}

// macOS and Windows take the native rung first (owner order #705), so the pw-record ladder golden is
// Linux-only there. Same gate as the lib.rs ladder test changed in ce2dd13.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[test]
fn pw_record_without_device_at_16000_stereo_matches_the_golden_shape() {
    // The golden's nodevice row is 16000 Hz stereo with no source named; the default source is the
    // first non-monitor one, so only the rate, channel and format arguments are compared exactly.
    let plan = plan_take(None, None, 16000, 2, "/tmp/take.wav", which, run).expect("plan_take");
    assert_eq!(plan.rung.name, "pw-record");
    assert_eq!(basename(&plan.argv[0]), "pw-record");
    assert_eq!(
        plan.argv[1..7],
        ["--rate", "16000", "--channels", "2", "--format", "s16"]
    );
    assert_eq!(plan.argv.last().map(String::as_str), Some("/tmp/take.wav"));
}

// The other three rungs, pinned with `preferred`, at the golden's device 44100 mono row. The golden
// argv has the bare binary name first; `plan_take` resolves it to a full path, so the binary is
// compared by basename and the arguments exactly.
fn pinned_argv(preferred: &str) -> Vec<String> {
    plan_take(
        Some(preferred),
        Some("alsa_input.usb-camera.analog-mono"),
        44100,
        1,
        "/tmp/take.wav",
        which,
        run,
    )
    .expect("plan_take")
    .argv
}

#[test]
fn parecord_with_device_at_44100_mono_matches_the_golden() {
    let argv = pinned_argv("parecord");
    assert_eq!(basename(&argv[0]), "parecord");
    assert_eq!(
        argv[1..],
        [
            "--rate=44100",
            "--channels=1",
            "--format=s16le",
            "--file-format=wav",
            "--device=alsa_input.usb-camera.analog-mono",
            "/tmp/take.wav",
        ]
    );
}

// The golden is Python's Linux argv. On macOS the planner records through AVFoundation instead.
#[cfg(target_os = "macos")]
#[test]
fn ffmpeg_with_device_on_macos_records_through_avfoundation() {
    let argv = pinned_argv("ffmpeg");
    assert_eq!(
        argv[5..9],
        [
            "-f",
            "avfoundation",
            "-i",
            ":alsa_input.usb-camera.analog-mono"
        ]
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn ffmpeg_with_device_at_44100_mono_matches_the_golden() {
    let argv = pinned_argv("ffmpeg");
    assert_eq!(basename(&argv[0]), "ffmpeg");
    assert_eq!(
        argv[1..],
        [
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "pulse",
            "-i",
            "alsa_input.usb-camera.analog-mono",
            "-ar",
            "44100",
            "-ac",
            "1",
            "-c:a",
            "pcm_s16le",
            "/tmp/take.wav",
        ]
    );
}

#[test]
fn arecord_with_device_at_44100_mono_matches_the_golden() {
    let argv = pinned_argv("arecord");
    assert_eq!(basename(&argv[0]), "arecord");
    assert_eq!(
        argv[1..],
        [
            "-f",
            "S16_LE",
            "-r",
            "44100",
            "-c",
            "1",
            "-t",
            "wav",
            "-D",
            "alsa_input.usb-camera.analog-mono",
            "/tmp/take.wav",
        ]
    );
}

// The golden's nodevice rows are the raw argv builders at 16000 Hz stereo with no device, called
// with the bare binary name and PATH "/tmp/take.wav" (make_capture_argv_reference.py). These compare
// the builders themselves, exactly. plan_take fills a default source for server-addressed rungs, so
// the planner's default is checked separately below and not conflated with the builder rows.
#[test]
fn parecord_without_device_at_16000_stereo_builder_matches_the_golden() {
    assert_eq!(
        gk_capture::argv_parecord("parecord", "/tmp/take.wav", None, 16000, 2),
        [
            "parecord",
            "--rate=16000",
            "--channels=2",
            "--format=s16le",
            "--file-format=wav",
            "/tmp/take.wav",
        ]
    );
}

#[test]
fn ffmpeg_without_device_at_16000_stereo_builder_matches_the_golden() {
    assert_eq!(
        gk_capture::argv_ffmpeg("ffmpeg", "/tmp/take.wav", None, 16000, 2),
        [
            "ffmpeg",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "pulse",
            "-i",
            "default",
            "-ar",
            "16000",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            "/tmp/take.wav",
        ]
    );
}

#[test]
fn arecord_without_device_at_16000_stereo_builder_matches_the_golden() {
    assert_eq!(
        gk_capture::argv_arecord("arecord", "/tmp/take.wav", None, 16000, 2),
        [
            "arecord",
            "-f",
            "S16_LE",
            "-r",
            "16000",
            "-c",
            "2",
            "-t",
            "wav",
            "/tmp/take.wav",
        ]
    );
}

// Planner default at 16000 stereo for a pinned server rung: the default source is the golden's
// "default_device" (the first non-monitor source in the fixed pactl transcript), filled in by plan_take.
#[test]
fn parecord_planner_fills_the_golden_default_device_at_16000_stereo() {
    let argv = pinned_argv_at("parecord", None, 16000, 2);
    assert_eq!(
        argv[1..],
        [
            "--rate=16000",
            "--channels=2",
            "--format=s16le",
            "--file-format=wav",
            "--device=alsa_input.pci-0000_2d_00.4.analog-stereo",
            "/tmp/take.wav",
        ]
    );
}

fn pinned_argv_at(preferred: &str, device: Option<&str>, rate: u32, channels: u32) -> Vec<String> {
    plan_take(
        Some(preferred),
        device,
        rate,
        channels,
        "/tmp/take.wav",
        which,
        run,
    )
    .expect("plan_take")
    .argv
}
