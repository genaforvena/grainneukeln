//! Live capture (Python `capture/mic.py`, seam 8). The deterministic parts: the backend ladder and
//! the exact argv each rung runs, the choice of a rung from what is on PATH, the WAV measurement
//! (RMS, peak, duration, silent and too-short verdicts) and the one-line description. The recorder
//! process itself (spawn, stop by signal, header repair on disk) is not here yet.
//!
//! The argv builders and `describe` are the Python functions of the same names. The tests carry
//! the exact outputs Python gives for the same inputs, so the expectations come from Python.
//! Pure Rust. Linux and the rest shell out to the platform recorder, as the owner decided; macOS and Windows record
//! natively through cpal (`native`, owner order #705).

/// Native cpal recorder: macOS and Windows only (owner order #705). Linux never builds it.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod native;

/// Below this RMS (16-bit scale) a capture carries no signal a grinder could use (Python `SILENCE_RMS`).
pub const SILENCE_RMS: u32 = 8;

/// Shorter than this and the beat detector has nothing to latch (Python `MIN_USEFUL_SECONDS`).
pub const MIN_USEFUL_SECONDS: f64 = 0.5;

/// One rung of the ladder: the name the operator pins, the binary looked up on PATH, and why it sits here.
#[derive(Debug, Clone, Copy)]
pub struct Rung {
    pub name: &'static str,
    pub binary: &'static str,
    pub why: &'static str,
    argv: fn(&str, &str, Option<&str>, u32, u32) -> Vec<String>,
}

impl Rung {
    /// The full command that writes a wav to `path` (Python `builder(binary, path, device, rate, channels)`).
    pub fn argv(
        &self,
        binary: &str,
        path: &str,
        device: Option<&str>,
        rate: u32,
        channels: u32,
    ) -> Vec<String> {
        (self.argv)(binary, path, device, rate, channels)
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Python `_argv_pw_record`.
pub fn argv_pw_record(
    binary: &str,
    path: &str,
    device: Option<&str>,
    rate: u32,
    channels: u32,
) -> Vec<String> {
    let mut argv = vec![
        binary.to_string(),
        "--rate".into(),
        rate.to_string(),
        "--channels".into(),
        channels.to_string(),
        "--format".into(),
        "s16".into(),
    ];
    if let Some(d) = device.filter(|d| !d.is_empty()) {
        argv.push("--target".into());
        argv.push(d.into());
    }
    argv.push(path.into());
    argv
}

/// Python `_argv_parecord`.
pub fn argv_parecord(
    binary: &str,
    path: &str,
    device: Option<&str>,
    rate: u32,
    channels: u32,
) -> Vec<String> {
    let mut argv = vec![
        binary.to_string(),
        format!("--rate={rate}"),
        format!("--channels={channels}"),
        "--format=s16le".into(),
        "--file-format=wav".into(),
    ];
    if let Some(d) = device.filter(|d| !d.is_empty()) {
        argv.push(format!("--device={d}"));
    }
    argv.push(path.into());
    argv
}

/// Python `_argv_arecord`.
pub fn argv_arecord(
    binary: &str,
    path: &str,
    device: Option<&str>,
    rate: u32,
    channels: u32,
) -> Vec<String> {
    let mut argv = vec![
        binary.to_string(),
        "-f".into(),
        "S16_LE".into(),
        "-r".into(),
        rate.to_string(),
        "-c".into(),
        channels.to_string(),
        "-t".into(),
        "wav".into(),
    ];
    if let Some(d) = device.filter(|d| !d.is_empty()) {
        argv.push("-D".into());
        argv.push(d.into());
    }
    argv.push(path.into());
    argv
}

/// Python `_argv_ffmpeg`: no device means the pulse `default` source.
pub fn argv_ffmpeg(
    binary: &str,
    path: &str,
    device: Option<&str>,
    rate: u32,
    channels: u32,
) -> Vec<String> {
    let source = device.filter(|d| !d.is_empty()).unwrap_or("default");
    let mut argv = vec![binary.to_string()];
    argv.extend(s(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "pulse",
        "-i",
    ]));
    argv.push(source.into());
    argv.extend(s(&["-ar"]));
    argv.push(rate.to_string());
    argv.extend(s(&["-ac"]));
    argv.push(channels.to_string());
    argv.extend(s(&["-c:a", "pcm_s16le"]));
    argv.push(path.into());
    argv
}

/// macOS has no Pulse server, so ffmpeg records through AVFoundation there: `argv_ffmpeg` with the input format
/// and source name swapped (`:default` is the audio-only form of the default input).
fn argv_ffmpeg_macos(
    binary: &str,
    path: &str,
    device: Option<&str>,
    rate: u32,
    channels: u32,
) -> Vec<String> {
    let mut argv = argv_ffmpeg(binary, path, device, rate, channels);
    if let Some(i) = argv.iter().position(|a| a == "pulse") {
        argv[i] = "avfoundation".into();
        // The source name follows `-i`.
        argv[i + 2] = format!(":{}", argv[i + 2]);
    }
    argv
}

/// The ladder, best first (Python `BACKENDS`). PipeWire and Pulse rungs share the server; raw ALSA
/// (`arecord`) is EXCLUSIVE and sits last on purpose.
pub const BACKENDS: &[Rung] = &[
    Rung {
        name: "pw-record",
        binary: "pw-record",
        why: "PipeWire native — shares the graph",
        argv: argv_pw_record,
    },
    Rung {
        name: "parecord",
        binary: "parecord",
        why: "Pulse protocol — shares the server",
        argv: argv_parecord,
    },
    Rung {
        name: "ffmpeg",
        binary: "ffmpeg",
        why: "ffmpeg via pulse — shares the server",
        argv: if cfg!(target_os = "macos") {
            argv_ffmpeg_macos
        } else {
            argv_ffmpeg
        },
    },
    Rung {
        name: "arecord",
        binary: "arecord",
        why: "raw ALSA — EXCLUSIVE, locks the card",
        argv: argv_arecord,
    },
];

/// The native rung (macOS and Windows only): cpal records the default input device. No binary is looked up and no
/// argv is built; `record_take` runs the take in-process. Defined on every target so the report ordering can be
/// tested on Linux; it is only listed where native capture is available.
pub const NATIVE_RUNG: Rung = Rung {
    name: "native",
    binary: "cpal",
    why: "native input through CoreAudio (macOS) or WASAPI (Windows), default device",
    argv: no_argv,
};

fn no_argv(_: &str, _: &str, _: Option<&str>, _: u32, _: u32) -> Vec<String> {
    Vec::new()
}

/// Python `pick_backend`: the first rung whose binary `which` finds, or the named rung when `preferred`
/// is set. Never falls through to a default that cannot record: no rung is a `CaptureError` naming what was looked for.
pub fn pick_backend<F>(preferred: Option<&str>, which: F) -> Result<(Rung, String), CaptureError>
where
    F: Fn(&str) -> Option<String>,
{
    for rung in BACKENDS {
        if let Some(p) = preferred.filter(|p| !p.is_empty()) {
            if rung.name != p {
                continue;
            }
        }
        if let Some(found) = which(rung.binary) {
            return Ok((*rung, found));
        }
    }
    if let Some(p) = preferred.filter(|p| !p.is_empty()) {
        let avail: Vec<&str> = BACKENDS
            .iter()
            .filter(|r| which(r.binary).is_some())
            .map(|r| r.name)
            .collect();
        let avail = if avail.is_empty() {
            "none".to_string()
        } else {
            avail.join(", ")
        };
        return Err(CaptureError(format!(
            "capture backend {p:?} not found on PATH (available: {avail})"
        )));
    }
    let names: Vec<&str> = BACKENDS.iter().map(|r| r.binary).collect();
    Err(CaptureError(format!(
        "no capture backend found — install one of: {}",
        names.join(", ")
    )))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureError(pub String);

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What `measure` reports for one capture (Python `measure` dict, without the path).
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub duration_s: f64,
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub rms: u64,
    pub peak: u64,
    pub silent: bool,
    pub too_short: bool,
}

/// Python `_rms_peak` on little-endian PCM bytes of `width` (1 or 2 or more bytes per sample), on the 16-bit
/// yardstick. Returns `(rms, peak)` with RMS truncated as Python's `int(...)`.
pub fn rms_peak(raw: &[u8], width: usize) -> (u64, u64) {
    if raw.is_empty() || width == 0 {
        return (0, 0);
    }
    let vals: Vec<i64> = if width == 2 {
        raw.chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as i64)
            .collect()
    } else if width == 1 {
        raw.iter().map(|&b| (b as i64 - 128) * 256).collect()
    } else {
        raw.chunks_exact(width)
            .map(|c| {
                // Python takes the two most significant bytes of each sample, signed.
                i16::from_le_bytes([c[width - 2], c[width - 1]]) as i64
            })
            .collect()
    };
    if vals.is_empty() {
        return (0, 0);
    }
    let mut total: f64 = 0.0;
    let mut peak: i64 = 0;
    for v in &vals {
        total += (v * v) as f64;
        peak = peak.max(v.abs());
    }
    let rms = (total / vals.len() as f64).sqrt();
    (rms as u64, peak as u64)
}

