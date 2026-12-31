//! `gk` — granular rhythm-driven resynthesis: a source is analysed once, a gk script becomes an edit
//! list, and the list is rendered into a WAV and its MP3.
//!
//! The program is the gk language (docs/language.md) and the source side of it: a live microphone take
//! (`--record`) and the capture listing (`--list-inputs`). A local audio file, a YouTube or
//! direct `http(s)` audio URL and `artist - track` search text are read straight from the
//! SOURCE word. The language itself is
//! [`gk_cli::lang`] (`gk -e`, `gk run`, `gk repl`).
//!
//! The `amc` command line, the terminal UI, the cutter, the phone remote (pult), Uxn ROM control and
//! the series sweeps were removed by owner decision on 2026-12-16: the script language, the REPL and the
//! browser build are the whole program.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

const HELP: &str = "\
Granular rhythm-driven resynthesis: slice audio on its beat and stitch it into a new WAV

Usage: gk -e 'SCRIPT' SOURCE OUT.wav [--dump-grains PATH]
       gk run FILE SOURCE OUT.wav [--dump-grains PATH]
       gk repl [--play] SOURCE OUTDIR
       gk lib SOURCE OUT.wav [--policy sim|con] [--clusters K] [--seed N] [--slice LEN]
                             [--env PCT] [--speed R] [--tempo R] [--backwards P]
                             [--band LOW HIGH]... [--dump-grains PATH]
       gk --record [SECONDS] -e 'SCRIPT' OUT.wav
       gk --list-inputs
       gk patterns
       gk --help

Scripts (the gk language, docs/language.md): `gk -e 'SCRIPT' SOURCE OUT.wav` runs one line, `gk run FILE
SOURCE OUT.wav` runs a file, `gk repl SOURCE OUTDIR` runs one script per line and writes OUTDIR/001.wav,
002.wav, ... A script without `seed N` uses seed 0; `-` as the script reads it from stdin. `--dump-grains
PATH` writes the edit list as `place_ms source_ms reversed` lines. Every render writes a 16-bit WAV and an
MP3 with the same stem. `gk patterns` lists the built-in `pat NAME` rhythms and the slot characters
(the REPL has the same list as `:patterns`). A statement may carry a range: `grid 4 @ 75..100` or
`backwards 0.5 @ 25..50` (percent, or `s` seconds and `b` beats), and material operators may add
`from C..D` to read another part; docs/language.md has the details.

SOURCE is a local audio file (WAV, W64, AIFF/AIFC, MP3, FLAC, Ogg, M4A, AAC, WebM), a YouTube or direct `http(s)://` audio URL, or `artist - track` search
text. `--pick N` chooses search result N (1-based, default 1).

Options:
      --record [<SECONDS>]       Record SECONDS of live mic audio as the source (default 10; positive)
      --record-device <DEV>      Capture source for --record (only with --record; see --list-inputs)
      --record-backend <B>       Capture backend: pw-record | parecord | ffmpeg | arecord; native on macOS/Windows (only with --record)
      --list-inputs              List capture backends and sources, then exit
      --pick <N>                 When the source is a search query, pick result N (1-based; default 1)
      --low-memory               Accepted for compatibility; the output is the same with or without it
  -h, --help                     Print help

Examples:
  gk -e 'grid 2 | pick random' song.mp3 out.wav
  gk -e 'slice /2 | grid 2 | pick random | backwards 0.2' song.mp3 out.wav
  gk -e 'grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50' song.mp3 out.wav
  gk run tresillo.gk song.mp3 out.wav
  gk repl song.mp3 takes/
  gk lib song.mp3 out.wav --policy con --clusters 8
  gk --record 15 -e 'grid 2 | pick random' out.wav

Optional tools, looked up on PATH: ffplay/afplay/paplay/aplay (gk repl --play),
ffmpeg/pw-record/parecord/arecord (recording; macOS/Windows record natively without one).
";

const USAGE: &str = "usage: gk -e 'SCRIPT' SOURCE OUT.wav   (gk run FILE SOURCE OUT.wav, gk repl SOURCE OUTDIR; gk --help)";

const USAGE_RECORD: &str = "usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav   (also gk --record [SECONDS] run FILE OUT.wav; a .gk file is a run script; the take becomes SOURCE)\n  [SECONDS] defaults to 10; --record-device <DEV> and --record-backend <B> choose the capture; gk --list-inputs lists capture sources";

/// The words after the program name, one flag per pair.
struct Options {
    record: Option<f64>,
    record_device: Option<String>,
    record_backend: Option<String>,
    list_inputs: bool,
    pick: Option<usize>,
    dump_grains: Option<String>,
}

/// Whether a positional word is a gk script rather than a file path: it parses to at least one
/// statement. A real filename with spaces (`my song.wav`) or `|` that does not parse stays a
/// source. Used only to choose the refusal hint in `main_args`.
fn looks_like_script(word: &str) -> bool {
    let text = word.trim();
    !text.is_empty() && !gk_lang::parse(text).statements.is_empty()
}

