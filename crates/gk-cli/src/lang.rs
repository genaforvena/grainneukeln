//! `gk -e SCRIPT SOURCE OUT`, `gk run FILE SOURCE OUT` and `gk repl SOURCE OUTDIR`: evaluate a gk script
//! and render its edit list with the same grain renderer for every script (gk-eval). OUT is a WAV path; its MP3
//! is written next to it with the same stem. The output is levelled with `normalize_loudness`, as every amc render is.
//!
//! `-` as the script (`gk -e - SOURCE OUT`, `gk run - SOURCE OUT`) reads the script from stdin.
//! This module owns the file and terminal side: reading the script and source, writing the WAV/MP3 and the
//! grain log, the REPL and its preview player.

pub mod player;

use std::fs::{self, File};
use std::io::{BufRead, BufWriter, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use gk_audio::Audio;
pub use gk_eval::{analyse, Analysis};

pub const USAGE_EXPR: &str = "usage: gk -e 'SCRIPT' SOURCE OUT.wav   (SCRIPT - reads stdin)";
pub const USAGE_RUN: &str = "usage: gk run FILE SOURCE OUT.wav   (FILE - reads stdin)";
const USAGE_REPL: &str = "usage: gk repl [--play] SOURCE OUTDIR   (one script per line; :help lists commands, :q leaves, :stop silences the preview; each line writes the next free OUTDIR/NNN.wav)";
/// Usage line for `gk patterns --help` and `gk --help patterns`.
pub const USAGE_PATTERNS: &str =
    "usage: gk patterns   (prints the built-in pat names, slot characters and options; takes no arguments or options)";
const REPL_HELP: &str =
    "REPL commands: :help (this list), :patterns (list built-in pattern names and slot characters), :q or :quit (quit), :stop (silence the preview)\nScript ranges: add `@ A..B` (percent, or s seconds / b beats) to touch only that part, e.g. `backwards 0.5 @ 25..50`, and `from C..D` on material operators to read another part";

/// Largest script file or standard-input script gk reads. One render holds at most 65,536 grains,
/// so 16 MiB is far beyond any real script; the cap makes `gk run` on a huge media file or
/// `/dev/zero` a refusal instead of copying gigabytes into memory.
pub const MAX_SCRIPT_BYTES: usize = 16 * 1024 * 1024;

fn script_too_large(label: &str) -> String {
    format!(
        "cannot read {label}: the script is larger than 16 MiB ({} bytes); pass audio as SOURCE, not as the script",
        MAX_SCRIPT_BYTES
    )
}

/// Read a script from `reader` as UTF-8 text. A missing file or permission problem keeps the
/// plain-io text; a binary source passed where the script belongs (e.g. `gk run take.wav SOURCE
/// OUT`) says it is not text instead of Rust's "stream did not contain valid UTF-8"; an input
/// past the cap is refused after reading one byte beyond it.
fn read_capped_script<R: Read>(label: &str, reader: R) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_SCRIPT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read {label}: {}", gk_audio::plain_io(&e)))?;
    if bytes.len() > MAX_SCRIPT_BYTES {
        return Err(script_too_large(label));
    }
    String::from_utf8(bytes).map_err(|_| {
        format!(
            "cannot read {label}: it is not UTF-8 text (a script is text; pass audio as SOURCE, not as the script)"
        )
    })
}

/// Read a script from standard input (`-`), capped like [`read_script_file`].
pub fn read_script_stdin() -> Result<String, String> {
    read_capped_script("the script from stdin", std::io::stdin().lock())
}

/// Read a script file, capped at [`MAX_SCRIPT_BYTES`]. A regular file whose size is already over
/// the cap is refused before any byte is read.
pub fn read_script_file(path: &str) -> Result<String, String> {
    let label = format!("script {path}");
    // A directory opens fine on Unix and only fails on the first read with the raw OS phrase
    // "Is a directory" (on Windows File::open fails as permission denied), so name it before
    // opening. `metadata` follows symlinks, so a link to a folder is refused the same way.
    let meta = fs::metadata(path)
        .map_err(|e| format!("cannot read {label}: {}", gk_audio::plain_io(&e)))?;
    if meta.is_dir() {
        return Err(format!(
            "cannot read {label}: it is a directory, not a script file; give a script file path (gk run FILE SOURCE OUT.wav)"
        ));
    }
    // A FIFO with no writer blocks forever in `File::open`, and a device or socket can block or
    // stream endlessly; read scripts only from regular files (or stdin via `-`).
    if !meta.is_file() {
        return Err(format!(
            "cannot read {label}: it is not a regular file (a pipe, device or socket), not a script file; give a script file path or read the script from stdin (gk run - SOURCE OUT.wav)"
        ));
    }
    if meta.len() > MAX_SCRIPT_BYTES as u64 {
        return Err(script_too_large(&label));
    }
    let file =
        File::open(path).map_err(|e| format!("cannot read {label}: {}", gk_audio::plain_io(&e)))?;
    read_capped_script(&label, file)
}

/// The built-in pattern table, slot alphabet and options (`gk patterns` and REPL `:patterns`).
pub fn patterns_text() -> String {
    gk_lang::pattern::pattern_help()
}

/// Expand a leading `~/` (or a bare `~`) to the user's home folder, so a quoted path such as
/// `'~/song.wav'` means the same as the unquoted one the shell would have expanded. A `~user`
/// prefix is left alone (gk has no user database). On Windows `~\` is accepted too.
pub fn expand_tilde(text: &str) -> String {
    let rest = if text == "~" {
        Some("")
    } else if let Some(r) = text.strip_prefix("~/") {
        Some(r)
    } else {
        text.strip_prefix("~\\").filter(|_| cfg!(windows))
    };
    let Some(rest) = rest else {
        return text.to_string();
    };
    let Some(home) = std::env::home_dir() else {
        return text.to_string();
    };
    // `~//x` names HOME/x like `~/x`: Path::join with an absolute remainder would discard HOME
    // and point at `/x` instead.
    let rest = rest.trim_start_matches(|c| c == '/' || (cfg!(windows) && c == '\\'));
    if rest.is_empty() {
        home.to_string_lossy().into_owned()
    } else {
        home.join(rest).to_string_lossy().into_owned()
    }
}

/// First NUL byte's 1-based line in script text, if any. A NUL is valid UTF-8, so a binary or
/// damaged script reaches the parser as part of an operator's words (`grid 2\0` was reported as
/// `not '2'`, hiding the real problem). The CLI refuses such a script as text before parsing.
pub fn nul_line(text: &str) -> Option<usize> {
    let pos = text.find('\0')?;
    let bytes = &text.as_bytes()[..pos];
    let mut lines = 1usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // LF, CRLF and a lone CR all end a line, as in gk-lang's normalize_newlines.
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                lines += 1;
            }
            b'\n' => lines += 1,
            _ => {}
        }
        i += 1;
    }
    Some(lines)
}

/// The refusal for a script containing a NUL byte, naming its line.
pub fn nul_error(text: &str) -> Option<String> {
    nul_line(text).map(|line| {
        format!(
            "the script contains a NUL byte on line {line}: a script must be plain text; remove the NUL byte (save the script as text, not binary)"
        )
    })
}

/// Name unexpected positional words instead of printing the bare usage line. `after` is the
/// positional they followed (`OUT` or `OUTDIR`), `shape` says what the command takes.
pub fn extra_words(after: &str, shape: &str, extras: &[String]) -> String {
    let quoted: Vec<String> = extras.iter().map(|w| format!("'{w}'")).collect();
    let noun = if quoted.len() == 1 { "word" } else { "words" };
    format!(
        "unexpected extra {noun} after {after}: {} ({shape})",
        quoted.join(", ")
    )
}

/// True when a command word handed to a source-taking command (`gk lib`, `gk repl`) is a gk
/// script rather than a path or search phrase: it parses to at least one valid statement. A path
/// on disk is a source unless it is a `.gk` file or a small text file whose contents parse as a
/// script (`grid` the audio file stays a source). Ordinary search text such as
/// `Mr. Brightside`, `pat benatar` or `grid of thrones` does not parse, so it still searches.
pub fn script_as_source(word: &str) -> bool {
    let text = word.trim();
    if text.is_empty() {
        return false;
    }
    let path = Path::new(word);
    if path.exists() {
        let gk_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gk"));
        if gk_ext {
            return true;
        }
        let small_file = path
            .metadata()
            .map(|m| m.is_file() && m.len() <= 64 * 1024)
            .unwrap_or(false);
        if small_file {
            if let Ok(body) = fs::read_to_string(path) {
                return !gk_lang::parse(body.trim()).statements.is_empty();
            }
        }
        return false;
    }
    !gk_lang::parse(text).statements.is_empty()
}

/// The command that runs a script word the user meant: a script file on disk runs with
/// `gk run FILE`, an inline script with `gk -e 'SCRIPT'`.
pub fn script_run_command(word: &str) -> String {
    if Path::new(word).is_file() {
        format!("gk run {}", crate::shell_arg(word))
    } else {
        format!("gk -e {}", crate::shell_arg(word))
    }
}

