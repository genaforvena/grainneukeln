//! Playback backends for the Outputs panel (Python `tui/player.py`, owner decision 2026-12-07: shell out to the
//! platform player, no audio library in the binary).
//!
//! Detection order: `ffplay` first (Python's own player, the only one that can start mid-file, so the `.` and `,`
//! seek keys need it), then `afplay` (macOS), `paplay` and `aplay`. The file is passed as the last argument.
//! `argv` is the exact command line; Python's `FFPlayPlayer._spawn_ffplay` gives the ffplay form.
//!
//! `argv` decides the command line and `spawn` starts it with its output discarded. Pausing and seeking are not
//! wired yet; the Outputs panel (see `outputs`) owns the transport state.

use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A platform player the Outputs panel can shell out to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Ffplay,
    Afplay,
    Paplay,
    Aplay,
}

impl Backend {
    /// Detection order (first found on PATH wins).
    pub const ORDER: [Backend; 4] = [
        Backend::Ffplay,
        Backend::Afplay,
        Backend::Paplay,
        Backend::Aplay,
    ];

    /// The program name looked up on PATH.
    pub fn program(self) -> &'static str {
        match self {
            Backend::Ffplay => "ffplay",
            Backend::Afplay => "afplay",
            Backend::Paplay => "paplay",
            Backend::Aplay => "aplay",
        }
    }

    /// Whether the player can start at a position other than the beginning of the file.
    pub fn can_seek(self) -> bool {
        matches!(self, Backend::Ffplay)
    }
}

/// The first backend `on_path` reports present, in `Backend::ORDER`.
pub fn detect(on_path: impl Fn(&str) -> bool) -> Option<Backend> {
    Backend::ORDER.into_iter().find(|b| on_path(b.program()))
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
    std::env::split_paths(&path).any(|dir| dir.join(&exe).is_file())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_prefers_ffplay_then_the_platform_players() {
        assert_eq!(detect(|_| true), Some(Backend::Ffplay));
        assert_eq!(detect(|p| p != "ffplay"), Some(Backend::Afplay));
        assert_eq!(detect(|p| p == "aplay"), Some(Backend::Aplay));
        assert_eq!(
            detect(|p| p == "paplay" || p == "aplay"),
            Some(Backend::Paplay)
        );
        assert_eq!(detect(|_| false), None);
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
}
