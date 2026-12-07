//! Cutter for the grainneukeln Rust port (Python `cutter/sample_cut_tool.py`). Seam 9 skeleton.
//!
//! So far: the `help` text, byte for byte as Python's `print_help` prints it. `src/help.txt` is a
//! copy of `tests/reference/cutter_help_golden.txt`; `tests/help_golden.rs` fails if the two drift.

/// The cutter's `help` output (Python `print_help`), exact bytes.
pub const HELP_TEXT: &str = include_str!("help.txt");

#[cfg(test)]
mod tests {
    use super::HELP_TEXT;

    #[test]
    fn help_text_starts_with_usage_header() {
        assert!(HELP_TEXT.starts_with("Usage:\n"));
    }
}