/// Read one REPL line: LF, CRLF and a lone CR all end a line, like the statement splitter does
/// for script files and stdin. A CRLF leaves the LF as an empty next line, which the REPL skips.
/// A line past [`MAX_SCRIPT_BYTES`] (e.g. `/dev/zero` with no newline) is refused instead of
/// buffering without bound.
fn read_repl_line<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let too_large = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "the line is larger than 16 MiB ({MAX_SCRIPT_BYTES} bytes); a script line must be shorter"
            ),
        )
    };
    loop {
        let (n, end) = {
            let buf = reader.fill_buf()?;
            if buf.is_empty() {
                return if line.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(line))
                };
            }
            match buf.iter().position(|&b| b == b'\n' || b == b'\r') {
                Some(pos) => {
                    if line.len().saturating_add(pos) > MAX_SCRIPT_BYTES {
                        return Err(too_large());
                    }
                    line.extend_from_slice(&buf[..pos]);
                    (pos + 1, true)
                }
                None => {
                    if line.len().saturating_add(buf.len()) > MAX_SCRIPT_BYTES {
                        return Err(too_large());
                    }
                    line.extend_from_slice(buf);
                    (buf.len(), false)
                }
            }
        };
        reader.consume(n);
        if end {
            return Ok(Some(line));
        }
    }
}

/// An unknown `:command` line in the REPL: say it is a REPL command, not a script operator, list
/// the real commands, and suggest the nearest one (`:qu` -> `:q`, `:he` -> `:help`).
fn unknown_repl_command(text: &str) -> String {
    let cmd = text.split_whitespace().next().unwrap_or(text);
    const NAMES: [&str; 5] = [":q", ":quit", ":stop", ":help", ":patterns"];
    let hint = if cmd == text {
        // A known command the user kept typing (`:qu`, `:quit!`) trims to that command; a prefix
        // of a command (`:h`, `:he`, `:st`) suggests the command it starts. This beats a shorter
        // typo: `:h` is one edit from `:q`, but `:q` would quit the session.
        let command = NAMES
            .iter()
            .filter(|name| cmd.starts_with(*name))
            .max_by_key(|name| name.len())
            .copied()
            .or_else(|| {
                NAMES
                    .iter()
                    .filter(|name| name.starts_with(cmd))
                    .min_by_key(|name| name.len())
                    .copied()
            })
            .or_else(|| {
                NAMES
                    .iter()
                    .map(|name| (*name, edit_distance(cmd, name)))
                    .filter(|(name, d)| gk_lang::close_enough_to_suggest(cmd, name, *d))
                    .min_by_key(|(name, d)| (*d, std::cmp::Reverse(common_prefix_len(cmd, name))))
                    .map(|(name, _)| name)
            });
        command.map(|name| format!("did you mean '{name}'?"))
    } else {
        None
    };
    let tail = "the REPL commands are :help (this list), :patterns (pattern names), :q or :quit (quit) and :stop (silence the preview)";
    match hint {
        Some(hint) => {
            format!("'{text}' is not a REPL command; {hint} {tail}")
        }
        None => format!("'{text}' is not a REPL command; {tail}"),
    }
}

fn common_prefix_len(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}

