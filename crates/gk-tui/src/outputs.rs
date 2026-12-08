//! The Outputs panel (Ctrl+O) as a headless model (Python `tui/widgets/output_panel.py`): the list of renders in the
//! output directory, newest first, the selection, and the playback status line.
//!
//! Python behaviour kept on purpose:
//! - Only `.mp3` and `.wav` files are listed, newest first by modification time; the list is capped at `MAX_LIST`
//!   and the cut is shown as a trailing row that is not playable, never silent.
//! - Each row reads `name · size · age`; the newest row is selected after a refresh.
//! - `g` rescans the directory.
//!
//! Playback shells out to the platform player (`player`): space plays the selected file from the start, `s` stops it.
//! The status line reads `▶ <pos>  ·  <name>` while playing and `⏹ stopped  ·  <name>` after, as Python `_status_text`.
//! The position is the wall time since the spawn, not the player's own clock.
//!
//! Not wired yet: pause (space while playing says so in `note`) and seek (`.` and `,`, which need ffplay). With no
//! player on PATH the status line is the Python no-player text and space says so in `note`.

use std::io;
use std::path::Path;
use std::process::Child;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::player::{self, Backend, NativePlayback};

/// Extensions the panel lists (Python `EXTS`).
pub const EXTS: [&str; 2] = [".mp3", ".wav"];

/// The rendered list is capped to the newest N (Python `MAX_LIST`).
pub const MAX_LIST: usize = 200;

/// The status line with no player (Python `_status_text` when `_player_obj is None`).
pub const NO_PLAYER_STATUS: &str = "▶ (no player — space plays selected)";

/// Space with no player on PATH.
pub const NO_PLAYER_NOTE: &str = "No player found: install ffplay, or use afplay, paplay or aplay.";

/// Space while a file is playing: pause is not wired yet.
pub const PAUSE_NOTE: &str =
    "Pause is not wired yet: s stops, space plays the selected file from the start.";

/// `.` and `,`: seeking is not wired yet.
pub const SEEK_NOTE: &str = "Seek is not wired yet.";

/// One file in the output directory: its name, size in bytes and modification time in Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub size: u64,
    pub mtime: u64,
}

/// Python `_describe`: `name  ·  size · age ago`, with the size in MB at one decimal or in KB, and the age in
/// seconds, minutes, hours or days.
pub fn describe(output: &Output, now: u64) -> String {
    let mb = output.size as f64 / (1024.0 * 1024.0);
    let size = if mb >= 1.0 {
        format!("{mb:.1}M")
    } else {
        format!("{}K", output.size / 1024)
    };
    let age_s = now.saturating_sub(output.mtime);
    let age = if age_s < 60 {
        format!("{age_s}s")
    } else if age_s < 3600 {
        format!("{}m", age_s / 60)
    } else if age_s < 86400 {
        format!("{}h", age_s / 3600)
    } else {
        format!("{}d", age_s / 86400)
    };
    format!("{}  ·  {size} · {age} ago", output.name)
}

/// The files of `dir` that the panel lists, unsorted. A missing directory lists nothing (Python `isdir` check); a file
/// that cannot be read is skipped.
pub fn scan(dir: &Path) -> Vec<Output> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !EXTS.iter().any(|ext| name.ends_with(ext)) {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let mtime = meta
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some(Output {
                name,
                size: meta.len(),
                mtime,
            })
        })
        .collect()
}