/// The whole command line. `raw` is `std::env::args()`, program name included.
pub fn main_args(raw: &[String]) -> ExitCode {
    let words = &raw[1..];
    // Dispatch on the first positional word so leading global options (`--low-memory`, `--pick 2`,
    // `--record-device`) work before `-e`, `run`, `repl` or a plain source. Words after `--` are
    // always data (a SOURCE, OUT or script path), never a command or a flag scan hit.
    let (dash, consumed) = option_scan(words);
    let command_pos = positional_entries(words)
        .into_iter()
        .next()
        .filter(|(i, _)| *i < dash)
        .map(|(_, w)| w);
    // A `--record` word selects the live-take form; its help must describe that form rather than the
    // file-source usage (`gk --record 0.1 --help`, `gk --record 0.1 -e --help`).
    let recording = first_flag_index(words, &consumed, dash, |w| {
        w == "--record" || w.starts_with("--record=")
    })
    .is_some();
    // A leading `-h`/`--help` (before the command word) asks for that command's own usage when
    // the next positional names one (`gk --help run`, `gk --help -e`, `gk --help repl`,
    // `gk --help lib`, `gk --help patterns`), and for the global help otherwise (`gk --help
    // some.gk`, `gk --help amc`, `gk --help cut`, `gk --help --tui`). `gk lib --help` asks the
    // same way from after the command word; the later scan still covers a trailing
    // `gk src -h out`. A help word consumed as an option value (`--dump-grains --help`) is a
    // path, not a help request.
    if let Some(h) = first_flag_index(words, &consumed, dash, |w| matches!(w, "-h" | "--help")) {
        let command_at = positional_entries(words)
            .into_iter()
            .find(|(i, w)| *i < dash && !matches!(w.as_str(), "-h" | "--help"))
            .map(|(i, _)| i);
        if command_at.is_none_or(|c| h < c) {
            if recording {
                gk_cli::outln!("{USAGE_RECORD}");
                return ExitCode::SUCCESS;
            }
            let help = ["--help".to_string()];
            return match command_pos.as_deref() {
                Some("-e") => gk_cli::lang::run("-e", &help, None),
                Some("run") => gk_cli::lang::run("run", &help, None),
                Some("repl") => gk_cli::lang::repl(&help, None),
                Some("lib") => {
                    gk_cli::outln!("{}", gk_cli::lib_cmd::HELP);
                    ExitCode::SUCCESS
                }
                Some("patterns") => {
                    gk_cli::outln!("{}", gk_cli::lang::USAGE_PATTERNS);
                    ExitCode::SUCCESS
                }
                _ => {
                    gk_cli::out!("{HELP}");
                    ExitCode::SUCCESS
                }
            };
        }
    }
    // The removed front ends name their replacement when one of them is the command word, even after
    // leading global options (`gk --low-memory cut`, `gk --pick 2 amc`). A source, output, script or
    // grain-log path that happens to be named `cut` or `amc` is an ordinary path.
    let removed = match command_pos.as_deref() {
        Some("cut") => Some(
            "the interactive cutter was removed (2026-12-16); cut a region in any audio editor, or render\n\
             a gk script over the source instead (docs/language.md)",
        ),
        Some("amc") => Some(
            "the amc command line was removed (2026-12-16); every amc setting is a gk script statement now: \
             `gk -e 'SCRIPT' SOURCE OUT.wav` (docs/language.md)",
        ),
        _ => None,
    };
    if let Some(msg) = removed {
        gk_cli::errln!("{msg}");
        return ExitCode::from(2);
    }
    if first_flag_index(words, &consumed, dash, |w| w == "--tui").is_some() {
        gk_cli::errln!(
            "the terminal UI was removed (2026-12-16); use gk -e/run/repl scripts, or the browser build (web/)"
        );
        return ExitCode::from(2);
    }
    // `gk lib SOURCE OUT.wav [flags]`: the separate library-mixer tool (docs/language.md).
    // Only the command word is dropped: leading global options (`--pick`, `--low-memory`) stay in
    // the argument list so `lib` accepts them in either position, like `-e`/`run`/`repl`.
    if command_pos.as_deref() == Some("lib") {
        let start = first_positional_index(words).unwrap_or(0);
        let rest: Vec<String> = words
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != start)
            .map(|(_, w)| w.clone())
            .collect();
        return gk_cli::lib_cmd::run(&rest);
    }
    // A leading help word after a script command asks for that command's usage, the same way
    // `gk lib --help` does: `gk -e --help`, `gk run --help`, `gk repl --help` and with global
    // options before or between them (`gk repl --play --help`, `gk -e --low-memory --help`).
    // Without this, the global scan below caught the word first and printed the top-level help.
    // Words after an option-position `--` are data and never reach here.
    if matches!(command_pos.as_deref(), Some("-e" | "run" | "repl")) {
        let start = first_positional_index(words).unwrap_or(0);
        let help_after = words[..dash]
            .iter()
            .enumerate()
            .skip(start + 1)
            .any(|(i, w)| !consumed[i] && matches!(w.as_str(), "-h" | "--help"));
        if help_after {
            if recording {
                gk_cli::outln!("{USAGE_RECORD}");
                return ExitCode::SUCCESS;
            }
            let mode = words[start].as_str();
            let help = ["--help".to_string()];
            return if mode == "repl" {
                gk_cli::lang::repl(&help, None)
            } else {
                gk_cli::lang::run(mode, &help, None)
            };
        }
    }
    // A `.gk` script given without `run`: say how to run it rather than falling through to source/out.
    // Uses the positional words, so a script path written after `--` (`gk -- -typo.gk`) gets the
    // same hint, with `--` in the suggested command when the path starts with `-`. With `--record`,
    // a `.gk` file is the record shorthand's script (`gk --record 0.1 FILE.gk OUT.wav`), so the
    // record branch below owns it and refuses a missing or empty script before opening the mic.
    let pos = positional_words(words);
    if !recording {
        if let Some(script) = pos.first().filter(|w| w.ends_with(".gk")) {
            let script = script.as_str();
            let photo = pos.get(1).cloned().unwrap_or_default();
            let photo = photo.as_str();
            let run_cmd = if script.starts_with('-') {
                format!("gk run -- {} SOURCE OUT.wav", gk_cli::shell_arg(script))
            } else {
                format!("gk run {} SOURCE OUT.wav", gk_cli::shell_arg(script))
            };
            if photo.is_empty() || photo == "--" {
                gk_cli::errln!("{script} is a gk script: run it with {run_cmd}");
            } else {
                gk_cli::errln!(
                "{script} is a gk script: run it with {run_cmd} (here {photo} is not a SOURCE yet; give OUT.wav too)"
            );
            }
            return ExitCode::from(2);
        }
    }
    // `gk patterns --help` prints the patterns usage, not the top-level help (the generic scan
    // below would print the top-level help first).
    if command_pos.as_deref() == Some("patterns")
        && first_flag_index(words, &consumed, dash, |w| matches!(w, "-h" | "--help")).is_some()
    {
        gk_cli::outln!("{}", gk_cli::lang::USAGE_PATTERNS);
        return ExitCode::SUCCESS;
    }
    if first_flag_index(words, &consumed, dash, |w| matches!(w, "-h" | "--help")).is_some() {
        gk_cli::out!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let opts = match parse_options(words) {
        Ok(o) => o,
        Err(msg) => {
            gk_cli::errln!("{msg}");
            return ExitCode::from(2);
        }
    };
    // `--play` is the REPL's audition flag; the other commands took it as a silent no-op or
    // reported "unknown flag" even though the global parser knows the word.
    if command_pos.as_deref() != Some("repl")
        && first_flag_index(words, &consumed, dash, |w| w == "--play").is_some()
    {
        gk_cli::errln!("--play only applies to gk repl");
        return ExitCode::from(2);
    }
    // `gk patterns`: print the built-in `pat` names, slot alphabet and options; no source needed.
    // Extra words or flags used to be silently ignored (and unknown flags skipped parse_options),
    // so `gk patterns foo.wav bar.wav` printed the table with exit 0 instead of naming the mistake.
    if command_pos.as_deref() == Some("patterns") {
        if opts.record.is_some()
            || opts.record_device.is_some()
            || opts.record_backend.is_some()
            || opts.list_inputs
            || opts.pick.is_some()
            || opts.dump_grains.is_some()
        {
            let flag = first_flag_index(words, &consumed, dash, |w| {
                w.starts_with('-')
                    && w != "-"
                    && w != "--"
                    && w != "--low-memory"
                    && !matches!(w, "-h" | "--help")
            })
            .and_then(|i| words.get(i).map(String::as_str))
            .unwrap_or("that option");
            gk_cli::errln!("gk patterns takes no options: drop {flag} (write 'gk patterns' alone)");
            return ExitCode::from(2);
        }
        let pos = positional_words(words);
        if pos.len() > 1 {
            gk_cli::errln!(
                "{}",
                gk_cli::lang::extra_words(
                    "patterns",
                    "gk patterns takes no arguments; to render a source file named patterns write gk -e 'SCRIPT' patterns OUT.wav",
                    &pos[1..]
                )
            );
            return ExitCode::from(2);
        }
        gk_cli::out!("{}", gk_cli::lang::patterns_text());
        return ExitCode::SUCCESS;
    }
    // `--list-inputs`: backends, capture sources and holders, then exit (0 when a backend exists).
    if opts.list_inputs {
        // An empty `--dump-grains` value is refused like in the other forms (`gk lib` does the
        // same at its parser) instead of silently listing over the bad option.
        if opts.dump_grains.as_deref() == Some("") {
            gk_cli::errln!("--dump-grains needs a PATH");
            return ExitCode::from(2);
        }
        // `--list-inputs` may be given with or without the command's SOURCE/OUT words, before or
        // after the command word, but words past OUT are still refused (like `gk lib` above)
        // instead of silently listing over them.
        let pos = positional_words(words);
        let (keep, after, shape) = match command_pos.as_deref() {
            _ if recording => (
                if matches!(command_pos.as_deref(), Some("-e" | "run")) {
                    3
                } else {
                    2
                },
                "OUT",
                "gk --record takes SCRIPT OUT.wav; gk --list-inputs lists capture sources and exits",
            ),
            Some("-e" | "run") => (
                4,
                "OUT",
                "gk -e/run takes SCRIPT SOURCE OUT.wav; gk --list-inputs lists capture sources and exits",
            ),
            Some("repl") => (
                3,
                "OUTDIR",
                "gk repl takes SOURCE OUTDIR; gk --list-inputs lists capture sources and exits",
            ),
            _ => (
                2,
                "OUT",
                "gk takes one SOURCE and one OUT; gk --list-inputs lists capture sources and exits",
            ),
        };
        if pos.len() > keep {
            gk_cli::errln!("{}", gk_cli::lang::extra_words(after, shape, &pos[keep..]));
            return ExitCode::from(2);
        }
        // A partial positional (a SOURCE with no OUT, a script with no SOURCE/OUT) used to list
        // silently like the empty form; refuse it with the command's own missing-argument message.
        if !pos.is_empty() && pos.len() < keep {
            let err = match command_pos.as_deref() {
                Some(mode @ ("-e" | "run")) if !recording => {
                    if pos.len() == 1 {
                        if mode == "-e" {
                            gk_cli::lang::USAGE_EXPR.to_string()
                        } else {
                            gk_cli::lang::USAGE_RUN.to_string()
                        }
                    } else {
                        let command = format!("gk {mode} {}", gk_cli::shell_arg(&pos[1]));
                        if pos.len() == 2 {
                            format!(
                                "{command} is missing SOURCE and OUT.wav: name the audio file or URL and the output file:\n  \
                                 {command} SOURCE OUT.wav"
                            )
                        } else {
                            format!(
                                "{command} SOURCE is missing OUT.wav: name the audio output file after SOURCE:\n  \
                                 {command} {} out.wav",
                                gk_cli::shell_arg(&pos[2])
                            )
                        }
                    }
                }
                Some("repl") if !recording => {
                    let command = if words.iter().any(|w| w == "--play") {
                        "gk repl --play"
                    } else {
                        "gk repl"
                    };
                    if pos.len() == 1 {
                        format!(
                            "{command} is missing SOURCE and OUTDIR: name the audio file or URL and the folder for takes:\n  \
                             {command} SOURCE OUTDIR"
                        )
                    } else {
                        let play_flag = if command == "gk repl --play" {
                            "--play "
                        } else {
                            ""
                        };
                        format!(
                            "gk repl SOURCE is missing OUTDIR: name the folder for takes after SOURCE:\n  \
                             gk repl {play_flag}{} out",
                            gk_cli::shell_arg(&pos[1])
                        )
                    }
                }
                _ if recording => USAGE_RECORD.to_string(),
                _ => USAGE.to_string(),
            };
            gk_cli::errln!("{err}");
            return ExitCode::from(2);
        }
        return gk_cli::list_inputs_exit();
    }
    // `gk -e 'SCRIPT' SOURCE OUT` and `gk run FILE SOURCE OUT`: the gk script language (docs/language.md).
    // `--pick N` and `--low-memory` are consumed here; `--dump-grains` stays for lang::run.
    if opts.record.is_none() && matches!(command_pos.as_deref(), Some("-e" | "run")) {
        let start = first_positional_index(words).unwrap_or(0);
        let mode = words[start].clone();
        let rest: Vec<String> = script_words_without(words, start)
            .into_iter()
            .map(|w| w.replace("{pick}", &opts.pick.unwrap_or(1).to_string()))
            .collect();
        return gk_cli::lang::run(&mode, &rest, opts.pick);
    }
    // `gk --record [SECONDS] -e 'SCRIPT' OUT.wav`: the take becomes SOURCE and the script runs over it.
    // Checked before the `-e` ordering hint: this command contains `-e` and is not misplaced.
    if let Some(secs) = opts.record {
        let entries = positional_entries(words);
        let pos: Vec<String> = entries.iter().map(|(_, w)| w.clone()).collect();
        // Every word after `--` is positional data, so a first positional `-e` or `run` there is
        // a script word, not the command word (and never opens the mic by surprise).
        let command_after_dash =
            dash < words.len() && entries.first().is_some_and(|(i, _)| *i > dash);
        let (mode, script, out) = match pos.as_slice() {
            [m, script, out] if !command_after_dash && (m == "-e" || m == "run") => {
                (m.as_str(), script.as_str(), out.as_str())
            }
            // `-e` and `run` are the command words, never a shorthand script: `--record -e SCRIPT`
            // or `--record run FILE` is missing OUT and must not open the mic with SCRIPT as OUTPUT.
            [script, out] if command_after_dash || (script != "-e" && script != "run") => {
                let mode = if script == "-" || script.ends_with(".gk") {
                    "run"
                } else {
                    "-e"
                };
                (mode, script.as_str(), out.as_str())
            }
            _ => {
                // `gk --record 15s -e 'SCRIPT' OUT.wav`: a word before `-e`/`run` is the SECONDS
                // value (the shorthand form takes only SCRIPT OUT). When it did not parse as a
                // number the option parser left it positional; refuse it as bad seconds rather
                // than calling the script and OUT trailing garbage. The shorthand spelling
                // (`gk --record 5s SCRIPT OUT.wav`) is recognized by a duration-like leading
                // word so `5s` is named as bad seconds rather than SCRIPT.
                let leading_seconds = !command_after_dash
                    && ((pos.len() >= 2 && matches!(pos[1].as_str(), "-e" | "run"))
                        || (pos.len() >= 3
                            && !matches!(pos[1].as_str(), "-e" | "run")
                            && looks_like_seconds(&pos[0])));
                if leading_seconds && pos[0].parse::<f64>().is_err() {
                    if let Err(msg) = parse_seconds(&pos[0]) {
                        gk_cli::errln!("{msg}");
                        return ExitCode::from(2);
                    }
                }
                // Name trailing words instead of printing the bare usage line: both the `-e`/`run`
                // form (words after OUT) and the shorthand form (`SCRIPT OUT extra`).
                let script_form = !command_after_dash
                    && matches!(pos.first().map(String::as_str), Some("-e" | "run"));
                // Three words after `--` starting with `-e`/`run` is the misplaced command word
                // (`-- -e SCRIPT OUT`), not shorthand plus an extra word: keep the usage error.
                let misplaced_command = command_after_dash
                    && matches!(pos.first().map(String::as_str), Some("-e" | "run"));
                let extras: &[String] = if script_form && pos.len() > 3 {
                    &pos[3..]
                } else if !script_form && !misplaced_command && pos.len() > 2 {
                    &pos[2..]
                } else {
                    &[]
                };
                if extras.is_empty() {
                    gk_cli::errln!(
                        "usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav   (the take becomes SOURCE)"
                    );
                } else {
                    gk_cli::errln!(
                        "{}",
                        gk_cli::lang::extra_words(
                            "OUT",
                            "gk --record takes one SCRIPT and one OUT.wav (the take becomes SOURCE)",
                            extras
                        )
                    );
                }
                return ExitCode::from(2);
            }
        };
        // A quoted `~/...` OUT, script FILE or grain-log path is expanded like the shell would
        // have before quoting (novice PROGRAM #2827); `-e` holds script text, not a path.
        let out = gk_cli::lang::expand_tilde(out);
        let script = if mode == "run" && script != "-" {
            gk_cli::lang::expand_tilde(script)
        } else {
            script.to_string()
        };
        let dump_grains = opts.dump_grains.as_deref().map(gk_cli::lang::expand_tilde);
        // Refuse the argument errors the script runner would report before opening the mic:
        // recording first would print "Recording", create recordings/ and save a take only to
        // have lang::run reject OUT, --dump-grains or the script itself.
        if out.is_empty() {
            gk_cli::errln!("OUT is empty: give a file or folder name, like out.wav");
            return ExitCode::from(2);
        }
        if let Err((code, msg)) = gk_cli::lang::preflight_out(&out) {
            gk_cli::errln!("{msg}");
            return ExitCode::from(code);
        }
        if dump_grains.as_deref().is_some_and(str::is_empty) {
            gk_cli::errln!("--dump-grains needs a PATH");
            return ExitCode::from(2);
        }
        // A grain log that names a folder or an existing directory (or sits under a file) can
        // only fail after the take; refuse it before opening the mic, like the empty path above.
        if let Some(log) = dump_grains.as_deref() {
            if let Err((code, msg)) = gk_cli::lang::preflight_grain_log(Path::new(log)) {
                gk_cli::errln!("{msg}");
                return ExitCode::from(code);
            }
        }
        // `-e -` and `run -` read the script from stdin; read it here and pass the text inline so
        // the evaluator does not wait for a second EOF, and an empty or placement-free script is
        // refused before the take.
        let (run_mode, script_arg, check_text) = if script == "-" {
            match gk_cli::lang::read_script_stdin() {
                Ok(text) => {
                    let arg = text.clone();
                    ("-e".to_string(), arg, text)
                }
                Err(msg) => {
                    gk_cli::errln!("{msg}");
                    return ExitCode::from(2);
                }
            }
        } else if mode == "-e" {
            ("-e".to_string(), script.to_string(), script.to_string())
        } else {
            match gk_cli::lang::read_script_file(&script) {
                Ok(text) => ("run".to_string(), script.to_string(), text),
                Err(msg) => {
                    gk_cli::errln!("{msg}");
                    return ExitCode::from(2);
                }
            }
        };
        let check_text = check_text.strip_prefix('\u{feff}').unwrap_or(&check_text);
        if let Some(msg) = gk_cli::lang::nul_error(check_text) {
            gk_cli::errln!("{msg}");
            return ExitCode::from(2);
        }
        if gk_eval::script_is_empty(check_text) {
            gk_cli::errln!(
                "the script is empty: add a placement (grid, euclid, pat, poly, ...); nothing written"
            );
            return ExitCode::from(2);
        }
        // A non-empty script with no statement that can place grains (`bogus 3`, `pick random`,
        // `mix ""`, `euclid 0 8`) would record a whole take and then fail; parse it here and refuse
        // before opening the mic.
        if let Some(msg) = gk_eval::placement_error_for_seconds(check_text, Some(secs)) {
            gk_cli::errln!("{msg}");
            return ExitCode::from(2);
        }
        let script_file = if mode == "run" && script != "-" {
            Some(Path::new(&script))
        } else {
            None
        };
        if let Err(msg) = gk_cli::lang::check_script_output_conflicts(
            script_file,
            &out,
            dump_grains.as_deref().map(Path::new),
        ) {
            gk_cli::errln!("{msg}");
            return ExitCode::from(2);
        }
        let take = match record_take(secs, Path::new(&out), &opts) {
            Ok(path) => path,
            Err(code) => return code,
        };
        let mut call = vec![
            script_arg,
            take.to_string_lossy().into_owned(),
            out_string(Path::new(&out)),
        ];
        if let Some(log) = &dump_grains {
            call.push("--dump-grains".to_string());
            call.push(log.clone());
        }
        return gk_cli::lang::run(&run_mode, &call, opts.pick);
    }
    // `gk SOURCE OUT -e 'SCRIPT'`: the script goes before the source and output.
    if first_flag_index(words, &consumed, dash, |w| w == "-e").is_some() {
        gk_cli::errln!(
            "the script goes before the source and output: gk -e 'SCRIPT' SOURCE OUT.wav"
        );
        return ExitCode::from(2);
    }
    // `gk repl SOURCE OUTDIR`: one script per line over one source (the same evaluator).
    if command_pos.as_deref() == Some("repl") {
        // `--pick` and `--low-memory` are global options parsed above; `--play` stays for the REPL.
        let start = first_positional_index(words).unwrap_or(0);
        let rest: Vec<String> = script_words_without(words, start);
        return gk_cli::lang::repl(&rest, opts.pick);
    }
    // A plain `gk SOURCE OUT` has nothing to render any more: name the script form.
    // Three or more positionals is the script written without `-e` (`gk 'SCRIPT' SOURCE OUT`): quote the
    // script the user actually typed instead of swallowing it into a second script (novice PROGRAM #2693).
    // A first word starting with `-` (only reachable after `--`) is a path, not a script, so it gets
    // the plain usage line instead of `gk -e '-x' ...` (which could never run as printed).
    if let (Some(src), Some(dest)) = (pos.first(), pos.get(1)) {
        if src == "-" || !src.starts_with('-') {
            if pos.len() >= 3 && looks_like_script(src) {
                let script = src;
                let rest = pos[1..]
                    .iter()
                    .map(|w| gk_cli::shell_arg(w))
                    .collect::<Vec<_>>()
                    .join(" ");
                gk_cli::errln!(
                    "gk {script} {rest} is missing -e before the script:\n  \
                     gk -e {} {rest}\n\
                     (or see docs/language.md for every operator)",
                    gk_cli::shell_arg(script)
                );
            } else if pos.len() > 2 {
                // `gk src.wav out.wav extra`: the extra word follows OUT, and the first word is a
                // source path, not a script written without `-e`.
                gk_cli::errln!(
                    "{}",
                    gk_cli::lang::extra_words(
                        "OUT",
                        "gk takes one SOURCE and one OUT; a script with spaces must be quoted, e.g. gk -e 'grid 1 | pat x...' SOURCE OUT.wav",
                        &pos[2..]
                    )
                );
            } else if looks_like_script(src) {
                // `gk 'grid 2' out.wav`: the first word is a script, so the missing word is SOURCE,
                // not a script to fill in.
                gk_cli::errln!(
                    "gk {src} {dest} is missing SOURCE: name the audio file or URL before OUT.wav:\n  \
                     gk -e {} SOURCE {}\n\
                     (or see docs/language.md for every operator)",
                    gk_cli::shell_arg(src),
                    gk_cli::shell_arg(dest)
                );
            } else {
                gk_cli::errln!(
                    "gk {src} {dest} needs a script: a scriptless render was the amc command line, removed 2026-12-16.\n\
                     Write gk -e 'grid 2 | pick random' {} {}, or see docs/language.md for every operator",
                    gk_cli::shell_arg(src),
                    gk_cli::shell_arg(dest)
                );
            }
            return ExitCode::from(2);
        }
    }
    gk_cli::errln!("{USAGE}");
    ExitCode::from(2)
}

