//! The REPL's audition player (`gk repl --play`): shell out to the platform player, no audio library in the
//! binary, exactly as the Python TUI did (owner decision 2026-12-07).
//!
//! Detection order: `ffplay` first (the only one that can start mid-file), then on macOS and Windows `native`
//! (in-process cpal output), then `afplay` (macOS), `paplay` and `aplay`. The file is passed as the last argument.
//! `argv` is the exact command line; Python's `FFPlayPlayer._spawn_ffplay` gives the ffplay form.
//!
//! The audition plays the render's WAV: the renderer writes that file first and the MP3 beside it second, so
//! the preview waits for the WAV to be readable before it starts the player.

use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Whether this build plays natively (macOS and Windows only).
pub const NATIVE_HOST: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// A platform player the preview can shell out to, or the in-process native output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Ffplay,
    Native,
    Afplay,
    Paplay,
    Aplay,
}

impl Backend {
    /// Detection order (first found wins). macOS and Windows: `native` after ffplay. Linux and others: no native.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub const ORDER: &'static [Backend] = &[
        Backend::Ffplay,
        Backend::Native,
        Backend::Afplay,
        Backend::Paplay,
        Backend::Aplay,
    ];
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub const ORDER: &'static [Backend] = &[
        Backend::Ffplay,
        Backend::Afplay,
        Backend::Paplay,
        Backend::Aplay,
    ];

    /// The program name looked up on PATH (`native` is not a program).
    pub fn program(self) -> &'static str {
        match self {
            Backend::Ffplay => "ffplay",
            Backend::Native => "native",
            Backend::Afplay => "afplay",
            Backend::Paplay => "paplay",
            Backend::Aplay => "aplay",
        }
    }

    /// Whether this backend is usable: `native` on macOS and Windows, the others when `on_path` finds them.
    pub fn available(self, on_path: impl Fn(&str) -> bool) -> bool {
        match self {
            Backend::Native => NATIVE_HOST,
            other => on_path(other.program()),
        }
    }

    /// Whether the player can start at a position other than the beginning of the file.
    pub fn can_seek(self) -> bool {
        matches!(self, Backend::Ffplay)
    }
}

/// The first backend `on_path` reports present, in `Backend::ORDER`.
pub fn detect(on_path: impl Fn(&str) -> bool) -> Option<Backend> {
    Backend::ORDER
        .iter()
        .copied()
        .find(|b| b.available(&on_path))
}

/// Playback running in-process (`Backend::Native`). The thread owns the output stream; `stop` ends it early and
/// `finished` says it has reached the end of the file or been stopped.
#[derive(Debug)]
pub struct NativePlayback {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl NativePlayback {
    /// Whether the thread has ended (end of file, stopped, or a stream error).
    pub fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }

    /// Ask the thread to stop and wait for it (it polls the flag every 20 ms, so this returns promptly).
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for NativePlayback {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Decode `path` with gk-audio and start it on the default output device. Returns once the stream is playing, or
/// the reason it could not start. Only macOS and Windows have the in-process output; elsewhere this is an error.
pub fn start_native(path: &Path) -> io::Result<NativePlayback> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        native_out::start(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native playback is macOS and Windows only",
        ))
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_out {
    use super::NativePlayback;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;
    use gk_audio::Audio;
    use std::io;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    pub fn start(path: &Path) -> io::Result<NativePlayback> {
        let audio = gk_audio::read_source(path)
            .map_err(|e| io::Error::other(format!("decode {}: {e}", path.display())))?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let (s, d) = (stop.clone(), done.clone());
        let thread = std::thread::spawn(move || play(audio, s, d, ready_tx));
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(NativePlayback {
                stop,
                done,
                thread: Some(thread),
            }),
            Ok(Err(e)) => Err(io::Error::other(e)),
            Err(_) => Err(io::Error::other(
                "native playback thread ended before starting",
            )),
        }
    }

