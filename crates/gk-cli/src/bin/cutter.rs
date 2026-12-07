//! `grainneukeln-cutter SOURCE [DEST_DIR]`: the Python `sample_cut_tool.py` interactive session (`run()`).
//!
//! Reads one command per line from stdin, like Python `input(">>>")`. `cut`, `cut -a`, `autocut` and
//! `autocut N` go through `gk_cutter::handle_audio_line`; the state commands go through
//! `CutterState::handle_line`. `q` quits. Commands not ported yet print `UNSUPPORTED` on stderr, so they
//! are never silently dropped. The session starts like Python `__init__` and `load`: step from the beat
//! list (`calculate_step`), length = beat interval (or the step when there is no beat interval).
//!
//! The batch form (positional `amc` words) is `grainneukeln-cli ... amc`, not this binary.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use gk_cli::beats::beats_ms;
use gk_cutter::{audio_ms, handle_audio_line, CutterState, Picks};

/// Python commands the session does not run yet (docs/parity-matrix.md, Seam 9 and Seam 6 rows).
const UNPORTED: &[&str] = &["p", "load", "plot", "am", "amc", "aminf", "amchelp"];

/// Python `random.choice` is unseeded; a small xorshift seeded from the clock picks the `autocut N` index.
/// Only membership in the beat list is checkable against Python, so any uniform index is faithful.
struct Rng(u64);

impl Rng {
    fn from_clock() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Rng(nanos | 1)
    }

    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.len() > 3 {
        eprintln!("usage: grainneukeln-cutter SOURCE [DEST_DIR]");
        return ExitCode::from(2);
    }
    let source = &args[1];
    let dest = args.get(2).map(String::as_str).unwrap_or("samples");
    if !Path::new(source).is_file() {
        eprintln!("File doesn't exist: {source}");
        return ExitCode::from(2);
    }
    let audio = match gk_audio::read_source(Path::new(source)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("UNKNOWN: cannot decode {source}: {e:?}");
            return ExitCode::from(3);
        }
    };

    let beats = beats_ms(&audio);
    let step = gk_grains::calculate_step(&beats);
    let beat = gk_grains::beat_interval(&beats);
    let length = if beat > 0 { beat } else { step } as f64;
    let mut state = CutterState::new(audio_ms(&audio), step, length);
    state.file_path = source.clone();

    // Python `__init__` ends with `show_help("")`.
    print!("{}", state.handle_line("help"));
    let mut rng = Rng::from_clock();
    let mut chooser = |n: usize| rng.next(n);
    let mut picks = Picks {
        beats: &beats,
        pick: &mut chooser,
    };
    let dest = Path::new(dest);

    let stdin = io::stdin();
    let mut out = io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("UNKNOWN: stdin: {e}");
                return ExitCode::from(3);
            }
        };
        let first = line.split(' ').next().unwrap_or("");
        if first == "q" {
            break;
        }
        // Python takes the first word; the f/r words (`f`, `ff`, `rr`) are handled by the state.
        let key = if (first.starts_with('f') && first.ends_with('f'))
            || (first.starts_with('r') && first.ends_with('r'))
        {
            &first[..1]
        } else {
            first
        };
        if UNPORTED.contains(&key) {
            eprintln!("UNSUPPORTED: `{key}` is not ported yet (docs/parity-matrix.md)");
            continue;
        }
        let text = match handle_audio_line(&state, &audio, &mut picks, dest, &line) {
            Some(Ok(text)) => text,
            Some(Err(e)) => {
                eprintln!("UNKNOWN: {e:?}");
                continue;
            }
            None => state.handle_line(&line),
        };
        if !text.is_empty() {
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }
    ExitCode::SUCCESS
}