/// Split the flag pairs from the positionals; an unknown `--flag` or a missing value is an error.
/// `--record` takes an optional number: the next word is its value only when it parses as seconds.
fn parse_options(words: &[String]) -> Result<Options, String> {
    let mut o = Options {
        record: None,
        record_device: None,
        record_backend: None,
        list_inputs: false,
        pick: None,
        dump_grains: None,
    };
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (w, None),
        };
        let take = |i: &mut usize, name: &str| -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            *i += 1;
            words
                .get(*i)
                .cloned()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match name {
            // `--` ends options: everything after it is positional (a source, output or grain-log
            // path that starts with `--`).
            "--" if inline.is_none() => break,
            "--low-memory" | "--play" | "--list-inputs" if inline.is_some() => {
                return Err(format!("{name} takes no value"));
            }
            "--low-memory" | "--play" => {}
            "--list-inputs" => o.list_inputs = true,
            "--record" => {
                if o.record.is_some() {
                    return Err("--record given twice".to_string());
                }
                o.record = Some(match inline {
                    Some(v) => parse_seconds(&v)?,
                    None => match words.get(i + 1) {
                        Some(w) if w.parse::<f64>().is_ok() => {
                            i += 1;
                            parse_seconds(w)?
                        }
                        _ => 10.0,
                    },
                })
            }
            "--record-device" => {
                if o.record_device.is_some() {
                    return Err("--record-device given twice".to_string());
                }
                o.record_device = Some(take(&mut i, "--record-device")?)
            }
            "--record-backend" => {
                if o.record_backend.is_some() {
                    return Err("--record-backend given twice".to_string());
                }
                o.record_backend = Some(take(&mut i, "--record-backend")?)
            }
            "--pick" => {
                if o.pick.is_some() {
                    return Err("--pick given twice".to_string());
                }
                let v = take(&mut i, "--pick")?;
                o.pick = Some(gk_cli::parse_pick(&v)?);
            }
            "--dump-grains" => {
                if o.dump_grains.is_some() {
                    return Err("--dump-grains given twice: write one grain log per gk".to_string());
                }
                let v = take(&mut i, "--dump-grains")?;
                o.dump_grains = Some(v);
            }
            "--seed" => {
                return Err(
                    "the script form has no --seed flag: write `seed N` in the script, e.g. \
                     `gk -e 'seed 7 | grid 2 | pick random' SOURCE OUT.wav`"
                        .to_string(),
                )
            }
            other if other.starts_with("--") => return Err(format!("unknown flag {other}")),
            other
                if other.starts_with('-')
                    && other != "-"
                    && !(other == "-e" && inline.is_none()) =>
            {
                return Err(format!("unknown flag {other}"));
            }
            _ => {}
        }
        i += 1;
    }
    if o.record.is_none() {
        if o.record_device.is_some() {
            return Err("--record-device only applies with --record".to_string());
        }
        if o.record_backend.is_some() {
            return Err("--record-backend only applies with --record".to_string());
        }
    }
    if let Some(device) = &o.record_device {
        if device.trim().is_empty() {
            return Err(format!(
                "--record-device takes a capture source name (see gk --list-inputs), not {device:?}"
            ));
        }
    }
    if let Some(backend) = &o.record_backend {
        let allowed: Vec<&str> = gk_capture::BACKENDS.iter().map(|r| r.name).collect();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let allowed = {
            let mut v = allowed;
            v.insert(0, "native");
            v
        };
        if !allowed.contains(&backend.as_str()) {
            return Err(format!(
                "--record-backend takes one of {}, not {backend:?}",
                allowed.join(", ")
            ));
        }
    }
    Ok(o)
}