fn le16(b: &[u8]) -> u32 {
    u16::from_le_bytes([b[0], b[1]]) as u32
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Measure a capture held in memory (Python `measure`, minus the file access and the header repair).
/// The data chunk's length is taken from the bytes actually present, not from the declared size, as
/// Python's `repair_wav_header` makes it. Errors name the fault instead of guessing.
pub fn measure_wav(bytes: &[u8]) -> Result<Measurement, CaptureError> {
    if bytes.len() < 44 {
        return Err(CaptureError(format!(
            "capture is {} bytes — no audio at all",
            bytes.len()
        )));
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(CaptureError("capture is not a RIFF/WAVE file".into()));
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u32, u16, u16)> = None; // (rate, channels, bits)
    while pos + 8 <= bytes.len() {
        let cid = &bytes[pos..pos + 4];
        let csize = le32(&bytes[pos + 4..pos + 8]) as usize;
        if cid == b"fmt " {
            let body = pos + 8;
            if csize < 16 || body + 16 > bytes.len() || csize > bytes.len() - body {
                return Err(CaptureError("fmt chunk is cut short".into()));
            }
            let channels = le16(&bytes[body + 2..body + 4]) as u16;
            let rate = le32(&bytes[body + 4..body + 8]);
            let bits = le16(&bytes[body + 14..body + 16]) as u16;
            fmt = Some((rate, channels, bits));
        } else if cid == b"data" {
            let (rate, channels, bits) =
                fmt.ok_or_else(|| CaptureError("data chunk before fmt".into()))?;
            let start = pos + 8;
            let true_size = bytes.len() - start;
            let width = (bits as usize).div_ceil(8).max(1);
            let frame_bytes = width * channels.max(1) as usize;
            let frames = (true_size / frame_bytes) as u64;
            let raw = &bytes[start..start + frames as usize * frame_bytes];
            let duration = if rate > 0 {
                frames as f64 / rate as f64
            } else {
                0.0
            };
            let (rms, peak) = rms_peak(raw, width);
            let duration_r = (duration * 1000.0).round() / 1000.0;
            return Ok(Measurement {
                duration_s: duration_r,
                rate,
                channels,
                frames,
                rms,
                peak,
                silent: rms < SILENCE_RMS as u64,
                too_short: duration < MIN_USEFUL_SECONDS,
            });
        }
        // A bogus chunk size would walk off the file; name the chunk rather than stopping with
        // only "no data chunk", so a take cut mid-header says which chunk was cut. A zero-size
        // unknown chunk (an empty JUNK or LIST) is legal and advances by its 8-byte header.
        if csize > bytes.len() - (pos + 8) {
            return Err(CaptureError(format!(
                "chunk '{}' at byte {pos} declares {csize} bytes but the capture is only {} bytes",
                String::from_utf8_lossy(cid),
                bytes.len()
            )));
        }
        pos += 8 + csize + (csize & 1);
    }
    Err(CaptureError("capture has no data chunk".into()))
}

/// A process holding a capture device (Python `who_holds_capture` entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub device: String,
    pub pid: u32,
    pub command: String,
}

/// Python `who_holds_capture`: the processes with each capture PCM node under `/dev/snd` (`pcm<card>D<dev>c`) open,
/// found by reading `/proc/<pid>/fd` (what `fuser` does on Linux, with no external tool), and each pid's command line
/// from `/proc`. Empty when there is no `/dev/snd` or no holder; a process whose fds `/proc` will not show (another
/// user's, without privilege) is not listed, as `fuser` would not list it either. Linux only; elsewhere it is empty.
pub fn who_holds_capture() -> Vec<Holder> {
    let Ok(entries) = std::fs::read_dir("/dev/snd") else {
        return Vec::new();
    };
    let mut nodes: Vec<String> = entries
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with("pcm") && n.ends_with('c'))
        .collect();
    nodes.sort();
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut pids: Vec<u32> = std::fs::read_dir("/proc")
        .map(|dir| {
            dir.filter_map(|e| e.ok()?.file_name().to_string_lossy().parse::<u32>().ok())
                .collect()
        })
        .unwrap_or_default();
    pids.sort_unstable();
    let mut holders = Vec::new();
    for node in nodes {
        let target = std::path::PathBuf::from(format!("/dev/snd/{node}"));
        for &pid in &pids {
            let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
                continue;
            };
            let held = fds
                .flatten()
                .any(|fd| std::fs::read_link(fd.path()).is_ok_and(|link| link == target));
            if !held {
                continue;
            }
            let command = std::fs::read(format!("/proc/{pid}/cmdline"))
                .map(|raw| {
                    String::from_utf8_lossy(&raw)
                        .replace('\0', " ")
                        .trim()
                        .to_string()
                })
                .unwrap_or_else(|_| "?".into());
            holders.push(Holder {
                device: node.clone(),
                pid,
                command,
            });
        }
    }
    holders
}

/// A capture source the audio server lists (Python `list_devices` entry). `monitor` marks a loopback of an output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub monitor: bool,
}

/// Runs an external tool and returns its stdout on exit 0, `None` otherwise (Python `_run` with a failure as no output).
pub fn run_stdout(binary: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(binary)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The monitor rule (Python `list_devices` `monitor`): a PulseAudio loopback of an output, by its source name.
pub fn is_monitor_id(id: &str) -> bool {
    id.ends_with(".monitor")
}

/// Python `list_devices`: the sources the audio server exposes, from `pactl list short sources` (tab-separated,
/// the name in field 2). Empty when pactl is not on PATH or fails. The server's list, not the kernel's: a card held
/// by a raw ALSA client is absent from it.
pub fn list_devices<R>(which: fn(&str) -> Option<String>, run: R) -> Vec<Source>
where
    R: Fn(&str, &[&str]) -> Option<String>,
{
    if which("pactl").is_none() {
        return Vec::new();
    }
    let Some(out) = run("pactl", &["list", "short", "sources"]) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let name = fields.get(1)?;
            Some(Source {
                id: name.to_string(),
                monitor: is_monitor_id(name),
            })
        })
        .collect()
}

