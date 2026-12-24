//! Library target of gk-cli: the script runner, its audition player and SOURCE resolution, shared by the
//! `gk` binary and the tests.

pub mod lang;
pub mod lib_cmd;
pub mod source;

use std::path::Path;
use std::process::ExitCode;

/// Write to stdout like `print!`, but a closed pipe (`gk patterns | head -1`) is not a panic:
/// stdout's write error (BrokenPipe) is dropped instead of aborting with Rust's panic message
/// and exit 101.
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = write!(std::io::stdout().lock(), $($arg)*);
    }};
}

/// Write a line to stdout like `println!`, but a closed pipe (`gk patterns | head -1`) is not a
/// panic; see [`out`].
#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout().lock(), $($arg)*);
    }};
}

/// Write to stderr like `eprint!`, but a closed pipe (`gk ... 2>&1 | head -1`) is not a panic:
/// stderr's write error (BrokenPipe) is dropped instead of aborting with Rust's panic message
/// and exit 101.
#[macro_export]
macro_rules! err {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = write!(std::io::stderr().lock(), $($arg)*);
    }};
}

/// Write a line to stderr like `eprintln!`, but a closed pipe is not a panic; see [`err`].
#[macro_export]
macro_rules! errln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), $($arg)*);
    }};
}

/// Whether `path` is a regular file the OS can execute. `is_file` alone accepts a stray
/// non-executable file on PATH, which was then reported as a backend and failed on use instead of
/// falling through to the next one.
pub(crate) fn executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// `which_on_path`: the first PATH entry that holds an executable `binary` (the recorder ladder's lookup).
pub fn which_on_path(binary: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| executable_file(candidate))
        .map(|p| p.to_string_lossy().into_owned())
}

/// Quote a word for a copy-pasteable shell command. Plain paths stay bare (`song.wav`); a word
/// with a space, quote or shell metacharacter is single-quoted with `'` as `'\''` (novice
/// PROGRAM #2847: the needs-a-script hint printed `my song.wav` bare, so the suggested command
/// split the source in two when copied).
pub fn shell_arg(word: &str) -> String {
    let safe = !word.is_empty()
        && word.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'%' | b'+' | b',' | b'=' | b'~'
                )
        });
    if safe {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// A word that failed integer parsing but looks like one: `Some(true)` for an all-digit word
/// with a leading `-` (or `+`), `None` for anything else (letters, empty, fractional).
pub fn integer_word_negative(v: &str) -> Option<bool> {
    let (neg, digits) = match v.as_bytes().first() {
        Some(b'-') => (true, &v[1..]),
        Some(b'+') => (false, &v[1..]),
        _ => (false, v),
    };
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(neg)
    } else {
        None
    }
}

/// Parse `--pick N` (1-based): a non-numeric word says so; a numeric word that overflows is
/// "too large" (or "must be >= 1" when negative), not "not a number". A fractional, non-finite
/// or scientific-notation word is named with its reason instead of claiming it is not a number.
pub fn parse_pick(v: &str) -> Result<usize, String> {
    match v.parse::<i128>() {
        Ok(n) => {
            if n < 1 {
                return Err(format!("--pick must be >= 1, not {n}"));
            }
            usize::try_from(n).map_err(|_| format!("--pick is too large, not {v:?}"))
        }
        Err(_) => match integer_word_negative(v) {
            Some(true) => Err(format!("--pick must be >= 1, not {v}")),
            Some(false) => Err(format!("--pick is too large, not {v:?}")),
            None => {
                if v.is_empty() {
                    return Err("--pick needs a number >= 1 (e.g. --pick 2)".to_string());
                }
                match v.parse::<f64>() {
                    Ok(f) if !f.is_finite() => Err(format!(
                        "--pick must be a finite whole number >= 1, got {v:?} (e.g. --pick 2)"
                    )),
                    Ok(f) if f < 1.0 => {
                        Err(format!("--pick must be >= 1, not {v:?} (e.g. --pick 2)"))
                    }
                    Ok(_) => Err(format!(
                        "--pick must be a whole number >= 1, got {v:?} (e.g. --pick 2)"
                    )),
                    Err(_) => Err(format!("--pick takes a number, not {v:?}")),
                }
            }
        },
    }
}

/// `--list-inputs`: print capture backends, sources and holders, then return its exit code
/// (0 when a backend exists, 1 when none does). Shared by the global parser and `gk lib`.
pub fn list_inputs_exit() -> ExitCode {
    let holders = gk_capture::who_holds_capture();
    let (lines, code) =
        gk_capture::list_inputs_report(which_on_path, gk_capture::run_stdout, &holders);
    for line in lines {
        crate::outln!("{line}");
    }
    ExitCode::from(code as u8)
}