/// Where the options end and which words are values consumed by a value-taking flag, mirroring
/// `parse_options`: a flag's value is consumed verbatim even when it looks like `-h`, `--help`
/// or `--`, so a raw scan must not mistake it for a flag or the end of options.
/// Returns the index of the option-position `--` (or `words.len()`) and a mask of consumed words.
fn option_scan(words: &[String]) -> (usize, Vec<bool>) {
    let mut consumed = vec![false; words.len()];
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, _)) => (n, true),
            None => (w, false),
        };
        match name {
            "--" if !inline => return (i, consumed),
            "--record" => {
                if !inline
                    && words
                        .get(i + 1)
                        .and_then(|n| n.parse::<f64>().ok())
                        .is_some()
                {
                    i += 1;
                    consumed[i] = true;
                }
            }
            "--record-device" | "--record-backend" | "--pick" | "--dump-grains"
                if !inline && i + 1 < words.len() =>
            {
                i += 1;
                consumed[i] = true;
            }
            _ => {}
        }
        i += 1;
    }
    (words.len(), consumed)
}

/// First word before `dash` that satisfies `pred` and is a flag (not a consumed option value).
fn first_flag_index(
    words: &[String],
    consumed: &[bool],
    dash: usize,
    pred: impl Fn(&str) -> bool,
) -> Option<usize> {
    words[..dash]
        .iter()
        .enumerate()
        .find(|(i, w)| !consumed[*i] && pred(w.as_str()))
        .map(|(i, _)| i)
}

