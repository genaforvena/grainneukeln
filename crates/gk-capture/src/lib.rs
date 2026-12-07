//! Live capture (Python `capture/mic.py`, seam 8). The deterministic parts: the backend ladder and
//! the exact argv each rung runs, the choice of a rung from what is on PATH, the WAV measurement
//! (RMS, peak, duration, silent and too-short verdicts) and the one-line description. The recorder
//! process itself (spawn, stop by signal, header repair on disk) is not here yet.
//!
//! The argv builders and `describe` are the Python functions of the same names. The tests carry
//! the exact outputs Python gives for the same inputs, so the expectations come from Python.
//! Pure Rust, no dependencies: capture shells out to the platform recorder, as the owner decided.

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
        argv: argv_ffmpeg,
    },
    Rung {
        name: "arecord",
        binary: "arecord",
        why: "raw ALSA — EXCLUSIVE, locks the card",
        argv: argv_arecord,
    },
];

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
            if body + 16 > bytes.len() {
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
        if csize == 0 || csize > bytes.len() {
            break;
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
        if let Some(h) = holders.iter().find(|h| !h.command.contains("grainneukeln")) {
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
            command: "grainneukeln-cli --pult".into(),
        }];
        assert!(!describe(&s, &h).contains("held by"));
    }
}