/// Levenshtein distance between two short command names (chars, not bytes).
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Entry point for `gk -e ...` and `gk run ...`; `args` are the words after `-e` or `run`.
pub fn run(mode: &str, args: &[String], pick: Option<usize>) -> ExitCode {
    let usage = if mode == "-e" { USAGE_EXPR } else { USAGE_RUN };
    if args.first().map(String::as_str) == Some("--help")
        || args.first().map(String::as_str) == Some("-h")
    {
        crate::outln!("{usage}");
        crate::outln!(
            "Evaluates a gk script over SOURCE and writes OUT.wav and OUT.mp3 (the script is the whole program)."
        );
        crate::outln!(
            "--dump-grains PATH writes the edit list as `place_ms source_ms reversed` lines."
        );
        return ExitCode::SUCCESS;
    }
    // `--dump-grains PATH` (anywhere after the mode) writes the edit list as `place_ms source_ms reversed`
    // lines, the same columns as the grid modes' `--dump-grains`, so an edit list can be diffed with a golden.
    let mut dump: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut words = args.iter();
    while let Some(w) = words.next() {
        if w == "--" {
            // Everything after `--` is positional, even a path that starts with `--`.
            positional.extend(words.by_ref().cloned());
            break;
        } else if w == "--dump-grains" || w.starts_with("--dump-grains=") {
            if dump.is_some() {
                crate::errln!("--dump-grains given twice: write one grain log per gk");
                return ExitCode::from(2);
            }
            let inline = w.strip_prefix("--dump-grains=").map(str::to_string);
            let path = match inline {
                Some(p) => Some(p),
                None => words.next().cloned(),
            };
            match path {
                Some(p) if !p.is_empty() => dump = Some(PathBuf::from(expand_tilde(&p))),
                _ => {
                    crate::errln!("--dump-grains needs a PATH");
                    return ExitCode::from(2);
                }
            }
        } else if w == "--seed" || w.starts_with("--seed=") {
            // The README says the script form has no --seed flag: the seed is a `seed N` statement.
            crate::errln!(
                "the script form has no --seed flag: write `seed N` in the script, e.g. `gk -e 'seed 7 | grid 2 | pick random' SOURCE OUT.wav`"
            );
            return ExitCode::from(2);
        } else if w == "-e" || w == "run" {
            // A second script command is not an unknown flag: the positional check below names
            // the one-script-per-gk rule for `gk -e 'a' -e 'b' SOURCE OUT`.
            positional.push(w.clone());
        } else if w.starts_with('-') && w != "-" {
            // An unknown flag is never a file name here (novice PROGRAM #2614 for `--bogus`;
            // `-x` used to be taken as SOURCE and searched on YouTube). `-` stays the stdin script
            // placeholder, and after `--` every word is a positional path.
            crate::errln!("unknown flag {w}\n{usage}");
            return ExitCode::from(2);
        } else {
            positional.push(w.clone());
        }
    }
    let [text_arg, src, out] = positional.as_slice() else {
        // `gk -e 'a' -e 'b' SOURCE OUT` reaches here with the second `-e` as a positional word
        // (only the first is the mode), and a bare usage line did not say what was wrong.
        let has_e = positional.iter().any(|w| w == "-e");
        let has_run = positional.iter().any(|w| w == "run");
        if mode == "run" && has_e {
            // `gk run -e 'grid 4 | pat clave' SRC OUT`: run takes a file, not an inline script
            // (novice PROGRAM #2797: the old text told the user to join statements already joined).
            crate::errln!(
                "run takes a script file path, not -e: -e already holds a script, so drop run (gk -e 'SCRIPT' SOURCE OUT.wav)"
            );
        } else if mode == "-e" && has_run {
            crate::errln!(
                "-e already holds a script; run takes a script file path, so use one or the other (gk -e 'SCRIPT' SOURCE OUT.wav or gk run FILE SOURCE OUT.wav)"
            );
        } else if has_e || has_run {
            crate::errln!(
                "one script per gk: write both statements in one script, joined with | or a newline"
            );
        } else if positional.len() > 3 {
            // An unquoted script (`gk -e grid 1 src.wav out.wav`) or an extra output/path word
            // lands here; the bare usage line did not name the extra word or the quoting rule.
            crate::errln!(
                "{}",
                extra_words(
                    "OUT",
                    "gk takes one SOURCE and one OUT; a script with spaces must be quoted, e.g. gk -e 'grid 1 | pat x...' SOURCE OUT.wav",
                    &positional[3..]
                )
            );
        } else if !positional.is_empty() {
            // A script and at most SOURCE given: name the argument still missing instead of
            // printing only the usage line, and show the finished command with what was typed.
            let command = if mode == "-e" {
                format!("gk -e {}", crate::shell_arg(&positional[0]))
            } else {
                format!("gk run {}", crate::shell_arg(&positional[0]))
            };
            if let Some(src) = positional.get(1) {
                crate::errln!(
                    "{command} SOURCE is missing OUT.wav: name the audio output file after SOURCE:\n  \
                     {command} {} out.wav",
                    crate::shell_arg(src)
                );
            } else {
                crate::errln!(
                    "{command} is missing SOURCE and OUT.wav: name the audio file or URL and the output file:\n  \
                     {command} SOURCE OUT.wav"
                );
            }
        } else {
            crate::errln!("{usage}");
        }
        return ExitCode::from(2);
    };
    // Expand a quoted `~/...` path the shell did not get to expand (novice PROGRAM #2827).
    // `-e` holds script text, not a path, so only a `run` FILE and the audio paths are expanded.
    let text_arg = if mode == "run" && text_arg != "-" {
        expand_tilde(text_arg)
    } else {
        text_arg.clone()
    };
    let src = expand_tilde(src);
    let out = expand_tilde(out);
    if src.trim().is_empty() {
        crate::errln!("SOURCE is empty: give an audio file, a URL or search words");
        return ExitCode::from(2);
    }
    if out.is_empty() {
        crate::errln!("OUT is empty: give a file or folder name, like out.wav");
        return ExitCode::from(2);
    }
    if let Err((code, msg)) = preflight_out(&out) {
        crate::errln!("{msg}");
        return ExitCode::from(code);
    }
    // A grain-log path that can only fail (folder spelling, directory, file parent, read-only
    // parent) must not cost a script read, a source resolve/download or a full render first.
    if let Some(d) = &dump {
        if let Err((code, msg)) = preflight_grain_log(d) {
            crate::errln!("{msg}");
            return ExitCode::from(code);
        }
    }
    let text = if text_arg == "-" {
        match read_script_stdin() {
            Ok(t) => t,
            Err(msg) => {
                crate::errln!("{msg}");
                return ExitCode::from(2);
            }
        }
    } else if mode == "-e" {
        text_arg.clone()
    } else {
        match read_script_file(&text_arg) {
            Ok(t) => t,
            Err(msg) => {
                crate::errln!("{msg}");
                return ExitCode::from(2);
            }
        }
    };
    // Windows editors often save a script with a UTF-8 BOM; strip it rather than reporting the
    // invisible character as part of the first operator (`unknown operator '\u{feff}grid'`).
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
    if let Some(msg) = nul_error(&text) {
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    // `gk run FILE` reads a script file; a render or grain log must not replace it either. All
    // three collisions are decidable from the paths alone, so refuse them before resolving
    // SOURCE: a URL download or YouTube search must not run for a doomed command.
    let script_file = if mode == "run" && text_arg != "-" {
        Some(Path::new(&text_arg))
    } else {
        None
    };
    if let Err(msg) = check_script_output_conflicts(script_file, &out, dump.as_deref()) {
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    // A script that can place nothing (empty, `bogus 3`, `pick random`, `mix ""`, `euclid 0 8`)
    // is refused before resolving SOURCE: a URL download or YouTube search must not run for it.
    if let Some(mut msg) = gk_eval::text_only_refusal(&text) {
        if let Some(d) = &dump {
            msg.push_str(&format!(" (the grain log {} was not written)", d.display()));
        }
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    // SOURCE may be a local file, a YouTube or direct http(s) URL or `artist - track` search text:
    // resolve it beside the output files. `resolve` downloads into its destination's parent, so pass the actual WAV
    // path: an existing-folder OUT gets OUT/downloads/ beside its takes, not a sibling `downloads/`
    // in the folder above.
    let (wav_path, mp3_path) = output_paths(Path::new(&out));
    let resolved = match crate::source::resolve(&src, &wav_path, pick) {
        Ok(p) => p,
        Err(msg) => {
            if !msg.is_empty() {
                crate::errln!("{msg}");
            }
            return ExitCode::from(2);
        }
    };
    // Never write over the source: `gk -e ... song.mp3 song.wav` would otherwise replace the
    // source song.mp3 with the render's MP3 beside song.wav.
    for target in [&wav_path, &mp3_path] {
        if same_file(&resolved, target) {
            crate::errln!(
                "refusing to overwrite the source {}: OUT {out} would write {}; choose a different output name",
                resolved.display(),
                target.display()
            );
            return ExitCode::from(2);
        }
    }
    if let Some(d) = &dump {
        if same_file(&resolved, d) {
            crate::errln!(
                "refusing to overwrite the source {}: --dump-grains {} is the source; choose another path",
                resolved.display(),
                d.display()
            );
            return ExitCode::from(2);
        }
    }
    let source = match gk_audio::read_source(&resolved) {
        Ok(a) => a,
        Err(e) => {
            crate::errln!("cannot read source {}: {}", resolved.display(), e.plain());
            return ExitCode::from(2);
        }
    };
    let an = analyse(&source);
    match run_one(&text, &source, &an, Path::new(&out), dump.as_deref()) {
        Ok(o) => {
            for note in &o.notes {
                crate::errln!("note: {note}");
            }
            crate::outln!("{}", o.summary);
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            let msg = match &dump {
                Some(d) if msg.contains("(the grain log was not written)") => msg.replace(
                    "(the grain log was not written)",
                    &format!("(the grain log {} was not written)", d.display()),
                ),
                _ => msg,
            };
            if !msg.is_empty() {
                crate::errln!("{msg}");
            }
            ExitCode::from(code)
        }
    }
}

/// `gk repl SOURCE OUTDIR`: one script per line over one source. Each script that places grains renders
/// OUTDIR/NNN.wav (+ mp3), where NNN is the next free number (reopening the directory never overwrites a take).
/// A bad line prints its notes and the session goes on; a line starting with `:` is a REPL command
/// (`:help`, `:q`/`:quit`, `:stop`), never a script statement; `:q` or end of input leaves.
///
/// `--play` (opt-in; needs a terminal for stdin) auditions each successful render through the platform player
/// ([`player`]): the previous preview is stopped and the new one starts. `:stop` silences the preview and the
/// session goes on.
pub fn repl(args: &[String], pick: Option<usize>) -> ExitCode {
    if args.first().map(String::as_str) == Some("--help")
        || args.first().map(String::as_str) == Some("-h")
    {
        crate::outln!("{USAGE_REPL}");
        return ExitCode::SUCCESS;
    }
    let mut play = false;
    let mut rest: Vec<&String> = Vec::new();
    let mut options_done = false;
    for a in args {
        if !options_done {
            if a == "--" {
                options_done = true;
                continue;
            }
            if a == "--play" {
                play = true;
                continue;
            }
            if a.starts_with('-') && a != "-" {
                crate::errln!("unknown flag {a}\n{USAGE_REPL}");
                return ExitCode::from(2);
            }
        }
        rest.push(a);
    }
    let [src, outdir] = rest.as_slice() else {
        if rest.len() == 1 && script_as_source(rest[0]) {
            let script = rest[0];
            crate::errln!(
                "gk repl takes SOURCE OUTDIR, not a script: '{script}' is a script (OUTDIR is missing).\n  \
                 Type scripts one per line after the prompt, or run this one with:\n  \
                 {} SOURCE OUT.wav",
                script_run_command(script)
            );
        } else if rest.len() == 1 {
            let source = rest[0];
            let play_flag = if play { "--play " } else { "" };
            crate::errln!(
                "gk repl SOURCE is missing OUTDIR: name the folder for takes after SOURCE:\n  \
                 gk repl {play_flag}{} out",
                crate::shell_arg(source)
            );
        } else if rest.len() > 2 {
            crate::errln!(
                "{}",
                extra_words(
                    "OUTDIR",
                    "gk repl takes one SOURCE and one OUTDIR",
                    &rest[2..].iter().map(|w| w.to_string()).collect::<Vec<_>>()
                )
            );
        } else {
            let command = if play { "gk repl --play" } else { "gk repl" };
            crate::errln!(
                "{command} is missing SOURCE and OUTDIR: name the audio file or URL and the folder for takes:\n  \
                 {command} SOURCE OUTDIR"
            );
        }
        return ExitCode::from(2);
    };
    let src = expand_tilde(src);
    let outdir = expand_tilde(outdir);
    if script_as_source(&src) {
        crate::errln!(
            "gk repl takes SOURCE OUTDIR, not a script: '{src}' is a script.\n  \
             Type scripts one per line after the prompt, or run this one with:\n  \
             {} SOURCE {}",
            script_run_command(&src),
            crate::shell_arg(&format!("{}/out.wav", outdir.trim_end_matches(['/', '\\'])))
        );
        return ExitCode::from(2);
    }
    if src.trim().is_empty() {
        crate::errln!("SOURCE is empty: give an audio file, a URL or search words");
        return ExitCode::from(2);
    }
    if outdir.is_empty() {
        crate::errln!("OUTDIR is empty: give a folder name, like out");
        return ExitCode::from(2);
    }
    let outdir = resolve_folder_path(Path::new(&outdir));
    let interactive = std::io::stdin().is_terminal();
    if play && !interactive {
        crate::errln!("--play needs a terminal: piped input is export-only");
        return ExitCode::from(2);
    }
    // Check OUTDIR before resolving SOURCE: a YouTube search or download (and its `downloads/`
    // folder) must not run for a folder that cannot take a take.
    if let Err(msg) = preflight_outdir(&outdir) {
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    // SOURCE may be a local file, a URL or search text: resolve it once. `resolve` downloads
    // into the parent of its destination, so point it at a path inside OUTDIR: a REPL URL
    // belongs in OUTDIR/downloads beside the takes, not beside OUTDIR (where an unwritable
    // parent or an unrelated sibling folder would block or collect it).
    let dest = outdir.join("out.wav");
    let resolved = match crate::source::resolve(&src, &dest, pick) {
        Ok(p) => p,
        Err(msg) => {
            if !msg.is_empty() {
                crate::errln!("{msg}");
            }
            return ExitCode::from(2);
        }
    };
    let source = match gk_audio::read_source(&resolved) {
        Ok(a) => a,
        Err(e) => {
            crate::errln!("cannot read source {}: {}", resolved.display(), e.plain());
            return ExitCode::from(2);
        }
    };
    let an = analyse(&source);
    // Fail at start, not at the first render: a missing OUTDIR would otherwise print a write error per
    // line, and the next free NNN scan below already reads the directory.
    if let Err(e) = fs::create_dir_all(&outdir) {
        crate::errln!(
            "cannot create {}: {}",
            outdir.display(),
            gk_audio::plain_io(&e)
        );
        return ExitCode::from(2);
    }
    // A newly created folder inherits the ancestor that `preflight_outdir` probed; probe the
    // folder itself too so a restrictive default ACL still fails at start, not per script line.
    if let Err(e) = probe_writable_dir(&outdir) {
        crate::errln!(
            "cannot write in {}: {}; choose a writable folder",
            outdir.display(),
            gk_audio::plain_io(&e)
        );
        return ExitCode::from(2);
    }
    // The next free NNN: a reopened directory keeps its earlier takes (they are never overwritten).
    // A take is a WAV and its MP3: skip a number if either file is already there or either path
    // names the source (a source inside OUTDIR such as `002.wav`), so the script is written to
    // the next free number instead of being dropped.
    let mut next = 1usize;
    let mut preview = player::Preview::new(play);
    let stdin = std::io::stdin();
    loop {
        if interactive {
            crate::err!("gk> ");
            let _ = std::io::stderr().flush();
        }
        let raw = match read_repl_line(&mut stdin.lock()) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                crate::errln!("cannot read the script line: {}", gk_audio::plain_io(&e));
                return ExitCode::from(2);
            }
        };
        let line = match String::from_utf8(raw) {
            Ok(s) => s,
            Err(_) => {
                // A bad byte in one line drops that line like any other bad statement; the session
                // keeps reading, the same way `gk -e -` and `gk run -` report invalid UTF-8.
                crate::errln!(
                    "note: that line is not valid UTF-8; dropped (a script line must be UTF-8 text)"
                );
                continue;
            }
        };
        let trimmed = line.trim();
        let text = trimmed.strip_prefix('\u{feff}').unwrap_or(trimmed);
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if text.contains('\0') {
            // Like bad UTF-8, a corrupt line is dropped and the session goes on.
            crate::errln!(
                "note: that line contains a NUL byte; dropped (a script line must be plain text)"
            );
            continue;
        }
        if text == ":q" || text == ":quit" {
            break;
        }
        if text == ":stop" {
            preview.stop();
            continue;
        }
        if text == ":help" {
            crate::errln!("{REPL_HELP}");
            continue;
        }
        if text == ":patterns" {
            crate::err!("{}", patterns_text());
            continue;
        }
        if text.starts_with(':') {
            // A colon line is a REPL command, never a script statement: `:qu` used to be parsed as
            // an unknown operator and then refused as a script that placed no grains.
            crate::errln!("{}", unknown_repl_command(text));
            continue;
        }
        let out = loop {
            let candidate = outdir.join(format!("{next:03}.wav"));
            let mp3 = candidate.with_extension("mp3");
            if same_file(&resolved, &candidate) || same_file(&resolved, &mp3) {
                crate::errln!(
                    "note: {} is the source; skipping to the next free take",
                    candidate.display()
                );
                next += 1;
                continue;
            }
            // `symlink_metadata` also sees a broken symlink (`exists()` follows it and says no),
            // so a stray dangling link at a take number is kept instead of replaced by the render.
            if fs::symlink_metadata(&candidate).is_ok() || fs::symlink_metadata(&mp3).is_ok() {
                next += 1;
                continue;
            }
            break candidate;
        };
        match run_one(text, &source, &an, &out, None) {
            Ok(o) => {
                for note in &o.notes {
                    crate::errln!("note: {note}");
                }
                crate::outln!("{}", o.summary);
                next += 1;
                preview.play(&o.wav);
            }
            Err((_, msg)) => {
                if !msg.is_empty() {
                    crate::errln!("{msg}");
                }
            }
        }
    }
    ExitCode::SUCCESS
}

/// What one script run produced: the WAV it wrote and every note (dropped statements, unapplied
/// speed, ...). The caller decides where the notes go (stderr for `gk -e`, the Run log for the TUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub wav: PathBuf,
    pub grains: usize,
    /// The "wrote ..." success line; the caller prints it after the notes so a dropped
    /// statement is never buried under a success summary (novice PROGRAM #2732).
    pub summary: String,
    pub notes: Vec<String>,
}

/// Parse, evaluate and render one script over `source`. An `Err` carries its exit code and
/// message, and the REPL keeps going after it; notes come back in the `Ok` (and are printed for
/// the statements dropped before a failure).
pub fn run_one(
    text: &str,
    source: &Audio,
    an: &Analysis,
    out: &Path,
    dump: Option<&Path>,
) -> Result<Outcome, (u8, String)> {
    run_script(text, source, an, out, dump)
}

fn run_script(
    text: &str,
    source: &Audio,
    an: &Analysis,
    out: &Path,
    dump: Option<&Path>,
) -> Result<Outcome, (u8, String)> {
    let o = gk_eval::run_script(text, source, an, dump.is_some())?;
    let (wav, summary) = write_wav_mp3_and_dump(
        out,
        o.audio,
        o.grains,
        dump.map(|path| (path, gk_eval::grain_log(&o.edits))),
    )?;
    Ok(Outcome {
        wav,
        grains: o.grains,
        summary,
        notes: o.notes,
    })
}

/// Check that a directory accepts a new file by creating and removing a hidden probe beside the
/// takes. Permission bits alone miss ACLs, read-only mounts and ownership.
fn probe_writable_dir(dir: &Path) -> std::io::Result<()> {
    let pid = std::process::id();
    for n in 0..1000u32 {
        let probe = dir.join(format!(".gk-write-probe-{pid}-{n}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(_) => {
                let _ = fs::remove_file(&probe);
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free probe name",
    ))
}

/// Why a folder cannot take a new file: when the folder itself is already there and fails the
/// writable probe, report the probe error; when the folder is missing and its nearest existing
/// ancestor is the one refusing the probe, say which folder is missing and which ancestor is not
/// writable instead of blaming the target path's permissions (novice PROGRAM #2876).
fn folder_write_failure(folder: &Path, existing: &Path, e: &std::io::Error) -> String {
    if existing == folder {
        return format!("{}; choose a writable folder", gk_audio::plain_io(e));
    }
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        format!(
            "folder {} does not exist and cannot be created because {} is not writable; create the folder first or choose a writable folder",
            folder.display(),
            existing.display()
        )
    } else {
        format!(
            "folder {} does not exist and {} could not be written: {}; create the folder first or choose a writable folder",
            folder.display(),
            existing.display(),
            gk_audio::plain_io(e)
        )
    }
}

/// Resolve `.` and `..` without creating anything. Existing symlinks and existing non-folders
/// are kept as written: `link/..` must follow the link, and `file/..` must still be refused by
/// the component checks. A missing folder before `..` (`missing/../out.wav`) cancels lexically
/// instead of `create_dir_all` creating `missing` on the way through it. A path with no
/// components left names the current folder.
fn resolve_folder_path(path: &Path) -> PathBuf {
    let mut folder = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let keep = matches!(folder.components().next_back(), Some(Component::Normal(_)))
                    && match fs::symlink_metadata(&folder) {
                        Ok(m) => m.file_type().is_symlink() || !m.is_dir(),
                        Err(_) => false,
                    };
                if keep {
                    folder.push(comp.as_os_str());
                } else if folder.file_name().is_some() {
                    folder.pop();
                } else if !folder.has_root() {
                    folder.push(comp.as_os_str());
                }
            }
            other => folder.push(other.as_os_str()),
        }
    }
    if folder.as_os_str().is_empty() {
        folder.push(".");
    }
    folder
}

