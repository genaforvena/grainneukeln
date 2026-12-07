//! The Outputs panel (Ctrl+O) as a headless model (Python `tui/widgets/output_panel.py`): the list of renders in the
//! output directory, newest first, the selection, and the playback status line.
//!
//! Python behaviour kept on purpose:
//! - Only `.mp3` and `.wav` files are listed, newest first by modification time; the list is capped at `MAX_LIST`
//!   and the cut is shown as a trailing row that is not playable, never silent.
//! - Each row reads `name · size · age`; the newest row is selected after a refresh.
//! - `g` rescans the directory.
//!
//! Not ported: playback. The Python panel drives a `Player`; the pure-Rust build has no audio output (ALSA and
//! similar need a system library), so the transport keys (space, s, `.`, `,`) do nothing and say so in `note`.
//! The status line keeps the Python no-player text.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Extensions the panel lists (Python `EXTS`).
pub const EXTS: [&str; 2] = [".mp3", ".wav"];

/// The rendered list is capped to the newest N (Python `MAX_LIST`).
pub const MAX_LIST: usize = 200;

/// The status line with no player (Python `_status_text` when `_player_obj is None`).
pub const NO_PLAYER_STATUS: &str = "▶ (no player — space plays selected)";

/// What the transport keys say in the Rust build, which has no audio output yet.
pub const NO_AUDIO_NOTE: &str =
    "Playback is not in the Rust build yet: no pure-Rust audio output (decision pending).";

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

/// The Outputs panel: the listed files (newest first), the number on disk, the selection and the last note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputsPanel {
    /// The listed files, newest first, at most `MAX_LIST`.
    shown: Vec<Output>,
    /// Every matching file on disk, listed or not.
    total: usize,
    /// The selected row. `None` when nothing is listed.
    cursor: Option<usize>,
    /// What the transport keys last said (empty until one is pressed).
    pub note: String,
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

    /// The playback status line. The Rust build has no player, so this is always the Python no-player text.
    pub fn status_line(&self) -> &'static str {
        NO_PLAYER_STATUS
    }

    /// A transport key (space, s, `.`, `,`). Nothing plays; the note says why.
    pub fn transport_key(&mut self) {
        self.note = NO_AUDIO_NOTE.to_string();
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
    fn the_transport_keys_say_playback_is_not_ported_and_the_line_is_the_no_player_text() {
        let mut panel = OutputsPanel::new();
        assert_eq!(panel.status_line(), NO_PLAYER_STATUS);
        assert!(panel.note.is_empty());
        panel.transport_key();
        assert_eq!(panel.note, NO_AUDIO_NOTE);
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
