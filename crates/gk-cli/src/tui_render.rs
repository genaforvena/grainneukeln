//! The render the TUI's Run panel calls: the same `grainneukeln-cli` binary the operator runs, so the TUI and the
//! CLI share one engine byte for byte. The TUI passes the source, the amc words and the output directory; the
//! binary writes the WAV and prints `wrote <path> (...)`, which is read back here.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// True once this process has rendered through the CLI. Python's TUI renders every mix in one process, so only
/// the first render draws the `librosa.effects` import word; later renders say so with `--effects-imported`.
static RENDERED: AtomicBool = AtomicBool::new(false);

/// Run `cli [--series-label LABEL] <source> <dest_dir> <tokens...>` and return the path it wrote. `label` names
/// one combination of a series (Python `name_suffix`), so each combination's file is distinct. A failed run gives
/// the last line it printed to stderr as the reason.
pub fn render_with_cli(
    cli: &Path,
    source: &str,
    tokens: &[String],
    dest_dir: &str,
    label: Option<&str>,
    wav_export: bool,
) -> Result<String, String> {
    let mut command = Command::new(cli);
    if let Some(label) = label {
        command.arg("--series-label").arg(label);
    }
    if !wav_export {
        command.arg("--mp3-only");
    }
    if RENDERED.load(Ordering::Relaxed) {
        command.arg("--effects-imported");
    }
    let out = command
        .arg(source)
        .arg(dest_dir)
        .args(tokens)
        .output()
        .map_err(|e| format!("cannot start {}: {e}", cli.display()))?;
    RENDERED.store(true, Ordering::Relaxed);
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let reason = stderr.lines().rev().find(|l| !l.trim().is_empty());
        return Err(reason.unwrap_or("the render failed").trim().to_string());
    }
    parse_wrote(&stdout).ok_or_else(|| format!("no output path in: {}", stdout.trim()))
}

/// The path from the CLI's `wrote <path> (<frames> frames at <rate> Hz, seed <n>)` line.
pub fn parse_wrote(stdout: &str) -> Option<String> {
    let line = stdout.lines().find_map(|l| l.strip_prefix("wrote "))?;
    let end = line.rfind(" (")?;
    Some(line[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_written_path_is_read_back_from_the_cli_line() {
        let out = "wrote /tmp/a b/clip_rw.wav (74088 frames at 22050 Hz, seed 0)\n";
        assert_eq!(parse_wrote(out).as_deref(), Some("/tmp/a b/clip_rw.wav"));
        assert_eq!(parse_wrote("nothing here\n"), None);
    }
}