/// Python `default_device`: the first non-monitor source the server lists, `None` to let the backend choose.
pub fn default_device<R>(which: fn(&str) -> Option<String>, run: R) -> Option<String>
where
    R: Fn(&str, &[&str]) -> Option<String>,
{
    list_devices(which, run)
        .into_iter()
        .find(|s| !s.monitor)
        .map(|s| s.id)
}

/// True when a holder's command is this program (`gk`, or the old `grainneukeln*` names), not a contender.
fn is_this_program(command: &str) -> bool {
    let first = command.split_whitespace().next().unwrap_or("");
    let base = first.rsplit(['/', '\\']).next().unwrap_or("");
    base == "gk" || base == "gk.exe" || base.contains("grainneukeln")
}

/// Python `describe`: one operator-readable line. Too-short is checked first; a silent capture names
/// a contending holder unless it is grainneukeln itself.
pub fn describe(m: &Measurement, holders: &[Holder]) -> String {
    let head = format!(
        "{:.1}s · {}Hz · {}ch · rms {} · peak {}",
        m.duration_s, m.rate, m.channels, m.rms, m.peak
    );
    if m.too_short {
        return format!("TOO SHORT — {head} (under {MIN_USEFUL_SECONDS}s: no pulse to latch)");
    }
    if m.silent {
        let mut line =
            format!("SILENT capture — {head} (below rms {SILENCE_RMS}: nothing was on the input)");
        if let Some(h) = holders.iter().find(|h| !is_this_program(&h.command)) {
            let cmd: String = h.command.chars().take(60).collect();
            line.push_str(&format!(
                " · {} is held by pid {}: {}",
                h.device, h.pid, cmd
            ));
        }
        return line;
    }
    format!("✓ {head}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn which_all(name: &str) -> Option<String> {
        Some(format!("/usr/bin/{name}"))
    }

    // Expected values are Python's output for the same calls (capture/mic.py, run with -I).
    #[test]
    fn the_macos_ffmpeg_form_records_through_avfoundation() {
        let argv = argv_ffmpeg_macos("ffmpeg", "/tmp/a.wav", None, 44100, 1);
        assert_eq!(argv[6..9], ["avfoundation", "-i", ":default"]);
    }

    #[test]
    fn argv_matches_python() {
        assert_eq!(
            argv_pw_record("/usr/bin/pw-record", "/tmp/a.wav", None, 44100, 1),
            [
                "/usr/bin/pw-record",
                "--rate",
                "44100",
                "--channels",
                "1",
                "--format",
                "s16",
                "/tmp/a.wav"
            ]
        );
        assert_eq!(
            argv_pw_record("pw-record", "/tmp/a.wav", Some("alsa_in.x"), 48000, 2),
            [
                "pw-record",
                "--rate",
                "48000",
                "--channels",
                "2",
                "--format",
                "s16",
                "--target",
                "alsa_in.x",
                "/tmp/a.wav"
            ]
        );
        assert_eq!(
            argv_parecord("parecord", "/tmp/a.wav", Some("src"), 44100, 1),
            [
                "parecord",
                "--rate=44100",
                "--channels=1",
                "--format=s16le",
                "--file-format=wav",
                "--device=src",
                "/tmp/a.wav"
            ]
        );
        assert_eq!(
            argv_arecord(
                "arecord",
                "/tmp/a.wav",
                Some("plughw:CARD=Camera,DEV=0"),
                44100,
                1
            ),
            [
                "arecord",
                "-f",
                "S16_LE",
                "-r",
                "44100",
                "-c",
                "1",
                "-t",
                "wav",
                "-D",
                "plughw:CARD=Camera,DEV=0",
                "/tmp/a.wav"
            ]
        );
        assert_eq!(
            argv_arecord("arecord", "/tmp/a.wav", None, 22050, 2),
            [
                "arecord",
                "-f",
                "S16_LE",
                "-r",
                "22050",
                "-c",
                "2",
                "-t",
                "wav",
                "/tmp/a.wav"
            ]
        );
        assert_eq!(
            argv_ffmpeg("ffmpeg", "/tmp/a.wav", None, 44100, 1),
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
                "44100",
                "-ac",
                "1",
                "-c:a",
                "pcm_s16le",
                "/tmp/a.wav"
            ]
        );
    }

    #[test]
    fn ladder_order_matches_python() {
        let names: Vec<&str> = BACKENDS.iter().map(|r| r.name).collect();
        assert_eq!(names, ["pw-record", "parecord", "ffmpeg", "arecord"]);
    }

    #[test]
    fn pick_takes_first_found_rung_and_named_rung() {
        let (rung, bin) = pick_backend(None, |b| {
            if b == "ffmpeg" || b == "arecord" {
                which_all(b)
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!((rung.name, bin.as_str()), ("ffmpeg", "/usr/bin/ffmpeg"));
        let (rung, _) = pick_backend(Some("arecord"), which_all).unwrap();
        assert_eq!(rung.name, "arecord");
    }

    #[test]
    fn pick_refuses_when_nothing_installed() {
        let err = pick_backend(None, |_| None).unwrap_err();
        assert_eq!(
            err.0,
            "no capture backend found — install one of: pw-record, parecord, ffmpeg, arecord"
        );
        let err = pick_backend(Some("parecord"), |b| {
            if b == "arecord" {
                which_all(b)
            } else {
                None
            }
        })
        .unwrap_err();
        assert_eq!(
            err.0,
            "capture backend \"parecord\" not found on PATH (available: arecord)"
        );
    }

    fn wav(rate: u32, channels: u16, samples: &[i16], declared_data: u32) -> Vec<u8> {
        let mut data = Vec::new();
        for s in samples {
            data.extend_from_slice(&s.to_le_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes()); // placeholder, as a streaming writer leaves it
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&declared_data.to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn measure_uses_bytes_on_disk_not_the_placeholder_length() {
        // Declared length 0 (a streaming header never finalised): the frames are the bytes present.
        let samples: Vec<i16> = (0..44100)
            .map(|i| if i % 2 == 0 { 1000 } else { -1000 })
            .collect();
        let m = measure_wav(&wav(44100, 1, &samples, 0)).unwrap();
        assert_eq!((m.frames, m.rate, m.channels), (44100, 44100, 1));
        assert_eq!(m.duration_s, 1.0);
        assert_eq!((m.rms, m.peak), (1000, 1000));
        assert!(!m.silent && !m.too_short);
    }

    #[test]
    fn measure_refuses_a_fmt_chunk_that_declares_fewer_than_sixteen_bytes() {
        // A malformed fmt chunk size must not borrow the following chunk header as fmt fields and
        // report a measurement for a broken take.
        let mut bytes = wav(8000, 1, &[1000i16; 100], 0);
        bytes[16..20].copy_from_slice(&8u32.to_le_bytes());
        assert_eq!(measure_wav(&bytes).unwrap_err().0, "fmt chunk is cut short");
        bytes[16..20].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(measure_wav(&bytes).unwrap_err().0, "fmt chunk is cut short");
        // A fmt chunk that claims 1000 bytes in a small file must name the fmt fault, not walk
        // past the end and report "capture has no data chunk".
        bytes[16..20].copy_from_slice(&1000u32.to_le_bytes());
        assert_eq!(measure_wav(&bytes).unwrap_err().0, "fmt chunk is cut short");
    }

    #[test]
    fn measure_skips_a_zero_length_unknown_chunk_before_fmt() {
        // A legal empty JUNK/LIST chunk is 8 header bytes; it must not stop the chunk walk before fmt.
        let base = wav(8000, 1, &[1000i16; 100], 0);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&base[..12]);
        bytes.extend_from_slice(b"JUNK");
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&base[12..]);
        let m = measure_wav(&bytes).unwrap();
        assert_eq!((m.frames, m.rate, m.channels), (100, 8000, 1));
        assert_eq!((m.rms, m.peak), (1000, 1000));
    }

    #[test]
    fn measure_names_a_chunk_that_declares_more_bytes_than_the_capture_holds() {
        // A LIST chunk cut mid-body used to end the walk with only "capture has no data chunk";
        // the take's damaged chunk is named instead.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF\0\0\0\0WAVE");
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&9999u32.to_le_bytes());
        bytes.extend_from_slice(b"short");
        bytes.resize(48, 0);
        assert_eq!(
            measure_wav(&bytes).unwrap_err().0,
            "chunk 'LIST' at byte 12 declares 9999 bytes but the capture is only 48 bytes"
        );
    }

    #[test]
    fn measure_ignores_a_data_chunk_that_declares_more_bytes_than_present() {
        // A streaming writer's 0xFFFFFFFF placeholder is measured from the bytes actually there.
        let m = measure_wav(&wav(8000, 1, &[1000i16; 100], u32::MAX)).unwrap();
        assert_eq!((m.frames, m.rate, m.channels), (100, 8000, 1));
        assert_eq!((m.rms, m.peak), (1000, 1000));
    }

    #[test]
    fn measure_marks_silence_and_short_takes() {
        let quiet = vec![2i16; 44100];
        let m = measure_wav(&wav(44100, 1, &quiet, 0)).unwrap();
        assert!(m.silent);
        assert!(!m.too_short);
        let empty = measure_wav(&wav(44100, 1, &[], 0)).unwrap();
        assert!(empty.too_short && empty.silent);
        assert_eq!(empty.frames, 0);
    }

    #[test]
    fn describe_lines_match_python() {
        let m = Measurement {
            duration_s: 2.0,
            rate: 44100,
            channels: 1,
            frames: 88200,
            rms: 1200,
            peak: 30000,
            silent: false,
            too_short: false,
        };
        assert_eq!(
            describe(&m, &[]),
            "✓ 2.0s · 44100Hz · 1ch · rms 1200 · peak 30000"
        );
        let s = Measurement {
            rms: 3,
            peak: 5,
            silent: true,
            ..m.clone()
        };
        let h = [Holder {
            device: "plughw:CARD=Camera".into(),
            pid: 123,
            command: "mesh-overhear --listen".into(),
        }];
        assert_eq!(
            describe(&s, &h),
            "SILENT capture — 2.0s · 44100Hz · 1ch · rms 3 · peak 5 (below rms 8: nothing was on the input) · plughw:CARD=Camera is held by pid 123: mesh-overhear --listen"
        );
        let t = Measurement {
            duration_s: 0.2,
            rate: 44100,
            channels: 1,
            frames: 8820,
            rms: 0,
            peak: 0,
            silent: true,
            too_short: true,
        };
        assert_eq!(
            describe(&t, &[]),
            "TOO SHORT — 0.2s · 44100Hz · 1ch · rms 0 · peak 0 (under 0.5s: no pulse to latch)"
        );
    }

    #[test]
    fn grainneukeln_itself_is_not_a_contender() {
        let s = Measurement {
            duration_s: 2.0,
            rate: 44100,
            channels: 1,
            frames: 88200,
            rms: 3,
            peak: 5,
            silent: true,
            too_short: false,
        };
        let h = [Holder {
            device: "d".into(),
            pid: 1,
            command: "gk --pult".into(),
        }];
        assert!(!describe(&s, &h).contains("held by"));
    }
}

/// Python `repair_wav_header` on bytes: rewrite the RIFF and data sizes from the bytes actually present.
/// A streaming writer leaves a placeholder length until a clean exit, and a stopped recorder never gets one.
/// Returns true when a size was corrected.
pub fn repair_wav_header(bytes: &mut [u8]) -> bool {
    let size = bytes.len();
    if size < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return false;
    }
    let mut pos = 12usize;
    while pos + 8 <= size {
        let cid = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let csize = le32(&bytes[pos + 4..pos + 8]) as usize;
        if &cid == b"data" {
            let true_size = (size - (pos + 8)) as u32;
            if csize as u32 != true_size {
                bytes[pos + 4..pos + 8].copy_from_slice(&true_size.to_le_bytes());
                bytes[4..8].copy_from_slice(&((size - 8) as u32).to_le_bytes());
                return true;
            }
            return false;
        }
        // A bogus chunk size would walk off the file; stop rather than loop. A zero-size unknown
        // chunk is legal and advances by its 8-byte header.
        if csize > size {
            break;
        }
        pos += 8 + csize + (csize & 1);
    }
    false
}

