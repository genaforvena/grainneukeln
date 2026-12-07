//! `POST /api/record/{start,stop,cancel}` (Python `Pult.record_start`, `record_stop`, `record_cancel`). The take
//! itself is `gk_capture`: the backend ladder picks a recorder found on PATH, the take is the process it leaves,
//! and stop measures what the file holds. A silent or too-short take is kept and named, never promoted to the
//! source (the Python rule). Stop loads a good take synchronously here; the Python pult does it on a worker.
//! The holders list is `gk_capture::who_holds_capture` (open fds of /dev/snd under /proc). The default device and the device
//! check come from `pactl list short sources` (`gk_capture::list_devices`), as Python's `start` does.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gk_capture::{self as capture, Take};
use serde_json::{json, Value};

use crate::Pult;

/// How long stop waits for the recorder to finish after SIGINT before it is killed (Python `stop(timeout=5.0)`).
pub const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// Sample rate and channel count the Python `MicRecorder` defaults to.
const RATE: u32 = 44100;
const CHANNELS: u32 = 1;

/// The binary on PATH, first match (Python `shutil.which` for the rungs).
pub fn which_on_path(binary: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// `YYYYMMDD-HHMMSS` in UTC (Python uses local time; the timezone lookup is not in this port).
pub fn stamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn measurement_json(
    path: &Path,
    m: &capture::Measurement,
    backend: &str,
    device: Option<&str>,
    holders: &[capture::Holder],
) -> Value {
    json!({
        "path": path.to_string_lossy(),
        "duration_s": m.duration_s,
        "rate": m.rate,
        "channels": m.channels,
        "frames": m.frames,
        "rms": m.rms,
        "peak": m.peak,
        "silent": m.silent,
        "too_short": m.too_short,
        "backend": backend,
        "device": device,
        "holders": holders.iter().map(|h| json!({"pid": h.pid, "device": h.device, "command": h.command})).collect::<Vec<_>>(),
    })
}

/// The backends that address a device by its audio-server name (Python `SERVER_ADDRESSED`). arecord's `plughw:` is not one.
const SERVER_ADDRESSED: [&str; 3] = ["pw-record", "parecord", "ffmpeg"];

impl Pult {
    /// Python `record_start`: refuse while a take runs or the pult is busy, pick a rung, start the recorder.
    /// Errors carry the HTTP status: 409 for the refusals, 400 for a capture that cannot start (`CaptureError`).
    pub fn begin_record(
        &mut self,
        device: Option<String>,
    ) -> Result<(PathBuf, &'static str), (u16, String)> {
        if self.take.is_some() {
            return Err((409, "already recording".into()));
        }
        if let Some(busy) = &self.busy {
            return Err((409, format!("busy: {busy}")));
        }
        let (rung, binary) = capture::pick_backend(None, self.which)
            .map_err(|e| (400, format!("CaptureError: {e}")))?;
        // Python `start`: a server-addressed backend with no device named takes the default source, then the
        // named one must be a source the server offers (an unknown one would record the default silently).
        let device = match device {
            None if SERVER_ADDRESSED.contains(&rung.name) => {
                capture::default_device(self.which, capture::run_stdout)
            }
            named => named,
        };
        if let Some(d) = device
            .as_deref()
            .filter(|_| SERVER_ADDRESSED.contains(&rung.name))
        {
            let known: Vec<String> = capture::list_devices(self.which, capture::run_stdout)
                .into_iter()
                .map(|s| s.id)
                .collect();
            if !known.is_empty() && !known.iter().any(|k| k == d) {
                return Err((
                    400,
                    format!(
                        "CaptureError: capture source '{d}' is not one this audio server offers. Available: {}. (A source held by a raw-ALSA client is absent from that list while it is held.)",
                        known.join(", ")
                    ),
                ));
            }
        }
        let dir = self.output_dir.join("recordings");
        std::fs::create_dir_all(&dir).map_err(|e| (400, format!("CaptureError: {e}")))?;
        let path = dir.join(format!("rec-{}.wav", stamp(SystemTime::now())));
        let argv = rung.argv(
            &binary,
            &path.to_string_lossy(),
            device.as_deref(),
            RATE,
            CHANNELS,
        );
        let take = capture::spawn(rung.name, &argv, path.clone())
            .map_err(|e| (400, format!("CaptureError: {e}")))?;
        self.take = Some(take);
        self.take_device = device;
        self.record_started = Some(Instant::now());
        self.message = format!("● recording via {}", rung.name);
        self.error = None;
        Ok((path, rung.name))
    }
}

/// The three record routes. `None` for any other path, so the caller answers it.
/// Stop holds the state lock while the recorder finalises (a SIGINT wait, at most `STOP_TIMEOUT`).
pub fn record_post(pult: &mut Pult, path: &str, payload: &Value) -> Option<(u16, Value)> {
    match path {
        "/api/record/start" => {
            let device = payload
                .get("device")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
                .map(str::to_string);
            Some(match pult.begin_record(device) {
                Ok((file, backend)) => (
                    200,
                    json!({"ok": true, "result": {"path": file.to_string_lossy(), "backend": backend}, "state": pult.snapshot()}),
                ),
                Err((status, error)) => (
                    status,
                    json!({"ok": false, "error": error, "state": pult.snapshot()}),
                ),
            })
        }
        "/api/record/cancel" => Some(match pult.take.take() {
            None => (
                409,
                json!({"ok": false, "error": "not recording", "state": pult.snapshot()}),
            ),
            Some(take) => {
                take.cancel();
                pult.record_started = None;
                pult.take_device = None;
                pult.message = "take discarded".into();
                (
                    200,
                    json!({"ok": true, "result": {"cancelled": true}, "state": pult.snapshot()}),
                )
            }
        }),
        "/api/record/stop" => Some(match pult.take.take() {
            None => (
                409,
                json!({"ok": false, "error": "not recording", "state": pult.snapshot()}),
            ),
            Some(take) => finish_stop(pult, take),
        }),
        _ => None,
    }
}

fn finish_stop(pult: &mut Pult, take: Take) -> (u16, Value) {
    let file = take.path.clone();
    let backend = take.backend;
    let device = pult.take_device.take();
    pult.record_started = None;
    let m = match take.stop(STOP_TIMEOUT) {
        Ok(m) => m,
        Err(e) => {
            return (
                400,
                json!({"ok": false, "error": format!("CaptureError: {e}"), "state": pult.snapshot()}),
            );
        }
    };
    let holders = capture::who_holds_capture();
    let line = capture::describe(&m, &holders);
    let measurement = measurement_json(&file, &m, backend, device.as_deref(), &holders);
    pult.last_take = Some(measurement.clone());
    if m.silent || m.too_short {
        // Same rule as the TUI and the CLI: a take with no signal is kept and named, never promoted to the source.
        pult.message = format!("{line} · kept at {}", file.display());
        pult.error = Some(line.clone());
        return (
            200,
            json!({"ok": true, "result": {"measurement": measurement, "loaded": false, "line": line}, "state": pult.snapshot()}),
        );
    }
    pult.message = format!("recorded {line}");
    pult.error = None;
    let loaded_path = file.to_string_lossy().into_owned();
    match pult.begin_load(&loaded_path) {
        Ok(path) => {
            let result = gk_cutter::load::load_cutter(&path);
            pult.finish_load(&path, result);
        }
        Err(e) => {
            pult.message = e.clone();
            pult.error = Some(e);
        }
    }
    (
        200,
        json!({"ok": true, "result": {"measurement": measurement, "loaded": true, "line": line}, "state": pult.snapshot()}),
    )
}

#[cfg(test)]
mod stamp_tests {
    use super::*;

    #[test]
    fn stamp_is_the_utc_calendar_time_python_gives() {
        // Expected values are Python's datetime.fromtimestamp(t, utc).strftime for the same instants.
        let at = |secs: u64| stamp(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "19700101-000000");
        assert_eq!(at(1_765_094_400 + 3_723), "20251207-090203");
        assert_eq!(at(951_782_400 + 86_399), "20000229-235959");
    }
}