/// The positional words with their indices after removing option flags and their values
/// (mirrors `parse_options`).
fn positional_entries(words: &[String]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, _)) => (n, true),
            None => (w, false),
        };
        match name {
            "--" => {
                for (j, word) in words.iter().enumerate().skip(i + 1) {
                    out.push((j, word.clone()));
                }
                break;
            }
            "--low-memory" | "--play" | "--list-inputs" => {}
            "--record" => {
                if !inline
                    && words
                        .get(i + 1)
                        .and_then(|n| n.parse::<f64>().ok())
                        .is_some()
                {
                    i += 1;
                }
            }
            "--record-device" | "--record-backend" | "--pick" | "--dump-grains" => {
                if !inline {
                    i += 1;
                }
            }
            _ if w.starts_with("--") => {}
            _ if w.starts_with('-') && w != "-" && w != "-e" => {}
            _ => out.push((i, w.to_string())),
        }
        i += 1;
    }
    out
}

/// The positional words after removing option flags and their values (mirrors `parse_options`).
fn positional_words(words: &[String]) -> Vec<String> {
    positional_entries(words)
        .into_iter()
        .map(|(_, w)| w)
        .collect()
}

/// Index in `words` of the first positional word.
fn first_positional_index(words: &[String]) -> Option<usize> {
    positional_entries(words).first().map(|(i, _)| *i)
}