    /// The playback thread: build and start the output stream, report readiness, then hold the stream until the
    /// file ends or `stop` is set. The stream is created and dropped on this thread (cpal streams are not `Send`).
    fn play(
        audio: Audio,
        stop: Arc<AtomicBool>,
        done: Arc<AtomicBool>,
        ready: mpsc::Sender<Result<(), String>>,
    ) {
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            let _ = ready.send(Err("no output device found (native playback)".to_string()));
            done.store(true, Ordering::Relaxed);
            return;
        };
        let config = match device.default_output_config() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready.send(Err(format!("output config: {e}")));
                done.store(true, Ordering::Relaxed);
                return;
            }
        };
        let format = config.sample_format();
        let out_channels = usize::from(config.channels().max(1));
        let cursor = Cursor::new(audio, config.sample_rate() as f64, done.clone());
        let stream_config: cpal::StreamConfig = config.into();
        let err_fn = |_e: cpal::Error| {};
        let built = match format {
            SampleFormat::F32 => {
                let mut cursor = cursor;
                device.build_output_stream(
                    stream_config,
                    move |out: &mut [f32], _: &_| cursor.fill(out, out_channels),
                    err_fn,
                    None,
                )
            }
            SampleFormat::I16 => {
                let mut cursor = cursor;
                let mut scratch: Vec<f32> = Vec::new();
                device.build_output_stream(
                    stream_config,
                    move |out: &mut [i16], _: &_| {
                        scratch.resize(out.len(), 0.0);
                        cursor.fill(&mut scratch, out_channels);
                        for (o, s) in out.iter_mut().zip(scratch.iter()) {
                            *o = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                let _ = ready.send(Err(format!(
                    "unsupported native output sample format {other}"
                )));
                done.store(true, Ordering::Relaxed);
                return;
            }
        };
        let stream = match built {
            Ok(s) => s,
            Err(e) => {
                let _ = ready.send(Err(format!("build output stream: {e}")));
                done.store(true, Ordering::Relaxed);
                return;
            }
        };
        if let Err(e) = stream.play() {
            let _ = ready.send(Err(format!("start output stream: {e}")));
            done.store(true, Ordering::Relaxed);
            return;
        }
        let _ = ready.send(Ok(()));
        while !stop.load(Ordering::Relaxed) && !done.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Let the last buffer drain before the stream goes away.
        if !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(150));
        }
        drop(stream);
        done.store(true, Ordering::Relaxed);
    }

    /// Reads the decoded file at its own rate and fills the device buffer: linear interpolation between frames
    /// (so a device at another rate keeps the pitch), channels mapped by index (mono is copied to every channel),
    /// silence after the last frame, which also sets `done`.
    struct Cursor {
        samples: Vec<f32>,
        channels: usize,
        frames: usize,
        step: f64,
        pos: f64,
        done: Arc<AtomicBool>,
    }

    impl Cursor {
        fn new(audio: Audio, device_rate: f64, done: Arc<AtomicBool>) -> Self {
            let channels = usize::from(audio.channels.max(1));
            let frames = audio.samples.len() / channels;
            let step = f64::from(audio.sample_rate.max(1)) / device_rate.max(1.0);
            Cursor {
                samples: audio.samples,
                channels,
                frames,
                step,
                pos: 0.0,
                done,
            }
        }

        fn fill(&mut self, out: &mut [f32], out_channels: usize) {
            for frame in out.chunks_mut(out_channels) {
                let i = self.pos as usize;
                if i >= self.frames {
                    frame.iter_mut().for_each(|s| *s = 0.0);
                    self.done.store(true, Ordering::Relaxed);
                    continue;
                }
                let frac = (self.pos - i as f64) as f32;
                let next = if i + 1 < self.frames { i + 1 } else { i };
                for (c, slot) in frame.iter_mut().enumerate() {
                    let ch = c % self.channels;
                    let a = self.samples[i * self.channels + ch];
                    let b = self.samples[next * self.channels + ch];
                    *slot = a + (b - a) * frac;
                }
                self.pos += self.step;
            }
        }
    }
}

/// Whether `name` is an executable file on the PATH of this process.
pub fn on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&path).any(|dir| crate::executable_file(&dir.join(&exe)))
}

/// Start `program` with `args`, output discarded, and return the child to track.
pub fn spawn(program: &str, args: &[String]) -> io::Result<Option<Child>> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Some)
}

/// The command line that plays `path` with `backend`, starting `start_sec` seconds in.
///
/// `None` when the backend cannot start at that position (only ffplay seeks); a start at 0 is always possible.
/// ffplay's flags and `-ss` come before the file, as Python `_spawn_ffplay` orders them; `-ss` is printed with two
/// decimals as Python's `f"{start_at:.2f}"`.
pub fn argv(backend: Backend, path: &Path, start_sec: f64) -> Option<Vec<String>> {
    if backend == Backend::Native {
        // Native playback runs in-process (`start_native`); there is no command line to build.
        return None;
    }
    let seek = start_sec > 0.0;
    if seek && !backend.can_seek() {
        return None;
    }
    let mut args: Vec<String> = Vec::new();
    if backend == Backend::Ffplay {
        args.extend(
            ["-nodisp", "-autoexit", "-nostats", "-loglevel", "quiet"]
                .iter()
                .map(|s| s.to_string()),
        );
        if seek {
            args.push("-ss".to_string());
            args.push(format!("{start_sec:.2}"));
        }
    }
    args.push(path.to_string_lossy().into_owned());
    Some(args)
}

/// The REPL's audition: one preview at a time, replaced by each new render. A missing player is said
/// once at start, not per line, and never stops the session.
pub struct Preview {
    backend: Option<Backend>,
    native: Option<NativePlayback>,
    child: Option<Child>,
}

impl Preview {
    /// A preview that plays nothing (`play` false), or one that reports a missing player once.
    pub fn new(play: bool) -> Self {
        let backend = if play {
            let found = detect(on_path);
            if found.is_none() {
                crate::errln!(
                    "no player found (ffplay, afplay, paplay, aplay): the renders are exported only"
                );
            }
            found
        } else {
            None
        };
        Preview {
            backend,
            native: None,
            child: None,
        }
    }