/// Refuse a REPL OUTDIR before SOURCE is resolved: an existing non-folder, a file or broken
/// symlink in the path, or the nearest existing folder refusing a new file. Does not create the
/// folder, so a failed source lookup leaves no empty OUTDIR behind.
fn preflight_outdir(outdir: &Path) -> Result<(), String> {
    let path = outdir;
    match fs::metadata(path) {
        Ok(m) if !m.is_dir() => {
            return Err(format!(
                "{} is a file, not a folder; give a folder name or delete the file",
                path.display()
            ))
        }
        Ok(_) => {
            if let Err(e) = probe_writable_dir(path) {
                return Err(format!(
                    "cannot write in {}: {}",
                    path.display(),
                    folder_write_failure(path, path, &e)
                ));
            }
            return Ok(());
        }
        Err(_) => {
            if let Some(blocker) = first_file_component(path) {
                return Err(format!(
                    "{}; remove it or choose another folder",
                    blocker.describe()
                ));
            }
        }
    }
    let mut existing = path;
    while !existing.exists() {
        match existing.parent() {
            Some(p) if !p.as_os_str().is_empty() => existing = p,
            _ => {
                existing = Path::new(".");
                break;
            }
        }
    }
    if existing.is_dir() {
        if let Err(e) = probe_writable_dir(existing) {
            return Err(format!(
                "cannot write in {}: {}",
                path.display(),
                folder_write_failure(path, existing, &e)
            ));
        }
    }
    Ok(())
}

