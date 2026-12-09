//! The Uxn panel (Ctrl+6) as a headless model: the two toggles, the ROM path and the tick count, and whether a
//! ROM-driven run is possible (Python `tui/widgets/uxn_panel.py`: `resolved_rom`, `readiness`, `on_input_changed`).
//!
//! The Rust port runs the ROM in the `gk-uxn` VM, so there is no external `uxncli` to look for; readiness is the ROM
//! file alone. The preview (a dry tick of the ROM that prints the plan) is in `app.rs` (`uxn_preview`).

use std::path::Path;

use crate::params::py_digits;

/// The name the panel shows for the ROM a run uses. A blank field means the compiled-in default (Python
/// `resolved_rom` points at the vendored file, which a release binary does not have next to it).
pub fn rom_name(typed: &str) -> String {
    let t = typed.trim();
    if t.is_empty() {
        return "paramgen.rom".to_string();
    }
    Path::new(t)
        .file_name()
        .map_or_else(|| t.to_string(), |n| n.to_string_lossy().into_owned())
}

/// The ROM bytes a preview or run ticks: the compiled-in default for a blank field, else the typed file.
pub fn load_rom(typed: &str) -> Result<Vec<u8>, String> {
    let t = typed.trim();
    if t.is_empty() {
        return Ok(gk_uxn::DEFAULT_ROM.to_vec());
    }
    if !Path::new(t).is_file() {
        return Err(format!("ROM not found: {t}"));
    }
    std::fs::read(t).map_err(|e| format!("cannot read ROM {t}: {e}"))
}

/// Python `readiness()` for the ROM half: `Ok` names the ROM, `Err` says why a ROM-driven run cannot start.
pub fn readiness(typed: &str) -> Result<String, String> {
    load_rom(typed).map(|_| format!("✓ {}", rom_name(typed)))
}

/// The status label as Python shows it: the message as is when ready, with a warning mark when not.
pub fn status_line(readiness: &Result<String, String>) -> String {
    match readiness {
        Ok(msg) => msg.clone(),
        Err(msg) => format!("⚠ {msg}"),
    }
}

/// Python `int(event.value)` for the tick field: a text that does not parse keeps the last valid value.
pub fn parse_ticks(text: &str, last: i64) -> i64 {
    py_digits(text.trim()).parse::<i64>().unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_rom_is_the_compiled_in_one_and_a_missing_file_is_said() {
        assert_eq!(load_rom("  ").unwrap(), gk_uxn::DEFAULT_ROM);
        assert_eq!(readiness(""), Ok("✓ paramgen.rom".to_string()));
        assert_eq!(
            status_line(&readiness("nope.rom")),
            "⚠ ROM not found: nope.rom"
        );
    }

    #[test]
    fn ticks_follow_python_int_and_keep_the_last_valid_value() {
        assert_eq!(parse_ticks(" 12 ", 8), 12);
        assert_eq!(parse_ticks("1_000", 8), 1000);
        assert_eq!(parse_ticks("1__0", 8), 8);
        assert_eq!(parse_ticks("", 8), 8);
    }
}