/// A running take: the recorder process, the file it writes and the backend that runs it.
#[derive(Debug)]
pub struct Take {
    pub backend: &'static str,
    pub path: std::path::PathBuf,
    child: std::process::Child,
}

/// Start a recorder process for `argv` (built by a rung's `argv`), with its stderr kept for the failure line.
/// Stdout goes to null, as Python's `stdout=DEVNULL`.
pub fn spawn(
    backend: &'static str,
    argv: &[String],
    path: std::path::PathBuf,
) -> Result<Take, CaptureError> {
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| CaptureError("empty recorder command".into()))?;
    let child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| CaptureError(format!("could not start {backend}: {e}")))?;
    Ok(Take {
        backend,
        path,
        child,
    })
}

/// Send SIGINT to `pid` (Python `os.kill(pid, SIGINT)`). A no-op off Unix, where the recorder is not interrupted
/// this way and the escalation to a kill after the timeout still ends it.
#[cfg(unix)]
fn send_sigint(pid: u32) {
    // SAFETY: kill(2) takes a pid and a signal number and touches no memory; a stale pid fails with ESRCH.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGINT);
    }
}

#[cfg(not(unix))]
fn send_sigint(_pid: u32) {}

/// Set by the abort handler below while a take runs; `record_take` polls it as its `stop` flag.
static ABORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The signal that set [`ABORT`] (0 while none), so the caller can exit with 128+signal.
static ABORT_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// The flag a take polls to stop early; a signal handler set it means "terminate `gk`".
pub fn abort_flag() -> &'static std::sync::atomic::AtomicBool {
    &ABORT
}

/// The signal that stopped the take, if one did.
pub fn abort_signal() -> Option<i32> {
    let sig = ABORT_SIGNAL.load(std::sync::atomic::Ordering::SeqCst);
    (sig > 0).then_some(sig)
}

#[cfg(unix)]
extern "C" fn on_abort_signal(sig: libc::c_int) {
    ABORT_SIGNAL.store(sig, std::sync::atomic::Ordering::SeqCst);
    ABORT.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(unix)]
static SAVED_HANDLERS: std::sync::Mutex<Vec<(libc::c_int, libc::sighandler_t)>> =
    std::sync::Mutex::new(Vec::new());