/// The words a script command keeps after the global options only this parser owns are removed:
/// `--pick N`/`--pick=N` (passed to source resolution) and `--low-memory`. `--dump-grains` and
/// `--play` remain for the language reader.
fn script_words(words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, _)) => (n, true),
            None => (w, false),
        };
        if name == "--" && !inline {
            // Keep the `--` marker and every word after it so the language reader stops parsing
            // flags at the same place.
            out.extend(words[i..].iter().cloned());
            break;
        }
        match name {
            "--low-memory" => {}
            "--pick" => {
                if !inline {
                    i += 1;
                }
            }
            // `--dump-grains PATH` stays for the language reader; keep its value attached even when
            // it is `--` or `--low-memory`, rather than mistaking it for the option terminator or a
            // global flag.
            "--dump-grains" if !inline => {
                out.push(w.to_string());
                if let Some(v) = words.get(i + 1) {
                    out.push(v.clone());
                    i += 1;
                }
            }
            _ => out.push(w.to_string()),
        }
        i += 1;
    }
    out
}

/// Same as [`script_words`], with the command word at `skip` removed: options written before the
/// command (`--dump-grains PATH`, `--play`) stay in the argument list the language reader parses.
fn script_words_without(words: &[String], skip: usize) -> Vec<String> {
    let kept: Vec<String> = words
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != skip)
        .map(|(_, w)| w.clone())
        .collect();
    script_words(&kept)
}