/// Refuse the `recordings` folder before the mic opens when a file blocks it or the nearest
/// existing ancestor refuses a new file (read-only folder, ACL), so a take is not recorded only
/// to fail saving.
pub fn preflight_record_dir(dir: &Path) -> Result<(), String> {
    if let Some(blocker) = first_file_component(dir) {
        return Err(format!(
            "{}; remove it or choose another folder",
            blocker.describe()
        ));
    }
    let mut existing = dir;
    while !existing.exists() {
        match existing.parent() {
            Some(p) if !p.as_os_str().is_empty() => existing = p,
            _ => {
                existing = Path::new(".");
                break;
            }
        }
    }
    if existing.is_dir() {
        if let Err(e) = probe_writable_dir(existing) {
            return Err(format!(
                "cannot write in {}: {}",
                dir.display(),
                folder_write_failure(dir, existing, &e)
            ));
        }
    }
    Ok(())
}

/// Pick the take file under `recordings/` for `stamp`: `rec-<stamp>.wav`, then
/// `rec-<stamp>-2.wav`, `-3`, ... while an earlier take started in the same second is still
/// there. A take is saved, not silently replaced, when two recordings start in one second.
/// `symlink_metadata` also sees a broken symlink, so a dangling link at a take name is skipped
/// rather than written through to its target.
pub fn unique_take_path(dir: &Path, stamp: &str) -> PathBuf {
    let taken = |p: &Path| fs::symlink_metadata(p).is_ok();
    let first = dir.join(format!("rec-{stamp}.wav"));
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("rec-{stamp}-{n}.wav")))
        .find(|p| !taken(p))
        .unwrap_or(first)
}

/// True when `path` exists and names neither a regular file nor a folder: a pipe (FIFO),
/// device or socket. Staging writes a sibling temp file and renames it over `path`, which would
/// destroy a named pipe and can never replace a device; refuse these instead of letting the
/// parent-folder write probe report a misleading "permission denied" or silently replacing one.
fn is_non_regular_target(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => !meta.is_file() && !meta.is_dir(),
        Err(_) => false,
    }
}

/// Refuse an OUT written with a trailing folder separator that names an existing file
/// (`victim.wav/`). `output_paths` trims the separator for a missing folder name, so without
/// this check the trimmed name would replace the existing file instead of refusing like any
/// other path that names a file as a folder.
pub fn preflight_out(out: &str) -> Result<(), (u8, String)> {
    let raw = Path::new(out);
    let resolved = resolve_folder_path(raw);
    let path = resolved.as_path();
    if ends_with_separator(raw) || names_a_folder(raw) {
        // The folder the folder-style spelling names, after the same lexical resolution the
        // write uses, so `missing/../victim.wav/` still sees the existing `victim.wav`.
        if !path.as_os_str().is_empty() {
            match first_file_component(path) {
                Some(NonFolder::File(p)) => {
                    return Err((
                        2,
                        format!(
                            "{} is a file, not a folder; remove it or choose another name",
                            p.display()
                        ),
                    ))
                }
                Some(blocker @ NonFolder::BrokenLink { .. }) => {
                    return Err((
                        2,
                        format!("{}; remove it or choose another name", blocker.describe()),
                    ))
                }
                None => {}
            }
        }
    }
    // An output path whose write can only fail is refused before the source is resolved, so a
    // URL download or YouTube search does not run and the mix does not render first. The exit
    // code and message match the write path (`write_wav_mp3`): a folder component that is a
    // file or broken symlink, a target that is itself a directory, or a read-only folder (or a
    // missing folder whose nearest existing ancestor is read-only). Nothing is created: the
    // checks only probe an existing folder and remove the probe at once.
    let (wav, mp3) = output_paths(path);
    if let Some(dir) = wav.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Some(blocker) = first_file_component(dir) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: {}; remove it or choose another path",
                    wav.display(),
                    blocker.describe()
                ),
            ));
        }
    }
    for target in [&wav, &mp3] {
        if target.is_dir() {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: {}",
                    target.display(),
                    gk_audio::plain_io(&std::io::Error::from(std::io::ErrorKind::IsADirectory))
                ),
            ));
        }
        if is_non_regular_target(target) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: it is not a regular file (a pipe, device or socket); remove it or choose another path",
                    target.display()
                ),
            ));
        }
    }
    let parent = wav
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut existing = parent;
    while !existing.exists() {
        match existing.parent() {
            Some(p) if !p.as_os_str().is_empty() => existing = p,
            _ => {
                existing = Path::new(".");
                break;
            }
        }
    }
    if existing.is_dir() {
        if let Err(e) = probe_writable_dir(existing) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: {}",
                    wav.display(),
                    folder_write_failure(parent, existing, &e)
                ),
            ));
        }
    }
    Ok(())
}

/// Level, quantise and write the WAV and its MP3 (the same steps as the amc render's `write_output`).
/// An OUT that is an existing directory gets `out.wav` and `out.mp3` inside it, like the amc
/// form's output dir; a `.wav` or `.mp3` name (either case) keeps that file and swaps the other extension;
/// any other OUT name gets both extensions appended (`notes.txt` writes `notes.txt.wav` and
/// `notes.txt.mp3`, not `notes.wav`).
pub(crate) fn output_paths(out: &Path) -> (PathBuf, PathBuf) {
    let resolved = resolve_folder_path(out);
    let out = resolved.as_path();
    if out.is_dir() {
        return (out.join("out.wav"), out.join("out.mp3"));
    }
    // `resolve_folder_path` cancels a missing folder before `..` lexically. A trailing `..`
    // left here is behind an existing symlink or non-folder (`file/..`, broken `link/..`):
    // resolve it lexically only to name the files for the preflight refusal, so the check sees
    // the blocker instead of appending `.wav` to `..`.
    if matches!(out.components().next_back(), Some(Component::ParentDir)) {
        let mut folder = PathBuf::new();
        for comp in out.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    if folder.file_name().is_some() {
                        folder.pop();
                    } else if !folder.has_root() {
                        folder.push(comp.as_os_str());
                    }
                }
                other => folder.push(other.as_os_str()),
            }
        }
        if folder.as_os_str().is_empty() {
            folder.push(".");
        }
        return output_paths(&folder);
    }
    // A trailing separator on a missing name (`newdir/`) is not a file stem: without trimming,
    // appending `.wav` writes hidden `newdir/.wav`. Components also normalises a trailing `/.`.
    let base = out.components().as_path();
    // Rust's Path::extension treats a bare dotfile (`.wav`) as having no extension, though its
    // name ends in `.wav`; name the pair directly so OUT `.wav` keeps `.wav` and gets `.mp3`.
    match base.file_name().and_then(|n| n.to_str()) {
        Some(n) if n.eq_ignore_ascii_case(".wav") => {
            return (base.to_path_buf(), base.with_file_name(".mp3"))
        }
        Some(n) if n.eq_ignore_ascii_case(".mp3") => {
            return (base.with_file_name(".wav"), base.to_path_buf())
        }
        _ => {}
    }
    match base.extension().and_then(|x| x.to_str()) {
        Some(x) if x.eq_ignore_ascii_case("wav") => {
            (base.to_path_buf(), swap_extension(base, "mp3"))
        }
        Some(x) if x.eq_ignore_ascii_case("mp3") => {
            (swap_extension(base, "wav"), base.to_path_buf())
        }
        _ => {
            let mut wav = base.as_os_str().to_os_string();
            wav.push(".wav");
            let mut mp3 = base.as_os_str().to_os_string();
            mp3.push(".mp3");
            (PathBuf::from(wav), PathBuf::from(mp3))
        }
    }
}

/// Folder for `--record` takes beside OUT, using the same folder `output_paths` resolves:
/// an existing folder gets its own `recordings/`; otherwise the take goes in the resolved WAV
/// path's folder (`sub/recordings` for `sub/out.wav`, `./recordings` for `newdir/` or
/// `newdir/..`). Resolving first means `newdir/..` does not create a missing `newdir` through
/// `create_dir_all`.
pub fn record_take_dir(out: &Path) -> PathBuf {
    let (wav, _) = output_paths(out);
    wav.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .join("recordings")
}

/// Replace a matched `.wav`/`.mp3` suffix by another three-letter extension without going
/// through `Path::with_extension`, which turns a dot-leading name like `..wav` into `..`
/// (the parent folder) because Rust's file stem is `.`.
fn swap_extension(base: &Path, to: &str) -> PathBuf {
    let Some(name) = base.file_name().and_then(|n| n.to_str()) else {
        return base.with_extension(to);
    };
    let mut swapped = name[..name.len() - 3].to_string();
    swapped.push_str(to);
    base.with_file_name(swapped)
}