/// Now, in Unix seconds, for the age column.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The format of a playback position: mm:ss, with hours only past an hour (Python `_fmt_pos`).
pub fn fmt_pos(sec: u64) -> String {
    let (h, m, s) = (sec / 3600, (sec % 3600) / 60, sec % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The file the player was started on. `stopped` is set by `stop` or once the player process has exited.
#[derive(Debug)]
struct Playing {
    name: String,
    child: Option<Child>,
    /// In-process playback (`Backend::Native`); `child` is `None` then.
    native: Option<NativePlayback>,
    started: Instant,
    stopped: bool,
}

/// The Outputs panel: the listed files (newest first), the number on disk, the selection, playback and the last note.
#[derive(Debug, Default)]
pub struct OutputsPanel {
    /// The listed files, newest first, at most `MAX_LIST`.
    shown: Vec<Output>,
    /// Every matching file on disk, listed or not.
    total: usize,
    /// The selected row. `None` when nothing is listed.
    cursor: Option<usize>,
    /// The file playing now, or last played.
    playing: Option<Playing>,
    /// What the last key said (empty when it did nothing to report).
    pub note: String,
}

impl Drop for OutputsPanel {
    fn drop(&mut self) {
        self.stop();
    }
}

impl OutputsPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `refresh_list`: replace the list with `files`, newest first, and select the newest row.
    pub fn refresh(&mut self, mut files: Vec<Output>) {
        // Stable sort, newest first: equal mtimes keep the order they were given in, as Python's sort does.
        files.sort_by_key(|o| std::cmp::Reverse(o.mtime));
        self.total = files.len();
        files.truncate(MAX_LIST);
        self.shown = files;
        self.cursor = if self.shown.is_empty() { None } else { Some(0) };
    }

    /// The listed files, newest first.
    pub fn shown(&self) -> &[Output] {
        &self.shown
    }

    /// How many matching files are on disk, listed or not.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The selected row index, if any.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Up and Down: move the selection, clamped to the listed rows.
    pub fn move_cursor(&mut self, row: usize) {
        if self.shown.is_empty() {
            self.cursor = None;
        } else {
            self.cursor = Some(row.min(self.shown.len() - 1));
        }
    }

    /// Python `selected_path`: the selected file's name. `None` when nothing is listed or the selection is out of range.
    pub fn selected(&self) -> Option<&str> {
        self.cursor
            .and_then(|i| self.shown.get(i))
            .map(|o| o.name.as_str())
    }

    /// The rows the panel draws: each listed file, then a trailing row naming how many older renders are on disk.
    pub fn rows(&self, now: u64) -> Vec<String> {
        let mut rows: Vec<String> = self.shown.iter().map(|o| describe(o, now)).collect();
        let hidden = self.total.saturating_sub(self.shown.len());
        if hidden > 0 {
            rows.push(format!("… {hidden} older render(s) on disk (not listed)"));
        }
        rows
    }

    /// Whether a player process is running on a file (not stopped, not exited).
    pub fn is_playing(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| !p.stopped)
    }

    /// Mark the playing file stopped once its player process has exited on its own.
    pub fn poll(&mut self) {
        if let Some(p) = self.playing.as_mut() {
            if let Some(child) = p.child.as_mut() {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    p.stopped = true;
                }
            }
            if p.native.as_ref().is_some_and(NativePlayback::finished) {
                p.stopped = true;
            }
        }
    }

    /// Python `_status_text`: the no-player text without a player; otherwise the state of the playing file.
    pub fn status_line(&self, player: Option<Backend>) -> String {
        let Some(_) = player else {
            return NO_PLAYER_STATUS.to_string();
        };
        match &self.playing {
            None => "▶ nothing loaded — select a file and press space".to_string(),
            Some(p) if p.stopped => format!("⏹ stopped  ·  {}", p.name),
            Some(p) => format!(
                "▶ {}  ·  {}",
                fmt_pos(p.started.elapsed().as_secs()),
                p.name
            ),
        }
    }

    /// Space: play the selected file from the start with `player`, replacing a file that stopped. While a file is
    /// playing, space only says that pause is not wired yet. `spawn` starts the program with its arguments; it
    /// returns the child to track, or `None` when nothing is to be tracked (tests).
    pub fn space(
        &mut self,
        dir: &Path,
        player: Option<Backend>,
        spawn: impl FnOnce(&str, &[String]) -> io::Result<Option<Child>>,
    ) {
        self.poll();
        if self.is_playing() {
            self.note = PAUSE_NOTE.to_string();
            return;
        }
        let Some(name) = self.selected().map(str::to_string) else {
            self.note = "Nothing selected to play.".to_string();
            return;
        };
        let Some(backend) = player else {
            self.note = NO_PLAYER_NOTE.to_string();
            return;
        };
        if backend == Backend::Native {
            match player::start_native(&dir.join(&name)) {
                Ok(native) => {
                    self.playing = Some(Playing {
                        name,
                        child: None,
                        native: Some(native),
                        started: Instant::now(),
                        stopped: false,
                    });
                    self.note.clear();
                }
                Err(e) => self.note = format!("Could not start native playback: {e}"),
            }
            return;
        }
        let Some(args) = player::argv(backend, &dir.join(&name), 0.0) else {
            self.note = format!("{} cannot start {name}.", backend.program());
            return;
        };
        match spawn(backend.program(), &args) {
            Ok(child) => {
                self.playing = Some(Playing {
                    name,
                    child,
                    native: None,
                    started: Instant::now(),
                    stopped: false,
                });
                self.note.clear();
            }
            Err(e) => self.note = format!("Could not start {}: {e}", backend.program()),
        }
    }

    /// `s`: stop the playing file, killing its player process if it is still running.
    pub fn stop(&mut self) {
        self.poll();
        if let Some(p) = self.playing.as_mut() {
            if !p.stopped {
                if let Some(child) = p.child.as_mut() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                if let Some(native) = p.native.as_mut() {
                    native.stop();
                }
                p.stopped = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64, mtime: u64) -> Output {
        Output {
            name: name.to_string(),
            size,
            mtime,
        }
    }

    #[test]
    fn a_row_reads_name_size_and_age_as_python_does() {
        let now = 100_000;
        assert_eq!(
            describe(&file("a.wav", 3 * 1024 * 1024 / 2, now - 5), now),
            "a.wav  ·  1.5M · 5s ago"
        );
        assert_eq!(
            describe(&file("b.mp3", 4 * 1024, now - 90), now),
            "b.mp3  ·  4K · 1m ago"
        );
        assert_eq!(
            describe(&file("c.mp3", 0, now - 3 * 3600), now),
            "c.mp3  ·  0K · 3h ago"
        );
        assert_eq!(
            describe(&file("d.wav", 1, 1), 2 * 86400 + 1),
            "d.wav  ·  0K · 2d ago"
        );
    }

    #[test]
    fn a_future_mtime_reads_as_zero_seconds_old() {
        assert_eq!(
            describe(&file("e.wav", 2048, 200), 100),
            "e.wav  ·  2K · 0s ago"
        );
    }

    #[test]
    fn refresh_sorts_newest_first_selects_the_top_and_caps_the_list() {
        let mut panel = OutputsPanel::new();
        panel.refresh(vec![
            file("old.wav", 1, 1),
            file("new.wav", 1, 9),
            file("mid.mp3", 1, 5),
        ]);
        assert_eq!(panel.shown().len(), 3);
        assert_eq!(panel.selected(), Some("new.wav"));
        assert_eq!(panel.total(), 3);

        let many: Vec<Output> = (0..(MAX_LIST as u64 + 7))
            .map(|i| file(&format!("f{i}.wav"), 1, i))
            .collect();
        panel.refresh(many);
        assert_eq!(panel.shown().len(), MAX_LIST);
        assert_eq!(panel.total(), MAX_LIST + 7);
        let rows = panel.rows(1_000_000);
        assert_eq!(rows.len(), MAX_LIST + 1);
        assert_eq!(
            rows.last().map(String::as_str),
            Some("… 7 older render(s) on disk (not listed)")
        );
    }

    #[test]
    fn an_empty_list_selects_nothing_and_the_cursor_clamps() {
        let mut panel = OutputsPanel::new();
        panel.refresh(Vec::new());
        assert_eq!(panel.cursor(), None);
        assert_eq!(panel.selected(), None);
        panel.move_cursor(3);
        assert_eq!(panel.cursor(), None);

        panel.refresh(vec![file("a.wav", 1, 1), file("b.wav", 1, 2)]);
        panel.move_cursor(9);
        assert_eq!(panel.selected(), Some("a.wav"));
    }

    #[test]
    fn with_no_player_the_line_is_the_python_text_and_space_says_so() {
        let mut panel = OutputsPanel::new();
        panel.refresh(vec![file("a.wav", 1, 1)]);
        assert_eq!(panel.status_line(None), NO_PLAYER_STATUS);
        panel.space(Path::new("/out"), None, |_, _| {
            panic!("no player, nothing to spawn")
        });
        assert_eq!(panel.note, NO_PLAYER_NOTE);
        assert!(!panel.is_playing());
    }

    #[test]
    fn space_plays_the_selected_file_from_the_start_and_s_stops_it() {
        let mut panel = OutputsPanel::new();
        panel.refresh(vec![file("a.wav", 1, 1)]);
        assert_eq!(
            panel.status_line(Some(Backend::Ffplay)),
            "▶ nothing loaded — select a file and press space"
        );
        let mut seen: Vec<String> = Vec::new();
        let mut program = String::new();
        panel.space(Path::new("/out"), Some(Backend::Ffplay), |p, args| {
            program = p.to_string();
            seen = args.to_vec();
            Ok(None)
        });
        assert_eq!(program, "ffplay");
        assert_eq!(
            seen,
            ["-nodisp", "-autoexit", "-nostats", "-loglevel", "quiet",]
                .iter()
                .map(|s| s.to_string())
                .chain(std::iter::once(
                    Path::new("/out")
                        .join("a.wav")
                        .to_string_lossy()
                        .into_owned(),
                ))
                .collect::<Vec<String>>()
        );
        assert!(panel.is_playing());
        assert!(panel.note.is_empty());
        assert_eq!(panel.status_line(Some(Backend::Ffplay)), "▶ 0:00  ·  a.wav");

        panel.space(Path::new("/out"), Some(Backend::Ffplay), |_, _| {
            panic!("pause is not wired")
        });
        assert_eq!(panel.note, PAUSE_NOTE);

        panel.stop();
        assert!(!panel.is_playing());
        assert_eq!(
            panel.status_line(Some(Backend::Ffplay)),
            "⏹ stopped  ·  a.wav"
        );
    }

    #[test]
    fn a_player_that_cannot_start_says_so_and_nothing_plays() {
        let mut panel = OutputsPanel::new();
        panel.refresh(vec![file("a.wav", 1, 1)]);
        panel.space(Path::new("/out"), Some(Backend::Aplay), |_, _| {
            Err(io::Error::other("no such file"))
        });
        assert_eq!(panel.note, "Could not start aplay: no such file");
        assert!(!panel.is_playing());
    }

    #[test]
    fn positions_read_as_python_fmt_pos() {
        assert_eq!(fmt_pos(0), "0:00");
        assert_eq!(fmt_pos(42), "0:42");
        assert_eq!(fmt_pos(75), "1:15");
        assert_eq!(fmt_pos(3723), "1:02:03");
    }

    #[test]
    fn scan_lists_only_mp3_and_wav_files_and_a_missing_dir_lists_nothing() {
        assert!(scan(Path::new("/nonexistent/gk-outputs-test")).is_empty());
        let dir = std::env::temp_dir().join(format!("gk-outputs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("keep.wav"), b"RIFF").unwrap();
        std::fs::write(dir.join("keep.mp3"), b"ID3").unwrap();
        std::fs::write(dir.join("skip.txt"), b"x").unwrap();
        let mut names: Vec<String> = scan(&dir).into_iter().map(|o| o.name).collect();
        names.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, vec!["keep.mp3".to_string(), "keep.wav".to_string()]);
    }
}