/// A token that reads as a duration misspelling (`5s`, `0.5s`, `2m`): starts with an ASCII
/// digit and holds only alphanumerics, `.` and `_`, so a script word (`grid 2`, `pat x...`)
/// never qualifies. Used only to pick the bad-seconds hint for the `--record` shorthand.
fn looks_like_seconds(v: &str) -> bool {
    v.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

fn parse_seconds(v: &str) -> Result<f64, String> {
    let secs: f64 = v
        .parse()
        .map_err(|_| format!("--record takes seconds, not {v:?}"))?;
    if !secs.is_finite() || secs <= 0.0 {
        return Err(format!(
            "--record takes a positive number of seconds, not {v:?}"
        ));
    }
    if secs > gk_capture::MAX_RECORD_SECONDS {
        return Err(format!(
            "--record takes at most 3600 seconds (one hour), not {v:?}"
        ));
    }
    Ok(secs)
}

/// The output word a script run takes: an existing folder gets `out.wav` inside it.
fn out_string(out: &Path) -> String {
    if out.is_dir() {
        out.join("out.wav").to_string_lossy().into_owned()
    } else {
        out.to_string_lossy().into_owned()
    }
}

/// Record a take from the mic, refuse a silent or too-short one (kept on disk), and return its path.
fn record_take(secs: f64, out: &Path, opts: &Options) -> Result<PathBuf, ExitCode> {
    let rec_dir = gk_cli::lang::record_take_dir(out);
    if let Err(msg) = gk_cli::lang::preflight_record_dir(&rec_dir) {
        gk_cli::errln!("Record failed: {msg}");
        return Err(ExitCode::from(1));
    }
    let stamp = gk_cli::lang::player::stamp(SystemTime::now());
    let path = gk_cli::lang::unique_take_path(&rec_dir, &stamp);
    let (rate, channels) = (44100, 1);
    let plan = match gk_capture::plan_take(
        opts.record_backend.as_deref(),
        opts.record_device.as_deref(),
        rate,
        channels,
        &path.to_string_lossy(),
        gk_cli::which_on_path,
        gk_capture::run_stdout,
    ) {
        Ok(p) => p,
        Err(e) => {
            gk_cli::errln!("Record failed: {}", e.0);
            return Err(ExitCode::from(1));
        }
    };
    if let Err(e) = fs::create_dir_all(&rec_dir) {
        gk_cli::errln!("Record failed: {e}");
        return Err(ExitCode::from(1));
    }
    gk_cli::outln!("● Recording {secs}s… (ctrl-c to abort)");
    gk_capture::install_abort_handler();
    let m = gk_capture::record_take(
        plan.rung.name,
        &plan.argv,
        path.clone(),
        secs,
        rate,
        channels,
        gk_capture::abort_flag(),
    );
    gk_capture::restore_abort_handlers();
    if let Some(sig) = gk_capture::abort_signal() {
        // An aborted recording is not a take: delete the partial file like `Take::cancel`, and
        // say so. If it cannot be removed, name it (never leave an unexplained file behind).
        let mut msg = format!("record stopped by signal {sig}");
        match fs::remove_file(&path) {
            Ok(()) => msg.push_str("; partial take discarded"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => msg.push_str(&format!(
                "; could not remove partial take {}: {}",
                path.display(),
                gk_audio::plain_io(&e)
            )),
        }
        gk_cli::errln!("{msg}");
        return Err(ExitCode::from((128 + sig).min(255) as u8));
    }
    let m = match m {
        Ok(m) => m,
        Err(e) => {
            gk_cli::errln!("Record failed: {}", e.0);
            return Err(ExitCode::from(1));
        }
    };
    let holders = gk_capture::who_holds_capture();
    gk_cli::outln!("{}", gk_capture::describe(&m, &holders));
    if m.silent || m.too_short {
        gk_cli::outln!(
            "Refusing to grind it. Kept at {} — pass that path to use it anyway.",
            path.display()
        );
        return Err(ExitCode::from(1));
    }
    gk_cli::outln!("Source ← {}", path.display());
    Ok(path)
}

fn main() -> ExitCode {
    let mut raw = Vec::new();
    for (i, arg) in std::env::args_os().enumerate() {
        match arg.into_string() {
            Ok(s) => raw.push(s),
            Err(bad) => {
                // `std::env::args()` panics (exit 101) on a non-UTF-8 argument; refuse it like any
                // other bad command line, naming the position and the lossy word.
                if i == 0 {
                    raw.push("gk".to_string());
                    continue;
                }
                gk_cli::errln!(
                    "argument {i} is not valid UTF-8: '{}' (gk takes UTF-8 script text, paths and options)",
                    bad.to_string_lossy()
                );
                return ExitCode::from(2);
            }
        }
    }
    main_args(&raw)
}