/// Catch SIGINT, SIGTERM and SIGHUP so a running take stops its recorder child and exits instead of
/// leaving the recorder (pw-record, parecord, ffmpeg or arecord) behind holding the microphone.
/// Call [`restore_abort_handlers`] when the take is over. Off Unix there is no child recorder to stop.
pub fn install_abort_handler() {
    #[cfg(unix)]
    {
        if let Ok(mut saved) = SAVED_HANDLERS.lock() {
            for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                // SAFETY: the handler only stores to atomics; signal(2) touches no Rust memory.
                let prev = unsafe {
                    libc::signal(sig, on_abort_signal as *const () as libc::sighandler_t)
                };
                if prev != libc::SIG_ERR {
                    saved.push((sig, prev));
                }
            }
        }
    }
}

/// Put back the handlers that were there before [`install_abort_handler`].
pub fn restore_abort_handlers() {
    #[cfg(unix)]
    {
        if let Ok(mut saved) = SAVED_HANDLERS.lock() {
            for (sig, prev) in saved.drain(..) {
                // SAFETY: `prev` is a handler returned by signal(2) for this signal.
                unsafe {
                    libc::signal(sig, prev);
                }
            }
        }
    }
}

impl Take {
    /// Finish the take: SIGINT (every rung finalises and exits on it), escalate to a kill after `timeout`,
    /// then repair the header on disk and measure what is there. A file with no audio is an error that
    /// names the backend's last stderr line, or its non-zero exit status when it said nothing, never a
    /// measurement of nothing.
    pub fn stop(mut self, timeout: std::time::Duration) -> Result<Measurement, CaptureError> {
        let deadline = std::time::Instant::now() + timeout;
        let mut interrupted = false;
        let mut exit_status = None;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    exit_status = Some(status);
                    break;
                }
                Ok(None) => {
                    if !interrupted {
                        // SIGINT (the std API only sends SIGKILL): every rung finalises and exits on it.
                        send_sigint(self.child.id());
                        interrupted = true;
                    }
                    if std::time::Instant::now() >= deadline {
                        let _ = self.child.kill();
                        let _ = self.child.wait();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
        let mut stderr = String::new();
        if let Some(mut err) = self.child.stderr.take() {
            use std::io::Read;
            let _ = err.read_to_string(&mut stderr);
        }
        let mut bytes = std::fs::read(&self.path).unwrap_or_default();
        if bytes.len() < 44 {
            let last = stderr
                .lines()
                .last()
                .map(|l| l.chars().take(200).collect::<String>())
                .unwrap_or_default();
            let tail = if !last.is_empty() {
                format!(" — {last}")
            } else if let Some(code) = exit_status.and_then(|s| s.code()).filter(|c| *c != 0) {
                format!(" (exited with status {code}, and said nothing)")
            } else if bytes.is_empty() {
                " (and said nothing)".to_string()
            } else {
                String::new()
            };
            let wrote = if bytes.is_empty() {
                format!("{} wrote no audio to {}", self.backend, self.path.display())
            } else {
                format!(
                    "{} wrote only {} bytes to {} (too short for a WAV header)",
                    self.backend,
                    bytes.len(),
                    self.path.display()
                )
            };
            return Err(CaptureError(format!("{wrote}{tail}")));
        }
        if repair_wav_header(&mut bytes) {
            std::fs::write(&self.path, &bytes).map_err(|e| {
                CaptureError(format!("could not repair {}: {e}", self.path.display()))
            })?;
        }
        measure_take(&self.path, &bytes)
    }

    /// Abort the take and delete the partial file (Python `cancel`).
    pub fn cancel(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A test directory removed when the test returns (or panics), so a test run leaves no
/// `gk-capture-*` dirs behind in the temp dir.
#[cfg(all(test, unix))]
struct TestDir(std::path::PathBuf);

#[cfg(all(test, unix))]
impl TestDir {
    fn new(kind: &str, name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("gk-capture-{kind}-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(all(test, unix))]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(test, unix))]
mod take_tests {
    use super::*;

    fn wav_placeholder(samples: &[i16]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&44100u32.to_le_bytes());
        out.extend_from_slice(&88200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&0u32.to_le_bytes());
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    fn scratch(name: &str) -> (TestDir, std::path::PathBuf) {
        let dir = TestDir::new("test", name);
        let path = dir.path().join("take.wav");
        (dir, path)
    }

    #[test]
    fn repair_fixes_placeholder_sizes_and_leaves_good_ones() {
        let mut bytes = wav_placeholder(&[500; 100]);
        assert!(repair_wav_header(&mut bytes));
        assert_eq!(
            u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
            200
        );
        assert!(!repair_wav_header(&mut bytes));
    }

    #[test]
    fn stop_measures_the_file_the_recorder_left() {
        let (_dir, path) = scratch("stop");
        std::fs::write(&path, wav_placeholder(&[1000; 44100])).unwrap();
        // `sleep` stands in for a recorder that is still writing; SIGINT ends it.
        let take = spawn("arecord", &["sleep".into(), "30".into()], path.clone()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let m = take.stop(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(m.frames, 44100);
        assert_eq!(m.rms, 1000);
        assert!(!m.silent && !m.too_short);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn stop_with_no_audio_is_an_error_not_a_measurement() {
        let (_dir, path) = scratch("empty");
        let _ = std::fs::remove_file(&path);
        let take = spawn("ffmpeg", &["sleep".into(), "30".into()], path.clone()).unwrap();
        let err = take.stop(std::time::Duration::from_secs(5)).unwrap_err();
        assert!(err.0.starts_with("ffmpeg wrote no audio to "), "{}", err.0);
    }

    #[test]
    fn cancel_deletes_the_partial_file() {
        let (_dir, path) = scratch("cancel");
        std::fs::write(&path, wav_placeholder(&[1; 10])).unwrap();
        let take = spawn("parecord", &["sleep".into(), "30".into()], path.clone()).unwrap();
        take.cancel();
        assert!(!path.exists());
    }
}

/// Backend lines in the order `plan_take` prefers them: native first on macOS and Windows (it needs no
/// binary and records the default input), then the PATH ladder. `native_available` is that platform flag;
/// taking it as a parameter lets the ordering be tested on Linux too.
fn backend_report_lines(
    which: fn(&str) -> Option<String>,
    native_available: bool,
) -> (Vec<String>, usize) {
    let mut lines = Vec::new();
    let mut backends = 0;
    if native_available {
        backends += 1;
        lines.push(format!(
            "  {:<10} cpal  — {}",
            NATIVE_RUNG.name, NATIVE_RUNG.why
        ));
    }
    for rung in BACKENDS {
        if let Some(path) = which(rung.binary) {
            backends += 1;
            lines.push(format!("  {:<10} {}  — {}", rung.name, path, rung.why));
        }
    }
    (lines, backends)
}

/// Python `main.py --list-inputs`, as the text it prints and its exit code. `which` finds binaries, `run` runs
/// `pactl`, `holders` is `who_holds_capture` (passed in so the report is a pure function of its inputs).
/// Exit 0 when at least one backend exists, 1 when none does (Python `sys.exit(0 if backends else 1)`).
pub fn list_inputs_report<R>(
    which: fn(&str) -> Option<String>,
    run: R,
    holders: &[Holder],
) -> (Vec<String>, i32)
where
    R: Fn(&str, &[&str]) -> Option<String>,
{
    let mut lines = vec!["capture backends (best first):".to_string()];
    // The native take needs no binary on PATH, so on macOS and Windows it is always an available backend (the
    // same rung `plan_take` picks first). Without this line the report said "(none …)" on a machine that can record.
    let (rungs, backends) =
        backend_report_lines(which, cfg!(any(target_os = "macos", target_os = "windows")));
    lines.extend(rungs);
    if backends == 0 {
        lines.push(
            "  (none — install pipewire-utils, pulseaudio-utils, ffmpeg or alsa-utils)".into(),
        );
    }
    lines.push("capture sources:".into());
    for src in list_devices(which, &run) {
        let kind = if src.monitor {
            "playback loopback"
        } else {
            "input"
        };
        lines.push(format!("  {}  [{kind}]", src.id));
    }
    if !holders.is_empty() {
        // Named, because a device held here is absent from the list above, and a missing device reads as
        // broken hardware unless the holder is named (Python's comment in main.py).
        lines.push("held capture devices (absent from the list above while held):".into());
        for h in holders {
            let command: String = h.command.chars().take(80).collect();
            lines.push(format!("  {}  pid {}: {command}", h.device, h.pid));
        }
    }
    (lines, if backends > 0 { 0 } else { 1 })
}

/// Backends that address a device by its audio-SERVER name (Python `SERVER_ADDRESSED`). arecord's `plughw:` is not one.
pub const SERVER_ADDRESSED: [&str; 3] = ["pw-record", "parecord", "ffmpeg"];

/// What a take will run: the rung picked, its binary on PATH, the device used (default filled in), and the argv.
#[derive(Debug, Clone)]
pub struct TakePlan {
    pub rung: Rung,
    pub binary: String,
    pub device: Option<String>,
    pub argv: Vec<String>,
}

/// The preparation Python's `MicRecorder.start` does before it spawns: pick the backend (a pinned one or the
/// best found), fill in the default source for a server-addressed backend, and refuse a named source the server
/// does not offer. Nothing is spawned here; the caller runs `argv`.
pub fn plan_take<R>(
    preferred: Option<&str>,
    device: Option<&str>,
    rate: u32,
    channels: u32,
    path: &str,
    which: fn(&str) -> Option<String>,
    run: R,
) -> Result<TakePlan, CaptureError>
where
    R: Fn(&str, &[&str]) -> Option<String>,
{
    // macOS and Windows record natively (owner order #705) when no source is named and the backend is not pinned to
    // a platform recorder. A named source goes through the ladder, since the native take reads the default input.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if device.is_none() && preferred.is_none_or(|p| p.is_empty() || p == NATIVE_RUNG.name) {
        return Ok(TakePlan {
            rung: NATIVE_RUNG,
            binary: NATIVE_RUNG.binary.to_string(),
            device: None,
            argv: Vec::new(),
        });
    }
    let (rung, binary) = pick_backend(preferred, which)?;
    let server = SERVER_ADDRESSED.contains(&rung.name);
    let device = match device {
        Some(d) => Some(d.to_string()),
        None if server => default_device(which, &run),
        None => None,
    };
    if let (Some(dev), true) = (&device, server) {
        let known: Vec<String> = list_devices(which, &run)
            .into_iter()
            .map(|s| s.id)
            .collect();
        if !known.is_empty() && !known.contains(dev) {
            return Err(CaptureError(format!(
                "capture source '{dev}' is not one this audio server offers. Available: {}. \
                 (A source held by a raw-ALSA client is absent from that list while it is held.)",
                known.join(", ")
            )));
        }
    }
    let argv = rung.argv(&binary, path, device.as_deref(), rate, channels);
    Ok(TakePlan {
        rung,
        binary,
        device,
        argv,
    })
}

/// How long `stop` waits for the recorder to finish after SIGINT before it is killed (Python `MicRecorder.stop`, 5.0 s).
pub const STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Longest take `gk --record` accepts; a longer live-mic take is refused before a recorder is spawned.
pub const MAX_RECORD_SECONDS: f64 = 3600.0;

/// `measure_wav` with the take path in the error: the bad file stays on disk (like a refused
/// silent take), so the message must say where it is. A backend that writes a non-WAV file or
/// a truncated WAV otherwise left the user with no path to find or delete.
fn measure_take(path: &std::path::Path, bytes: &[u8]) -> Result<Measurement, CaptureError> {
    measure_wav(bytes)
        .map_err(|e| CaptureError(format!("{} — bad take left at {}", e.0, path.display())))
}

/// Record `seconds` with `argv` (from `plan_take`), then finish the take. Python `record_clip` waits on the
/// BYTES ON DISK, not the wall clock (an idle device starts late; a wall timer would hand the grinder a short take):
/// it stops once the file holds `seconds` of audio, the recorder exits, or `seconds * 3 + 5` passes. A take that
/// hits the cap is returned short and measured as such.
///
/// `stop` ends the take early (the TUI's second RECORD press, Python `stop_record`): when it is set, the wait ends
/// and the take is finished as if the cap had passed. Pass a flag nobody sets to record the full `seconds`.
pub fn record_take(
    backend: &'static str,
    argv: &[String],
    path: std::path::PathBuf,
    seconds: f64,
    rate: u32,
    channels: u32,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<Measurement, CaptureError> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(CaptureError(format!(
            "record seconds must be positive and finite, not {seconds}"
        )));
    }
    if seconds > MAX_RECORD_SECONDS {
        return Err(CaptureError(format!(
            "record length {seconds}s is too long (at most {MAX_RECORD_SECONDS} seconds)"
        )));
    }
    let cap = std::time::Duration::try_from_secs_f64(seconds * 3.0 + 5.0)
        .map_err(|_| CaptureError(format!("record length {seconds}s is too long")))?;
    // The native take (macOS, Windows) records the default input itself; there is no recorder process to spawn.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if backend == NATIVE_RUNG.name {
        native::record_wav(&path, seconds, stop).map_err(CaptureError)?;
        let bytes = std::fs::read(&path).map_err(|e| {
            CaptureError(format!("could not read the take {}: {e}", path.display()))
        })?;
        return measure_take(&path, &bytes);
    }
    let want = (seconds * rate as f64 * channels as f64 * 2.0) as u64;
    let deadline = std::time::Instant::now()
        .checked_add(cap)
        .ok_or_else(|| CaptureError(format!("record length {seconds}s is too long")))?;
    let mut take = spawn(backend, argv, path.clone())?;
    while std::time::Instant::now() < deadline {
        if stop.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        if !matches!(take.child.try_wait(), Ok(None)) {
            break;
        }
        // 44 = the smallest canonical wav header; what is past it is audio.
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len().saturating_sub(44) >= want {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    take.stop(STOP_TIMEOUT)
}

/// Python `PREFLIGHT_PEAK_FLOOR` / `PREFLIGHT_SECONDS` (capture/mic.py): a source whose peak stays under the floor
/// reads digital silence. A hushed room is not refused; an unplugged jack is.
pub const PREFLIGHT_PEAK_FLOOR: u64 = 8;
pub const PREFLIGHT_SECONDS: f64 = 0.4;

/// What the pre-flight probe heard: the peak and rms of a fraction of a second from the planned source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub peak: u64,
    pub rms: u64,
    pub dead: bool,
}

/// Python `probe_device`: record `PREFLIGHT_SECONDS` from `argv` into `scratch`, measure it, delete `scratch`.
/// `None` when the probe could not run. That is not dead: "we could not look" and "there is nothing there" are
/// different facts, and refusing a take on the first would invent a fault.
pub fn probe_take(
    backend: &'static str,
    argv: &[String],
    scratch: std::path::PathBuf,
    rate: u32,
    channels: u32,
) -> Option<Probe> {
    let never = std::sync::atomic::AtomicBool::new(false);
    let result = record_take(
        backend,
        argv,
        scratch.clone(),
        PREFLIGHT_SECONDS,
        rate,
        channels,
        &never,
    );
    let _ = std::fs::remove_file(&scratch);
    let m = result.ok()?;
    if m.frames == 0 {
        return None;
    }
    Some(Probe {
        peak: m.peak,
        rms: m.rms,
        dead: m.peak < PREFLIGHT_PEAK_FLOOR,
    })
}

#[cfg(test)]
mod device_tests {
    use super::*;

    // The transcript tests/reference/make_capture_argv_reference.py feeds Python (capture_argv_golden.json).
    const PACTL: &str = "0\talsa_output.pci-0000_00_1f.3.analog-stereo.monitor\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tRUNNING\n\
1\talsa_input.pci-0000_2d_00.4.analog-stereo\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tSUSPENDED\n\
2\talsa_input.usb-camera.analog-mono\tmodule-alsa-card.c\ts16le 1ch 16000Hz\tIDLE\n";

    fn pactl_here(_: &str) -> Option<String> {
        Some("/usr/bin/pactl".into())
    }

    fn no_pactl(_: &str) -> Option<String> {
        None
    }

    fn fake_run(binary: &str, args: &[&str]) -> Option<String> {
        (binary == "pactl" && args == ["list", "short", "sources"]).then(|| PACTL.to_string())
    }

    #[test]
    fn list_devices_marks_monitors_and_keeps_server_order() {
        let sources = list_devices(pactl_here, fake_run);
        let got: Vec<(&str, bool)> = sources.iter().map(|s| (s.id.as_str(), s.monitor)).collect();
        assert_eq!(
            got,
            vec![
                ("alsa_output.pci-0000_00_1f.3.analog-stereo.monitor", true),
                ("alsa_input.pci-0000_2d_00.4.analog-stereo", false),
                ("alsa_input.usb-camera.analog-mono", false),
            ]
        );
    }

    #[test]
    fn default_device_is_the_first_non_monitor_source() {
        assert_eq!(
            default_device(pactl_here, fake_run).as_deref(),
            Some("alsa_input.pci-0000_2d_00.4.analog-stereo")
        );
    }

    #[test]
    fn no_pactl_or_a_failing_pactl_is_an_empty_list_and_no_default() {
        assert!(list_devices(no_pactl, fake_run).is_empty());
        assert_eq!(default_device(no_pactl, fake_run), None);
        assert!(list_devices(pactl_here, |_, _| None).is_empty());
    }

    // `--list-inputs` says "best first" and `plan_take` picks native first on macOS/Windows when no
    // source or backend is pinned, so native heads that list even when a PATH recorder exists; Linux
    // never shows it. Runs on every OS by passing the availability flag.
    #[test]
    fn backend_report_lines_list_native_first_when_native_capture_is_available() {
        fn which_pw(name: &str) -> Option<String> {
            (name == "pw-record").then(|| "/usr/bin/pw-record".to_string())
        }
        let (lines, count) = backend_report_lines(which_pw, true);
        assert_eq!(count, 2);
        assert_eq!(
            lines[0],
            format!("  native     cpal  — {}", NATIVE_RUNG.why)
        );
        assert!(lines[1].starts_with("  pw-record  /usr/bin/pw-record  — "));
        let (lines, count) = backend_report_lines(which_pw, false);
        assert_eq!(count, 1);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("  pw-record  /usr/bin/pw-record  — "));
        assert!(!lines.iter().any(|l| l.starts_with("  native")));
    }

    // Python `--list-inputs` text, worked out from main.py's print calls for this PATH (pw-record and pactl
    // found, nothing else) and the fixed pactl transcript above. Not a live run of the Python.
    // macOS and Windows always list the native rung too, so this exact text is Linux-only there.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn list_inputs_report_lines_match_python_print_calls() {
        fn which_pw_and_pactl(name: &str) -> Option<String> {
            matches!(name, "pw-record" | "pactl").then(|| format!("/usr/bin/{name}"))
        }
        let (lines, code) = list_inputs_report(which_pw_and_pactl, fake_run, &[]);
        assert_eq!(code, 0);
        assert_eq!(
            lines,
            [
                "capture backends (best first):",
                "  pw-record  /usr/bin/pw-record  — PipeWire native — shares the graph",
                "capture sources:",
                "  alsa_output.pci-0000_00_1f.3.analog-stereo.monitor  [playback loopback]",
                "  alsa_input.pci-0000_2d_00.4.analog-stereo  [input]",
                "  alsa_input.usb-camera.analog-mono  [input]",
            ]
        );
    }
    // No backend at all is a Linux-only premise: macOS and Windows always have the native rung.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn list_inputs_report_with_no_backend_exits_one_and_names_the_holder() {
        let holders = [Holder {
            device: "pcm0c".into(),
            pid: 4242,
            command: "arecord -D hw:0,0 ".repeat(8),
        }];
        let (lines, code) = list_inputs_report(no_pactl, |_, _| None, &holders);
        assert_eq!(code, 1);
        assert_eq!(
            lines[1],
            "  (none — install pipewire-utils, pulseaudio-utils, ffmpeg or alsa-utils)"
        );
        assert_eq!(lines[2], "capture sources:");
        assert_eq!(
            lines[3],
            "held capture devices (absent from the list above while held):"
        );
        // The command is cut to 80 characters, as Python's command[:80].
        assert_eq!(lines[4].chars().count(), "  pcm0c  pid 4242: ".len() + 80);
    }

    // macOS and Windows record through cpal with no binary on PATH, so the native rung must still be listed and the
    // report must exit 0. Before this, the report fell to "(none …)" and exit 1 on a machine that can record.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn list_inputs_report_lists_the_native_backend_without_a_binary() {
        let (lines, code) = list_inputs_report(no_pactl, |_, _| None, &[]);
        assert_eq!(code, 0);
        assert_eq!(
            lines[1],
            format!("  native     cpal  — {}", NATIVE_RUNG.why)
        );
        assert!(!lines.iter().any(|l| l.starts_with("  (none")));
    }

    fn which_pw_pactl_arecord(name: &str) -> Option<String> {
        matches!(name, "pw-record" | "pactl" | "arecord").then(|| format!("/usr/bin/{name}"))
    }

    // The golden's default device (capture_argv_golden.json "default_device") is the first non-monitor source.
    // macOS and Windows take the native rung first (owner order #705), so this ladder golden is Linux-only there.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn plan_take_fills_the_default_source_and_builds_the_golden_argv() {
        let plan = plan_take(
            None,
            None,
            44100,
            1,
            "/tmp/take.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap();
        assert_eq!(plan.rung.name, "pw-record");
        assert_eq!(
            plan.device.as_deref(),
            Some("alsa_input.pci-0000_2d_00.4.analog-stereo")
        );
        assert_eq!(plan.argv[0], "/usr/bin/pw-record");
        assert!(plan
            .argv
            .contains(&"alsa_input.pci-0000_2d_00.4.analog-stereo".to_string()));
    }

    // macOS and Windows: with no source named, the native rung records the default input (no argv, no device name).
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn plan_take_defaults_to_the_native_rung_on_macos_and_windows() {
        let plan = plan_take(
            None,
            None,
            44100,
            1,
            "/tmp/take.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap();
        assert_eq!(plan.rung.name, "native");
        assert_eq!(plan.device, None);
        assert!(plan.argv.is_empty());
        // A named source still goes through the ladder, which addresses the server's source list.
        let named = plan_take(
            None,
            Some("alsa_input.usb-camera.analog-mono"),
            44100,
            1,
            "/tmp/take.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap();
        assert_ne!(named.rung.name, "native");
        assert_eq!(
            named.device.as_deref(),
            Some("alsa_input.usb-camera.analog-mono")
        );
    }

    #[test]
    fn plan_take_refuses_a_named_source_the_server_does_not_offer() {
        let err = plan_take(
            None,
            Some("no_such_source_at_all"),
            44100,
            1,
            "/tmp/take.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap_err();
        assert!(
            err.0
                .contains("'no_such_source_at_all' is not one this audio server offers"),
            "{err}"
        );
        assert!(err.0.contains("alsa_input.usb-camera.analog-mono"), "{err}");
    }

    #[test]
    fn plan_take_pins_arecord_and_passes_its_plughw_name_through() {
        // arecord addresses the card by ALSA name, which the server list does not know: no refusal.
        let plan = plan_take(
            Some("arecord"),
            Some("plughw:CARD=Camera,DEV=0"),
            16000,
            2,
            "/tmp/take.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap();
        assert_eq!(plan.rung.name, "arecord");
        assert_eq!(plan.device.as_deref(), Some("plughw:CARD=Camera,DEV=0"));
    }

    #[test]
    fn plan_take_with_a_pin_that_is_not_installed_names_what_is() {
        let err = plan_take(
            Some("ffmpeg"),
            None,
            44100,
            1,
            "/tmp/t.wav",
            which_pw_pactl_arecord,
            fake_run,
        )
        .unwrap_err();
        assert_eq!(
            err.0,
            "capture backend \"ffmpeg\" not found on PATH (available: pw-record, arecord)"
        );
    }
}

/// Stub-recorder tests for `record_take`: a shell script stands in for the platform recorder (no live mic).
/// The stub copies a prepared WAV to its output path when it gets SIGINT, as the real rungs finalise on it.
#[cfg(all(test, unix))]
mod stub_take_tests {
    static NEVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use super::*;

    fn stub_dir(name: &str) -> TestDir {
        TestDir::new("stub", name)
    }

    /// A 16-bit mono WAV of `frames` frames at `rate` Hz, a square wave so the take is not silent.
    fn square_wav(rate: u32, frames: u32) -> Vec<u8> {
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
            let s: i16 = if (i / 40) % 2 == 0 { 8000 } else { -8000 };
            b.extend_from_slice(&s.to_le_bytes());
        }
        b
    }

    fn sh(script: &str, args: &[&str]) -> Vec<String> {
        let mut v = vec!["sh".to_string(), "-c".to_string(), script.to_string()];
        v.extend(args.iter().map(|a| a.to_string()));
        v
    }

    #[test]
    fn record_take_rejects_invalid_seconds_without_spawning() {
        let dir = stub_dir("bad-seconds");
        let never = std::sync::atomic::AtomicBool::new(false);
        for secs in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e12, 1e300] {
            let err = record_take(
                "stub",
                &[],
                dir.path().join("take.wav"),
                secs,
                16000,
                1,
                &never,
            )
            .expect_err("invalid seconds refused");
            assert!(
                err.0.contains("record seconds must be") || err.0.contains("record length"),
                "{secs}: {}",
                err.0
            );
        }
    }

    #[test]
    fn record_take_finishes_on_sigint_and_measures_the_file() {
        let dir = stub_dir("measured");
        let src = dir.path().join("src.wav");
        let out = dir.path().join("take.wav");
        std::fs::write(&src, square_wav(16000, 16000)).unwrap();
        // The stub has the audio on disk at once (so the byte wait ends), rewrites it on SIGINT, then exits.
        let argv = sh(
            "cp \"$0\" \"$1\"; trap 'cp \"$0\" \"$1\"; exit 0' INT; while :; do sleep 0.05; done",
            &[src.to_str().unwrap(), out.to_str().unwrap()],
        );
        let m =
            record_take("stub", &argv, out.clone(), 0.3, 16000, 1, &NEVER).expect("take measured");
        assert_eq!(m.rate, 16000);
        assert_eq!(m.channels, 1);
        assert!(!m.too_short && !m.silent);
        assert!(
            m.duration_s > 0.9 && m.duration_s < 1.5,
            "duration {}",
            m.duration_s
        );
        assert!(out.exists());
    }

    /// The TUI's second RECORD press sets `stop`: the take ends well before its 60 s cap, and the recorder is
    /// finished (SIGINT, then kill after STOP_TIMEOUT). The recorder here writes nothing, so the take is an error
    /// that names it; what is asserted is the early return.
    #[test]
    fn record_take_ends_early_when_the_stop_flag_is_set() {
        let dir = stub_dir("stopped");
        let out = dir.path().join("never.wav");
        let argv = sh("exec sleep 30", &[]);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let started = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(200));
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            let r = record_take("stub", &argv, out, 60.0, 16000, 1, &stop);
            assert!(r.is_err(), "a recorder that wrote nothing is an error");
        });
        assert!(
            started.elapsed() < std::time::Duration::from_secs(12),
            "stop must end the take, not the 60 s cap: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn record_take_names_the_backend_when_the_recorder_writes_nothing() {
        let dir = stub_dir("empty");
        let out = dir.path().join("none.wav");
        let argv = sh("echo 'no device' >&2; exit 1", &[]);
        let err = record_take("stub", &argv, out, 0.1, 16000, 1, &NEVER).unwrap_err();
        assert!(err.0.starts_with("stub wrote no audio to "), "{}", err.0);
        assert!(err.0.ends_with("no device"), "{}", err.0);
    }

    #[test]
    fn record_take_names_the_bad_file_a_backend_wrote_as_non_wav() {
        let dir = stub_dir("nonriff");
        let out = dir.path().join("bad.wav");
        let argv = sh("printf '%058d' 0 > \"$0\"", &[out.to_str().unwrap()]);
        let err = record_take("stub", &argv, out.clone(), 0.1, 16000, 1, &NEVER).unwrap_err();
        assert!(
            err.0.starts_with("capture is not a RIFF/WAVE file"),
            "{}",
            err.0
        );
        let shown = out.to_string_lossy().into_owned();
        assert!(
            err.0.contains("bad take left at") && err.0.contains(&shown),
            "{}",
            err.0
        );
        assert!(
            out.exists(),
            "the bad file is kept and named, not silently deleted"
        );
    }

    #[test]
    fn record_take_names_a_partial_take_shorter_than_a_wav_header() {
        let dir = stub_dir("short");
        let out = dir.path().join("short.wav");
        let argv = sh("printf '%040d' 0 > \"$0\"", &[out.to_str().unwrap()]);
        let err = record_take("stub", &argv, out.clone(), 0.1, 16000, 1, &NEVER).unwrap_err();
        let shown = out.to_string_lossy().into_owned();
        assert!(
            err.0.contains("wrote only 40 bytes to") && err.0.contains(&shown),
            "{}",
            err.0
        );
        assert!(err.0.contains("too short for a WAV header"), "{}", err.0);
    }

    #[test]
    fn record_take_reports_a_silent_nonzero_exit_status() {
        let dir = stub_dir("silent-exit");
        let out = dir.path().join("none.wav");
        let argv = sh("exit 7", &[]);
        let err = record_take("stub", &argv, out, 0.1, 16000, 1, &NEVER).unwrap_err();
        assert!(err.0.starts_with("stub wrote no audio to "), "{}", err.0);
        assert!(
            err.0.ends_with("(exited with status 7, and said nothing)"),
            "{}",
            err.0
        );
    }
}
