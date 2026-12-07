//! The Uxn panel (Ctrl+6) as a headless model: the two toggles, the ROM path and the tick count, and whether a
//! ROM-driven run is possible (Python `tui/widgets/uxn_panel.py`: `resolved_rom`, `readiness`, `on_input_changed`).
//!
//! The Rust port runs the ROM in the `gk-uxn` VM, so there is no external `uxncli` to look for; readiness is the ROM
//! file alone. The preview (a dry tick of the ROM that prints the plan) is not ported yet.

use std::path::Path;

use crate::params::py_digits;

/// The ROM the run uses: the typed path, or the vendored default when the field is blank (Python `resolved_rom`).
pub fn resolved_rom(typed: &str, default_rom: &str) -> String {
    let t = typed.trim();
    if t.is_empty() {
        default_rom.to_string()
    } else {
        t.to_string()
    }
}

/// Python `readiness()` for the ROM half: `Ok` names the ROM, `Err` says why a ROM-driven run cannot start.
pub fn readiness(rom: &str, rom_is_file: bool) -> Result<String, String> {
    if !rom_is_file {
        return Err(format!("ROM not found: {rom}"));
    }
    let name = Path::new(rom)
        .file_name()
        .map_or_else(|| rom.to_string(), |n| n.to_string_lossy().into_owned());
    Ok(format!("✓ {name}"))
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
    fn a_blank_rom_resolves_to_the_default_and_a_typed_one_is_kept() {
        assert_eq!(
            resolved_rom("  ", "uxn_ctrl/paramgen.rom"),
            "uxn_ctrl/paramgen.rom"
        );
        assert_eq!(resolved_rom(" my.rom ", "x"), "my.rom");
    }

    #[test]
    fn readiness_names_the_rom_or_says_it_is_missing() {
        assert_eq!(
            readiness("a/b/paramgen.rom", true),
            Ok("✓ paramgen.rom".to_string())
        );
        assert_eq!(
            readiness("nope.rom", false),
            Err("ROM not found: nope.rom".to_string())
        );
        assert_eq!(
            status_line(&readiness("nope.rom", false)),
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