    /// Stop the running preview (if any) and play `wav` instead.
    pub fn play(&mut self, wav: &Path) {
        self.stop();
        let Some(backend) = self.backend else {
            return;
        };
        // The renderer writes the WAV first and the MP3 beside it second: give the WAV a moment to land.
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(2) && std::fs::metadata(wav).is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        if backend == Backend::Native {
            match start_native(wav) {
                Ok(p) => self.native = Some(p),
                Err(e) => crate::errln!("cannot play {}: {e}", wav.display()),
            }
            return;
        }
        let Some(args) = argv(backend, wav, 0.0) else {
            crate::errln!("{} cannot play {}", backend.program(), wav.display());
            return;
        };
        match spawn(backend.program(), &args) {
            Ok(child) => self.child = child,
            Err(e) => crate::errln!("cannot start {}: {e}", backend.program()),
        }
    }

    /// Stop the preview and wait for the player to exit.
    pub fn stop(&mut self) {
        if let Some(mut p) = self.native.take() {
            p.stop();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A render name's stamp, `YYYYMMDD-HHMMSS` in UTC (the reference's `name_suffix` form).
pub fn stamp(now: std::time::SystemTime) -> String {
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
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
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_prefers_ffplay_then_the_platform_players() {
        assert_eq!(detect(|_| true), Some(Backend::Ffplay));
        if NATIVE_HOST {
            // macOS and Windows: the in-process rung is always present and comes before the platform players.
            assert_eq!(detect(|p| p != "ffplay"), Some(Backend::Native));
            assert_eq!(detect(|_| false), Some(Backend::Native));
        } else {
            assert_eq!(detect(|p| p != "ffplay"), Some(Backend::Afplay));
            assert_eq!(detect(|p| p == "aplay"), Some(Backend::Aplay));
            assert_eq!(
                detect(|p| p == "paplay" || p == "aplay"),
                Some(Backend::Paplay)
            );
            assert_eq!(detect(|_| false), None);
        }
    }

    #[test]
    fn ffplay_argv_matches_python_spawn_order() {
        let f = Path::new("/out/grain_cut320_x_20260724-044212.wav");
        assert_eq!(
            argv(Backend::Ffplay, f, 0.0),
            Some(
                [
                    "-nodisp",
                    "-autoexit",
                    "-nostats",
                    "-loglevel",
                    "quiet",
                    "/out/grain_cut320_x_20260724-044212.wav"
                ]
                .map(String::from)
                .to_vec()
            )
        );
        assert_eq!(
            argv(Backend::Ffplay, f, 12.5),
            Some(
                [
                    "-nodisp",
                    "-autoexit",
                    "-nostats",
                    "-loglevel",
                    "quiet",
                    "-ss",
                    "12.50",
                    "/out/grain_cut320_x_20260724-044212.wav",
                ]
                .map(String::from)
                .to_vec()
            )
        );
    }

    #[test]
    fn platform_players_take_the_file_alone_and_cannot_seek() {
        let f = Path::new("a.wav");
        assert_eq!(
            argv(Backend::Aplay, f, 0.0),
            Some(vec!["a.wav".to_string()])
        );
        assert_eq!(
            argv(Backend::Afplay, f, 0.0),
            Some(vec!["a.wav".to_string()])
        );
        assert_eq!(
            argv(Backend::Paplay, f, 0.0),
            Some(vec!["a.wav".to_string()])
        );
        assert_eq!(argv(Backend::Aplay, f, 3.0), None);
        assert!(!Backend::Afplay.can_seek() && Backend::Ffplay.can_seek());
    }

    #[test]
    fn native_is_detected_only_on_macos_and_windows() {
        assert_eq!(Backend::Native.available(|_| false), NATIVE_HOST);
        assert_eq!(Backend::Native.available(|_| true), NATIVE_HOST);
        assert!(Backend::Afplay.available(|p| p == "afplay"));
        assert!(!Backend::Afplay.available(|_| false));
    }

    #[test]
    fn native_has_no_command_line() {
        assert_eq!(argv(Backend::Native, Path::new("a.wav"), 0.0), None);
        assert!(!Backend::Native.can_seek());
    }

    #[test]
    #[cfg(unix)]
    fn a_non_executable_file_on_path_is_not_a_player() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("gk-player-on-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ffplay");
        std::fs::write(&file, b"not a player").unwrap();
        assert!(!crate::executable_file(&file));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(crate::executable_file(&file));
        assert!(!crate::executable_file(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_is_utc_civil_time() {
        // 2026-07-24T04:42:12Z, the reference's `name_suffix` example.
        let t = std::time::UNIX_EPOCH + Duration::from_secs(1_784_868_132);
        assert_eq!(stamp(t), "20260724-044212");
        assert_eq!(stamp(std::time::UNIX_EPOCH), "19700101-000000");
    }
}