/// What sits where a folder must be: a plain file, or a symlink whose target is missing (so
/// `create_dir_all` fails with `File exists` without naming the link, and preflight checks
/// that follow symlinks must not mistake it for a folder that can be created).
enum NonFolder {
    File(PathBuf),
    /// A symlink whose target does not resolve (dangling or looping).
    BrokenLink {
        path: PathBuf,
        target: Option<PathBuf>,
    },
}

impl NonFolder {
    fn describe(&self) -> String {
        match self {
            NonFolder::File(path) => format!("{} is a file, not a folder", path.display()),
            NonFolder::BrokenLink {
                path,
                target: Some(target),
            } => format!(
                "{} is a broken symlink (it points to {}, which does not exist), not a folder",
                path.display(),
                target.display()
            ),
            NonFolder::BrokenLink { path, target: None } => {
                format!("{} is a broken symlink, not a folder", path.display())
            }
        }
    }
}

/// The first existing path component of `path` that cannot serve as a folder (a plain file, a
/// symlink to a file, or a broken symlink), so `create_dir_all` failures can say what is in
/// the way. Existing directories and symlinks to directories pass.
fn first_file_component(path: &Path) -> Option<NonFolder> {
    let mut cur = PathBuf::new();
    for comp in path.components() {
        cur.push(comp.as_os_str());
        match fs::metadata(&cur) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Some(NonFolder::File(cur)),
            Err(_) => {
                // `metadata` follows symlinks; a broken link looks like a missing path there,
                // yet `create_dir_all` fails on it instead of creating the folder.
                if let Ok(m) = fs::symlink_metadata(&cur) {
                    if m.file_type().is_symlink() {
                        return Some(NonFolder::BrokenLink {
                            target: fs::read_link(&cur).ok(),
                            path: cur,
                        });
                    }
                }
                // A missing component means nothing deeper exists yet and `create_dir_all`
                // will create the whole suffix; keep walking so Windows prefixes are skipped.
            }
        }
    }
    None
}

/// Normalise a path component by component: canonicalise every prefix that exists (resolving
/// symlinks), and apply `.`/`..` lexically to the not-yet-existing suffix. The old
/// "canonicalise the parent" shortcut failed when a missing folder came before `..`
/// (`missing/../d/song.wav`): `create_dir_all` then created `missing`, resolved the `..`, and
/// quietly overwrote the source.
fn normalized_path(p: &Path) -> Option<PathBuf> {
    fn walk(cur: &mut PathBuf, path: &Path, depth: u8) -> Option<()> {
        if depth > 40 {
            return None;
        }
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    cur.pop();
                }
                Component::RootDir | Component::Prefix(_) => {
                    cur.push(comp.as_os_str());
                }
                Component::Normal(name) => {
                    let next = cur.join(name);
                    if let Ok(c) = fs::canonicalize(&next) {
                        *cur = c;
                    } else if let Ok(target) = fs::read_link(&next) {
                        // A dangling symlink still names its target (the file may be created later).
                        if target.is_absolute() {
                            cur.clear();
                        }
                        walk(cur, &target, depth + 1)?;
                    } else {
                        *cur = next;
                    }
                }
            }
        }
        Some(())
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(p)
    };
    let mut cur = PathBuf::new();
    walk(&mut cur, &abs, 0)?;
    Some(cur)
}

/// True when two paths name the same file, including through a symlink, a hard link, a `.`/`..`
/// spelling or a not-yet-existing folder before `..` (as in `missing/../d/song.wav`).
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    if let (Some(x), Some(y)) = (normalized_path(a), normalized_path(b)) {
        if same_spelling(&x, &y, cfg!(any(windows, target_os = "macos"))) {
            return true;
        }
    }
    same_file_identity(a, b)
}

/// True when two existing paths are the same file on disk (same device and inode on Unix), so a
/// hard link to the source or to the script is refused like a symlink.
#[cfg(unix)]
fn same_file_identity(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file_identity(_a: &Path, _b: &Path) -> bool {
    false
}

fn path_components_match(x: &Component<'_>, y: &Component<'_>, case_insensitive: bool) -> bool {
    if case_insensitive {
        x.as_os_str().to_string_lossy().to_lowercase()
            == y.as_os_str().to_string_lossy().to_lowercase()
    } else {
        x.as_os_str() == y.as_os_str()
    }
}

/// True when `child` names a path strictly inside `ancestor` (one normalised path's components
/// are a proper prefix of the other's). Used to refuse a grain log inside an audio output path,
/// or an audio output inside the grain log path: both are a file, so neither can contain the
/// other.
fn path_inside(child: &Path, ancestor: &Path) -> bool {
    let (Some(child), Some(ancestor)) = (normalized_path(child), normalized_path(ancestor)) else {
        return false;
    };
    let case_insensitive = cfg!(any(windows, target_os = "macos"));
    let mut ac = ancestor.components();
    let mut cc = child.components();
    loop {
        match (ac.next(), cc.next()) {
            (Some(x), Some(y)) => {
                if !path_components_match(&x, &y, case_insensitive) {
                    return false;
                }
            }
            (None, Some(_)) => return true,
            _ => return false,
        }
    }
}

/// Compare two normalised paths as the target filesystem would. Windows and default macOS
/// volumes are case-insensitive, so `out.MP3` and `out.mp3` name one file even before either
/// exists; a byte-only check let `--dump-grains out.MP3` pass preflight and then replace the
/// render's own MP3 on those targets. Linux keeps the exact spelling (two distinct files).
fn same_spelling(a: &Path, b: &Path, case_insensitive: bool) -> bool {
    if !case_insensitive {
        return a == b;
    }
    let mut ac = a.components();
    let mut bc = b.components();
    loop {
        match (ac.next(), bc.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) => {
                if !path_components_match(&x, &y, case_insensitive) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// Refuse an OUT or `--dump-grains` path that would replace the script file, or a
/// `--dump-grains` that names the render's own WAV or MP3. `gk run` calls this before reading
/// anything; `gk --record` calls it before opening the mic, so a doomed take is never recorded.
pub fn check_script_output_conflicts(
    script_file: Option<&Path>,
    out: &str,
    dump: Option<&Path>,
) -> Result<(), String> {
    let (wav_path, mp3_path) = output_paths(Path::new(out));
    if let Some(s) = script_file {
        for target in [&wav_path, &mp3_path] {
            if same_file(s, target) {
                return Err(format!(
                    "refusing to overwrite the script {}: OUT {out} would write {}; choose a different output name",
                    s.display(),
                    target.display()
                ));
            }
        }
    }
    if let Some(d) = dump {
        if let Some(s) = script_file {
            if same_file(s, d) {
                return Err(format!(
                    "refusing to overwrite the script {}: --dump-grains {} is the script; choose another path",
                    s.display(),
                    d.display()
                ));
            }
        }
        for target in [&wav_path, &mp3_path] {
            if same_file(target, d) {
                return Err(format!(
                    "refusing to overwrite the output {}: --dump-grains {} names the same file; choose another path",
                    target.display(),
                    d.display()
                ));
            }
            if path_inside(d, target) {
                return Err(format!(
                    "refusing to overwrite the output {}: --dump-grains {} would be written inside it; choose another path",
                    target.display(),
                    d.display()
                ));
            }
            if path_inside(target, d) {
                return Err(format!(
                    "refusing to overwrite the output {}: --dump-grains {} names a folder containing it; choose another path",
                    target.display(),
                    d.display()
                ));
            }
        }
    }
    Ok(())
}

/// Level, quantise, write the WAV and its MP3, then write the optional grain log. The log is
/// staged beside its target before any audio is written, so a failed grain log leaves the audio
/// untouched (including pre-existing files) and a failed render leaves no log behind.
pub(crate) fn write_wav_mp3_and_dump(
    out: &Path,
    audio: Audio,
    grains: usize,
    dump: Option<(&Path, String)>,
) -> Result<(PathBuf, String), (u8, String)> {
    // Resolve the output names before staging the grain log: staging creates the log's
    // missing parent folder, and if that folder is also OUT (`OUT take --dump-grains
    // take/out.wav` with `take` missing) resolving afterwards sees a directory and flips the
    // audio from `take.wav`/`take.mp3` to `take/out.wav`/`take/out.mp3`, after the conflict
    // check compared the dump against the first pair, so the grain log replaces the WAV.
    let (wav_path, mp3_path) = output_paths(out);
    let dump = dump.map(|(path, content)| (resolve_folder_path(path), content));
    let staged_log = match dump {
        Some((path, content)) => {
            let tmp = stage_grain_log(&path, &content)?;
            Some((path, tmp))
        }
        None => None,
    };
    let (wav, summary) = match write_wav_mp3(&wav_path, &mp3_path, audio, grains) {
        Ok(x) => x,
        Err(e) => {
            if let Some((_, tmp)) = &staged_log {
                let _ = fs::remove_file(tmp);
            }
            return Err(e);
        }
    };
    if let Some((path, tmp)) = staged_log {
        if let Err(e) = replace_file(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write grain log {}: {}",
                    path.display(),
                    gk_audio::plain_io(&e)
                ),
            ));
        }
    }
    Ok((wav, summary))
}

/// Refuse grain-log paths that can only fail after audio is written: a folder spelling
/// (`dumps/`, `dumps/.`, `dumps/..`, `.`, `..`), an existing directory, or a parent that is a
/// file. Callers stage the log before audio (`stage_grain_log`) and `gk --record` calls this
/// before opening the mic, so a doomed log never costs a take or replaces existing audio.
pub fn preflight_grain_log(path: &Path) -> Result<(), (u8, String)> {
    let shown = path.display();
    if ends_with_separator(path) {
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write grain log {shown}: it ends with a folder separator, so it names a folder, not a file; write a file path such as {shown}log.tsv"
            ),
        ));
    }
    if names_a_folder(path) {
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write grain log {shown}: it names a folder, not a file; write a file path such as log.tsv"
            ),
        ));
    }
    let resolved = resolve_folder_path(path);
    let path = resolved.as_path();
    if path.is_dir() {
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write grain log {shown}: it names a folder, not a file; write a file path such as {}",
                path.join("log.tsv").display()
            ),
        ));
    }
    if is_non_regular_target(path) {
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write grain log {shown}: it is not a regular file (a pipe, device or socket); remove it or choose another path"
            ),
        ));
    }
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Some(blocker) = first_file_component(dir) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write grain log {shown}: {}; remove it or choose another path",
                    blocker.describe()
                ),
            ));
        }
    }
    // Structure checks pass in a read-only folder, but the write still fails after `--record`
    // has opened the mic. Probe the nearest existing ancestor so a doomed take is refused first.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut existing = parent;
    while !existing.exists() {
        match existing.parent() {
            Some(p) if !p.as_os_str().is_empty() => existing = p,
            _ => {
                existing = Path::new(".");
                break;
            }
        }
    }
    if existing.is_dir() {
        if let Err(e) = probe_writable_dir(existing) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write grain log {shown}: {}",
                    folder_write_failure(parent, existing, &e)
                ),
            ));
        }
    }
    Ok(())
}

