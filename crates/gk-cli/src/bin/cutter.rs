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

use gk_audio::Audio;
use gk_cli::beats::beats_ms;
use gk_cutter::{audio_ms, handle_audio_line, CutterState, Num, Picks};

/// Python commands the session does not run yet (docs/parity-matrix.md, Seam 9 and Seam 6 rows).
const UNPORTED: &[&str] = &["p", "plot", "am", "amc"];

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

/// What `load` sets up for one source (Python `_load_audio`): the audio, its beat list, and a fresh state
/// with position 0, the step and the length from the beats.
struct Loaded {
    audio: Audio,
    beats: Vec<i64>,
    state: CutterState,
}

/// Python `_load_audio`: decode, then the beats, step and length. `verbose` survives a load; wav export
/// is turned off, as Python does.
fn load_source(path: &str, verbose: bool) -> Result<Loaded, String> {
    let audio = gk_audio::read_source(Path::new(path))
        .map_err(|e| format!("cannot decode {path}: {e:?}"))?;
    let beats = beats_ms(&audio);
    let step = gk_grains::calculate_step(&beats);
    let beat = gk_grains::beat_interval(&beats);
    // Python `_load_audio`: `sample_length = beat if beat > 0 else step`, an int from the beat grid.
    let length = Num::Int(if beat > 0 { beat } else { step });
    let mut state = CutterState::new(audio_ms(&audio), step, length);
    state.file_path = path.to_string();
    state.verbose = verbose;
    Ok(Loaded {
        audio,
        beats,
        state,
    })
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
    let mut loaded = match load_source(source, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("UNKNOWN: {e}");
            return ExitCode::from(3);
        }
    };
    let dest = Path::new(dest);
    let mut rng = Rng::from_clock();
    // Python `__init__` ends with `show_help("")`.
    print!("{}", loaded.state.handle_line("help"));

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
        if key == "amchelp" {
            print!("{}", gk_cutter::AMC_HELP_TEXT);
            continue;
        }
        if key == "aminf" {
            // Python `flip_self_feed`: toggle `_self_feed` and print the new value.
            loaded.state.self_feed = !loaded.state.self_feed;
            println!(
                "Self feed: {}",
                if loaded.state.self_feed {
                    "True"
                } else {
                    "False"
                }
            );
            continue;
        }
        if key == "load" {
            let path = line.split(' ').nth(1).unwrap_or("");
            if !Path::new(path).is_file() {
                println!("File doesn't exist");
            } else {
                let verbose = loaded.state.verbose;
                match load_source(path, verbose) {
                    Ok(next) => {
                        // `load` keeps `_self_feed`: Python sets it only in `__init__`.
                        let self_feed = loaded.state.self_feed;
                        loaded = next;
                        loaded.state.self_feed = self_feed;
                        println!("Loaded file: {path}");
                        print!("{}", loaded.state.handle_line("help"));
                        println!("File loaded from {path}");
                    }
                    Err(e) => eprintln!("UNKNOWN: {e}"),
                }
            }
            let _ = out.flush();
            continue;
        }
        if UNPORTED.contains(&key) {
            eprintln!("UNSUPPORTED: `{key}` is not ported yet (docs/parity-matrix.md)");
            continue;
        }
        let mut chooser = |n: usize| rng.next(n);
        let mut picks = Picks {
            beats: &loaded.beats,
            pick: &mut chooser,
        };
        let text = match handle_audio_line(&loaded.state, &loaded.audio, &mut picks, dest, &line) {
            Some(Ok(text)) => text,
            Some(Err(e)) => {
                eprintln!("UNKNOWN: {e:?}");
                continue;
            }
            None => loaded.state.handle_line(&line),
        };
        if !text.is_empty() {
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }
    ExitCode::SUCCESS
}
