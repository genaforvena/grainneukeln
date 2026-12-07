//! The crash log that Ctrl+T shows (Python `tui/app.py` `action_open_crash_log`, path from `tui/state.py` `CRASH_LOG`).
//! Only the reading side is here: the record writer (stamp, recipe, traceback) lands with the grind's crash path.

use std::path::PathBuf;

/// Python `CRASH_LOG`: `$GRAINNEUKELN_CRASH_LOG` when set (even empty), else `~/.mesh/grainneukeln-crash.log`.
/// `~` is `$HOME`, or `%USERPROFILE%` where HOME is unset.
pub fn default_crash_log_path() -> PathBuf {
    if let Some(p) = std::env::var_os("GRAINNEUKELN_CRASH_LOG") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".mesh").join("grainneukeln-crash.log")
}

/// The last crash block, whole (Python `action_open_crash_log`): the log is split on "\n[", the blocks that name
/// CRASH are kept, and the last one is shown with its "[" back. A log with no CRASH block shows as it is.
pub fn last_record(text: &str) -> String {
    let blocks: Vec<&str> = text.split("\n[").filter(|b| b.contains("CRASH")).collect();
    let last = match blocks.last() {
        Some(block) => format!("[{block}"),
        None => text.to_string(),
    };
    last.trim().to_string()
}

/// One crash record (Python `engine._record_crash`): what the grind was asked for, where its source came
/// from, and the exception with its traceback. `traceback` is the text the Python `traceback` module gives,
/// ending in a newline. Rust has no Python frames, so the port puts the Rust error text there.
pub struct CrashRecord<'a> {
    /// `%Y-%m-%dT%H:%M:%S`, supplied by the caller (the port keeps no clock of its own).
    pub stamp: &'a str,
    /// The one-line recipe (`recipe::config_to_recipe`).
    pub recipe: &'a str,
    /// The source path; `None` or empty reads `(unknown)`, as Python `source_path or '(unknown)'`.
    pub source: Option<&'a str>,
    pub audio_samples: usize,
    pub beats: usize,
    pub exception_type: &'a str,
    pub exception_msg: &'a str,
    pub traceback: &'a str,
}

/// The text Python appends for one record: a blank line, `[stamp] CRASH`, then the indented fields and the
/// traceback block (`_record_crash`'s f-string, byte for byte).
pub fn format_record(r: &CrashRecord) -> String {
    let source = r.source.filter(|s| !s.is_empty()).unwrap_or("(unknown)");
    format!(
        "\n[{stamp}] CRASH\n  recipe: {recipe}\n  source: {source}\n  audio_samples: {audio}\n  beats: {beats}\n  exception: {ty}: {msg}\n  traceback:\n{tb}\n",
        stamp = r.stamp,
        recipe = r.recipe,
        source = source,
        audio = r.audio_samples,
        beats = r.beats,
        ty = r.exception_type,
        msg = r.exception_msg,
        tb = r.traceback,
    )
}

/// Append one record to the log, creating its directory (Python `os.makedirs` then append-only `open`).
/// Best-effort like Python: the caller ignores the error so a failed write never masks the grind's own error.
pub fn append_record(path: &std::path::Path, r: &CrashRecord) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(format_record(r).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::last_record;

    #[test]
    fn shows_the_last_crash_block_whole_with_its_bracket() {
        let log = "[2026-12-01T00:00:00Z] CRASH\n  recipe: m-rw l250\n[2026-12-02T00:00:00Z] CRASH\n  source: b.wav\nTraceback (most recent call last):\n  raise X\n";
        assert_eq!(
            last_record(log),
            "[2026-12-02T00:00:00Z] CRASH\n  source: b.wav\nTraceback (most recent call last):\n  raise X"
        );
    }

    #[test]
    fn a_log_without_a_crash_block_shows_as_it_is() {
        assert_eq!(last_record("  note\n"), "note");
    }
}