/// Create the log's parent directory and write its content to a hidden sibling, so a blocked
/// log path fails before any audio is written or replaced.
fn stage_grain_log(path: &Path, content: &str) -> Result<PathBuf, (u8, String)> {
    preflight_grain_log(path)?;
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(e) = fs::create_dir_all(dir) {
            let why = match first_file_component(dir) {
                Some(blocker) => {
                    format!("{}; remove it or choose another path", blocker.describe())
                }
                None => format!(
                    "the directory {} could not be created: {}",
                    dir.display(),
                    gk_audio::plain_io(&e)
                ),
            };
            return Err((
                3,
                format!("UNKNOWN: cannot write grain log {}: {why}", path.display()),
            ));
        }
    }
    let tmp = temp_sibling(path);
    if let Err(e) = fs::write(&tmp, content) {
        let _ = fs::remove_file(&tmp);
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write grain log {}: {}",
                path.display(),
                gk_audio::plain_io(&e)
            ),
        ));
    }
    Ok(tmp)
}

pub(crate) fn write_wav_mp3(
    wav: &Path,
    mp3: &Path,
    mut audio: Audio,
    grains: usize,
) -> Result<(PathBuf, String), (u8, String)> {
    for s in audio.samples.iter_mut() {
        *s = (s.clamp(-1.0, 1.0) * 32768.0).floor() / 32768.0;
    }
    if let Some(note) = gk_audio::loudness::normalize_loudness_with_note(&mut audio.samples) {
        crate::errln!("{note}");
    }
    if let Some(dir) = wav.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(e) = fs::create_dir_all(dir) {
            // Name the directory that failed, as the amc path does (novice finding #1004).
            let why = match first_file_component(dir) {
                Some(blocker) => {
                    format!("{}; remove it or choose another path", blocker.describe())
                }
                None => format!(
                    "the directory {} could not be created: {}",
                    dir.display(),
                    gk_audio::plain_io(&e)
                ),
            };
            return Err((3, format!("UNKNOWN: cannot write {}: {why}", wav.display())));
        }
    }
    for target in [wav, mp3] {
        if target.is_dir() {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: {}",
                    target.display(),
                    gk_audio::plain_io(&std::io::Error::from(std::io::ErrorKind::IsADirectory))
                ),
            ));
        }
        if is_non_regular_target(target) {
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: it is not a regular file (a pipe, device or socket); remove it or choose another path",
                    target.display()
                ),
            ));
        }
    }
    // Stage both files beside the targets, then put them in place only after both encodings and
    // writes succeeded: a blocked MP3 target names the MP3 and leaves no fresh WAV behind.
    let tmp_wav = temp_sibling(wav);
    let tmp_mp3 = temp_sibling(mp3);
    if let Err(e) = File::create(&tmp_wav)
        .map_err(gk_audio::AudioError::Io)
        .and_then(|f| gk_audio::encode_wav_i16(BufWriter::new(f), &audio))
    {
        let _ = fs::remove_file(&tmp_wav);
        return Err((
            3,
            format!("UNKNOWN: cannot write {}: {}", wav.display(), e.plain()),
        ));
    }
    let bytes = match gk_audio::encode_mp3(&audio) {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::remove_file(&tmp_wav);
            return Err((
                3,
                format!("UNKNOWN: cannot write {}: {}", mp3.display(), e.plain()),
            ));
        }
    };
    if let Err(e) = fs::write(&tmp_mp3, bytes) {
        let _ = fs::remove_file(&tmp_wav);
        let _ = fs::remove_file(&tmp_mp3);
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write {}: {}",
                mp3.display(),
                gk_audio::plain_io(&e)
            ),
        ));
    }
    if let Err((target, e)) = install_audio_pair(&tmp_mp3, mp3, &tmp_wav, wav) {
        return Err((
            3,
            format!(
                "UNKNOWN: cannot write {}: {}",
                target.display(),
                gk_audio::plain_io(&e)
            ),
        ));
    }
    let grain_word = if grains == 1 { "grain" } else { "grains" };
    let summary = format!(
        "wrote {} and {} ({grains} {grain_word}, {} frames at {} Hz)",
        wav.display(),
        mp3.display(),
        audio.frames(),
        audio.sample_rate
    );
    Ok((wav.to_path_buf(), summary))
}

/// Put the staged MP3 and WAV in place, or neither. Existing targets are moved aside before
/// installing; if the second install fails (on Windows a target can be locked rather than
/// replaced atomically), the first is undone and both originals restored.
fn install_audio_pair(
    tmp_mp3: &Path,
    mp3: &Path,
    tmp_wav: &Path,
    wav: &Path,
) -> Result<(), (PathBuf, std::io::Error)> {
    install_pair(tmp_mp3, mp3, tmp_wav, wav, &mut |from, to| {
        fs::rename(from, to)
    })
}

fn install_pair<R>(
    tmp_a: &Path,
    target_a: &Path,
    tmp_b: &Path,
    target_b: &Path,
    rename: &mut R,
) -> Result<(), (PathBuf, std::io::Error)>
where
    R: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    let bkp_a = temp_sibling(target_a);
    let bkp_b = temp_sibling(target_b);
    let had_a = match backup_target(target_a, &bkp_a, rename) {
        Ok(x) => x,
        Err(e) => return Err((target_a.to_path_buf(), e)),
    };
    let had_b = match backup_target(target_b, &bkp_b, rename) {
        Ok(x) => x,
        Err(e) => {
            if had_a {
                let _ = fs::rename(&bkp_a, target_a);
            }
            return Err((target_b.to_path_buf(), e));
        }
    };
    if let Err(e) = rename(tmp_a, target_a) {
        restore_target(target_a, &bkp_a, had_a);
        restore_target(target_b, &bkp_b, had_b);
        let _ = fs::remove_file(tmp_a);
        let _ = fs::remove_file(tmp_b);
        return Err((target_a.to_path_buf(), e));
    }
    if let Err(e) = rename(tmp_b, target_b) {
        restore_target(target_a, &bkp_a, had_a);
        restore_target(target_b, &bkp_b, had_b);
        let _ = fs::remove_file(tmp_b);
        return Err((target_b.to_path_buf(), e));
    }
    if had_a {
        let _ = fs::remove_file(&bkp_a);
    }
    if had_b {
        let _ = fs::remove_file(&bkp_b);
    }
    Ok(())
}

/// Move an existing target to its backup name. A missing target is not an error.
fn backup_target<R>(target: &Path, backup: &Path, rename: &mut R) -> std::io::Result<bool>
where
    R: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    match rename(target, backup) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Undo an install: drop any fresh file at `target` and put the backup back if there was one.
fn restore_target(target: &Path, backup: &Path, existed: bool) {
    let _ = fs::remove_file(target);
    if existed {
        let _ = fs::rename(backup, target);
    }
}

fn ends_with_separator(path: &Path) -> bool {
    let s = path.as_os_str().to_string_lossy();
    s.chars().last().is_some_and(std::path::is_separator)
}

