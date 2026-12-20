//! Library target of gk-cli: the script runner, its audition player and SOURCE resolution, shared by the
//! `gk` binary and the tests.

pub mod lang;
pub mod lib_cmd;
pub mod source;

use std::process::ExitCode;

/// `which_on_path`: the first PATH entry that holds `binary` (the recorder ladder's lookup).
pub fn which_on_path(binary: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// Parse `--pick N` (1-based): a non-numeric word says so; a numeric word that overflows is
/// "too large" (or "must be >= 1" when negative), not "not a number".
pub fn parse_pick(v: &str) -> Result<usize, String> {
    match v.parse::<i128>() {
        Ok(n) => {
            if n < 1 {
                return Err(format!("--pick must be >= 1, not {n}"));
            }
            usize::try_from(n).map_err(|_| format!("--pick is too large, not {v:?}"))
        }
        Err(_) => {
            let digits = v.strip_prefix(['+', '-']).unwrap_or(v);
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                if v.starts_with('-') {
                    return Err(format!("--pick must be >= 1, not {v}"));
                }
                return Err(format!("--pick is too large, not {v:?}"));
            }
            Err(format!("--pick takes a number, not {v:?}"))
        }
    }
}

/// `--list-inputs`: print capture backends, sources and holders, then return its exit code
/// (0 when a backend exists, 1 when none does). Shared by the global parser and `gk lib`.
pub fn list_inputs_exit() -> ExitCode {
    let holders = gk_capture::who_holds_capture();
    let (lines, code) =
        gk_capture::list_inputs_report(which_on_path, gk_capture::run_stdout, &holders);
    for line in lines {
        println!("{line}");
    }
    ExitCode::from(code as u8)
}
