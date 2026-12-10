//! `gk cut SOURCE [DEST_DIR]`: the Python `sample_cut_tool.py` interactive session (`run()`).
//!
//! Reads one command per line from stdin, like Python `input(">>>")`. `cut`, `cut -a`, `autocut` and
//! `autocut N` go through `gk_cutter::handle_audio_line`; the state commands go through
//! `CutterState::handle_line`; `p` plays the sample through the platform player (`play_sample`). `q` quits.
//! Commands not ported yet print `UNSUPPORTED` on stderr, so they
//! are never silently dropped. The session starts like Python `__init__` and `load`: step from the beat
//! list (`calculate_step`), length = beat interval (or the step when there is no beat interval).
//!
//! The batch form (positional `amc` words) is `gk SOURCE DEST amc`, not this subcommand.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::beats::beats_ms;
use gk_audio::{encode_wav_i16, Audio};
use gk_cutter::{audio_ms, cut_audio, handle_audio_line, CutterState, Num, Picks};
use gk_tui::player;

/// Python commands the session does not run yet (docs/parity-matrix.md, Seam 9 and Seam 6 rows).
const UNPORTED: &[&str] = &["plot", "am", "amc"];

/// Python `play_audio`: play `audio[begin : begin + length]` (ms) through the platform player the Outputs panel
/// uses (`gk_tui::player`, owner decision 2026-12-07: no audio library in the binary). The slice goes to a temp
/// WAV that is removed once the player exits. Returns the text to print (the status line when no player is found).
fn play_sample(state: &CutterState, audio: &Audio) -> String {
    let sample = cut_audio(audio, state.begin, state.length);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "grainneukeln-play-{}-{nanos}.wav",
        std::process::id()
    ));
    let written = std::fs::File::create(&path)
        .map_err(|e| e.to_string())
        .and_then(|f| encode_wav_i16(f, &sample).map_err(|e| format!("{e:?}")));
    if let Err(e) = written {
        return format!("Could not write the sample: {e}\n");
    }
    let Some(backend) = player::detect(player::on_path) else {
        let _ = std::fs::remove_file(&path);
        return "No player found: install ffplay, or use afplay, paplay or aplay.\n".to_string();
    };
    let Some(args) = player::argv(backend, &path, 0.0) else {
        let _ = std::fs::remove_file(&path);
        return String::new();
    };
    match player::spawn(backend.program(), &args) {
        Ok(Some(mut child)) => {
            // Detached: the player runs while the session goes on; the temp file goes when it exits.
            std::thread::spawn(move || {
                let _ = child.wait();
                let _ = std::fs::remove_file(&path);
            });
            String::new()
        }
        _ => {
            let _ = std::fs::remove_file(&path);
            format!("Could not start {}.\n", backend.program())
        }
    }
}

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
        .map_err(|e| format!("cannot decode {path}: {}", e.plain()))?;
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

/// `gk cut SOURCE [DEST_DIR]`: `args` are the words after `cut`.
pub fn run(args: &[String]) -> ExitCode {
    if matches!(args.first().map(String::as_str), Some("-h" | "--help")) {
        println!("usage: gk cut SOURCE [DEST_DIR]\n\nInteractive cutter session on SOURCE (type help in the session). DEST_DIR defaults to samples.");
        return ExitCode::SUCCESS;
    }
    if args.is_empty() || args.len() > 2 {
        eprintln!("usage: gk cut SOURCE [DEST_DIR]");
        return ExitCode::from(2);
    }
    let source = &args[0];
    let dest = args.get(1).map(String::as_str).unwrap_or("samples");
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
    {
        use std::io::IsTerminal;
        if !io::stdin().is_terminal() {
            eprintln!(
                "gk cut reads commands from stdin; type cut then q, or use gk SRC DIR amc ..."
            );
        }
    }
    print!("{}", loaded.state.handle_line("help"));

    let stdin = io::stdin();
    let mut out = io::stdout();
    // A failed save makes the session exit non-zero, so a script can tell it did not work.
    let mut save_failed = false;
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
        if key == "p" {
            // Python `play_audio`: the status line only shows when no player is found.
            print!("{}", play_sample(&loaded.state, &loaded.audio));
            let _ = out.flush();
            continue;
        }
        if UNPORTED.contains(&key) {
            if key == "amc" {
                eprintln!("UNSUPPORTED: amc is not available in cut; use gk SRC DIR amc ... from the shell");
            } else {
                eprintln!("UNSUPPORTED: `{key}` is not available in cut");
            }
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
                // Say which path is wrong: "Io(Os { .. })" does not tell a person that the directory is missing.
                if dest.is_dir() {
                    eprintln!("UNKNOWN: cannot save to {}: {}", dest.display(), e.plain());
                } else {
                    eprintln!(
                        "UNKNOWN: cannot save to {}: no such directory (create it, then cut again)",
                        dest.display()
                    );
                }
                save_failed = true;
                continue;
            }
            None => loaded.state.handle_line(&line),
        };
        if !text.is_empty() {
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }
    if save_failed {
        return ExitCode::from(3);
    }
    ExitCode::SUCCESS
}