/// True when the path as written ends in `.` or `..` or has no file name (a folder spelling
/// such as `dumps/.`, `dumps/..`, `.` or `..`); trailing separators are handled separately so
/// they keep their own message.
fn names_a_folder(path: &Path) -> bool {
    let s = path.as_os_str().to_string_lossy();
    let last = s.rsplit(std::path::is_separator).next().unwrap_or("");
    last == "." || last == ".." || path.file_name().is_none()
}

/// A hidden staging name beside `target` for the all-or-nothing audio write.
fn temp_sibling(target: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(".{name}.gk-tmp-{}-{n}", std::process::id()))
}

#[cfg(windows)]
fn replace_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        fs::remove_file(target)?;
    }
    fs::rename(tmp, target)
}

#[cfg(not(windows))]
fn replace_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(tmp, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilde_expands_to_home() {
        let Some(home) = std::env::home_dir() else {
            return;
        };
        assert_eq!(
            expand_tilde("~/x.wav"),
            home.join("x.wav").to_string_lossy()
        );
        assert_eq!(expand_tilde("~"), home.to_string_lossy());
        assert_eq!(
            expand_tilde("~//x.wav"),
            home.join("x.wav").to_string_lossy()
        );
        assert_eq!(
            expand_tilde("~///x.wav"),
            home.join("x.wav").to_string_lossy()
        );
        assert_eq!(expand_tilde("~other/x"), "~other/x");
        assert_eq!(expand_tilde("/abs/x"), "/abs/x");
        assert_eq!(expand_tilde("a/~/b"), "a/~/b");
        assert_eq!(expand_tilde("Mr. Brightside"), "Mr. Brightside");
    }

    #[test]
    fn case_only_spelling_is_one_file_only_on_case_insensitive_targets() {
        let dir = temp_dir("case-fold");
        let lower = dir.join("out.mp3");
        let upper = dir.join("out.MP3");
        assert!(
            same_spelling(&lower, &upper, true),
            "Windows/macOS fold case"
        );
        assert!(
            !same_spelling(&lower, &upper, false),
            "Linux keeps out.mp3 and out.MP3 apart"
        );
        assert!(!same_spelling(&lower, &dir.join("other.MP3"), true));
        let sub = dir.join("sub").join("out.MP3");
        assert!(!same_spelling(&lower, &sub, true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_source_is_recognised_but_search_text_and_existing_paths_are_not() {
        for word in [
            "grid",
            "grid 2",
            "pat tresillo",
            "seed 7",
            "grid 2 | pat tresillo",
            "slice 200 | grid 2",
            "euclid 3 8",
        ] {
            assert!(script_as_source(word), "should be a script: {word:?}");
        }
        for word in [
            "",
            "Mr. Brightside",
            "artist - track",
            "pat benatar",
            "grid of thrones",
            "song.wav",
            "https://youtu.be/x",
        ] {
            assert!(!script_as_source(word), "should not be a script: {word:?}");
        }
        let dir = temp_dir("script-source");
        let path = dir.join("grid");
        fs::write(&path, b"").unwrap();
        assert!(
            !script_as_source(path.to_str().unwrap()),
            "an existing file named grid is a source path"
        );
        let gk = dir.join("myscript.gk");
        fs::write(&gk, b"grid 2\n").unwrap();
        assert!(
            script_as_source(gk.to_str().unwrap()),
            "an existing .gk file is a script"
        );
        fs::write(&path, b"grid 2\n").unwrap();
        assert!(
            script_as_source(path.to_str().unwrap()),
            "an existing text file containing a script is a script"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gk-install-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn same_second_takes_get_distinct_files() {
        let dir = temp_dir("take-names");
        let first = unique_take_path(&dir, "20261223-012149");
        assert_eq!(first, dir.join("rec-20261223-012149.wav"));
        fs::write(&first, b"first take").unwrap();
        let second = unique_take_path(&dir, "20261223-012149");
        assert_eq!(second, dir.join("rec-20261223-012149-2.wav"));
        fs::write(&second, b"second take").unwrap();
        let third = unique_take_path(&dir, "20261223-012149");
        assert_eq!(third, dir.join("rec-20261223-012149-3.wav"));
        assert_eq!(fs::read(&first).unwrap(), b"first take");
        assert_eq!(fs::read(&second).unwrap(), b"second take");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_occupied_take_name_is_skipped_even_as_a_folder_or_dangling_link() {
        let dir = temp_dir("take-names-occupied");
        let first = dir.join("rec-20261223-012149.wav");
        fs::create_dir(&first).unwrap();
        assert_eq!(
            unique_take_path(&dir, "20261223-012149"),
            dir.join("rec-20261223-012149-2.wav")
        );
        #[cfg(unix)]
        {
            let target = dir.join("outside.wav");
            std::os::unix::fs::symlink(&target, dir.join("rec-20261223-012149-2.wav")).unwrap();
            assert_eq!(
                unique_take_path(&dir, "20261223-012149"),
                dir.join("rec-20261223-012149-3.wav")
            );
            assert!(
                !target.exists(),
                "the dangling link's target must not be chosen"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("list dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".gk-tmp-"))
            .collect()
    }

    #[test]
    fn a_failed_second_install_restores_both_existing_targets() {
        let dir = temp_dir("rollback-both");
        let (a, b) = (dir.join("a.mp3"), dir.join("b.wav"));
        let (tmp_a, tmp_b) = (dir.join("tmp-a"), dir.join("tmp-b"));
        fs::write(&a, b"old-a").unwrap();
        fs::write(&b, b"old-b").unwrap();
        fs::write(&tmp_a, b"new-a").unwrap();
        fs::write(&tmp_b, b"new-b").unwrap();
        let mut rename = |from: &Path, to: &Path| {
            if from == tmp_b.as_path() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "locked",
                ));
            }
            fs::rename(from, to)
        };
        let (target, err) = install_pair(&tmp_a, &a, &tmp_b, &b, &mut rename).unwrap_err();
        assert_eq!(target, b);
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&a).unwrap(), b"old-a");
        assert_eq!(fs::read(&b).unwrap(), b"old-b");
        assert!(leftovers(&dir).is_empty(), "no temp files left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_backup_restores_the_first_target() {
        let dir = temp_dir("rollback-backup");
        let (a, b) = (dir.join("a.mp3"), dir.join("b.wav"));
        let (tmp_a, tmp_b) = (dir.join("tmp-a"), dir.join("tmp-b"));
        fs::write(&a, b"old-a").unwrap();
        fs::write(&b, b"old-b").unwrap();
        fs::write(&tmp_a, b"new-a").unwrap();
        fs::write(&tmp_b, b"new-b").unwrap();
        let mut rename = |from: &Path, to: &Path| {
            if from == b.as_path() && to != b.as_path() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "locked",
                ));
            }
            fs::rename(from, to)
        };
        let (target, _) = install_pair(&tmp_a, &a, &tmp_b, &b, &mut rename).unwrap_err();
        assert_eq!(target, b);
        assert_eq!(fs::read(&a).unwrap(), b"old-a");
        assert_eq!(fs::read(&b).unwrap(), b"old-b");
        assert_eq!(fs::read(&tmp_a).unwrap(), b"new-a");
        assert_eq!(fs::read(&tmp_b).unwrap(), b"new-b");
        assert!(leftovers(&dir).is_empty(), "no temp files left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_second_install_leaves_an_absent_target_absent() {
        let dir = temp_dir("rollback-absent");
        let (a, b) = (dir.join("a.mp3"), dir.join("b.wav"));
        let (tmp_a, tmp_b) = (dir.join("tmp-a"), dir.join("tmp-b"));
        fs::write(&a, b"old-a").unwrap();
        fs::write(&tmp_a, b"new-a").unwrap();
        fs::write(&tmp_b, b"new-b").unwrap();
        let mut rename = |from: &Path, to: &Path| {
            if from == tmp_b.as_path() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "locked",
                ));
            }
            fs::rename(from, to)
        };
        let (target, _) = install_pair(&tmp_a, &a, &tmp_b, &b, &mut rename).unwrap_err();
        assert_eq!(target, b);
        assert_eq!(fs::read(&a).unwrap(), b"old-a");
        assert!(!b.exists());
        assert!(leftovers(&dir).is_empty(), "no temp files left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_successful_install_replaces_both_and_cleans_backups() {
        let dir = temp_dir("pair-ok");
        let (a, b) = (dir.join("a.mp3"), dir.join("b.wav"));
        let (tmp_a, tmp_b) = (dir.join("tmp-a"), dir.join("tmp-b"));
        fs::write(&a, b"old-a").unwrap();
        fs::write(&tmp_a, b"new-a").unwrap();
        fs::write(&tmp_b, b"new-b").unwrap();
        install_audio_pair(&tmp_a, &a, &tmp_b, &b).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"new-a");
        assert_eq!(fs::read(&b).unwrap(), b"new-b");
        assert!(leftovers(&dir).is_empty(), "no temp files left");
        let _ = fs::remove_dir_all(&dir);
    }
}
