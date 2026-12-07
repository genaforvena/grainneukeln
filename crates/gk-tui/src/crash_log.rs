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
