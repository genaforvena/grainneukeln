//! `grainneukeln-cli SOURCE DEST_DIR amc [--seed N]`: the M1 single-line binary.
//!
//! M1 pipeline: decode (seam 1) -> onset envelope and beat track (seam 2) -> beat grid with the
//! 500 ms floor (seam 3) -> rw grain plan (seam 4) -> nobpf output mix (seam 5) -> 16-bit WAV.
//! Parameters follow `tests/reference/make_m1_reference.py`: sample length 120 ms, window
//! divider 4, no target cut. Speed and band-pass are not applied in M1 (band-pass off, speed 1).

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use gk_audio::Audio;

/// M1 grain length in milliseconds (`sample_length=120` in the M1 reference).
pub const M1_SAMPLE_LENGTH_MS: i64 = 120;
/// M1 window divider (`window_divider=4` in the M1 reference).
pub const M1_WINDOW_DIVIDER: usize = 4;
/// librosa `beat_track` tightness default, as used by the Python reference.
pub const M1_TIGHTNESS: f64 = 100.0;

/// Command-line arguments, same positional grammar as main.py.
#[derive(Parser, Debug, PartialEq)]
#[command(
    name = "grainneukeln-cli",
    about = "Render one source file to one WAV (M1)"
)]
pub struct Cli {
    /// Source audio file (WAV for now; mp3/ogg/flac decode via gk-audio).
    pub source: PathBuf,
    /// Directory where the rendered WAV is written.
    pub dest_dir: PathBuf,
    /// Command string. M1 accepts `amc` and `amc m rw` (see `parse_amc_line`).
    pub commands: String,
    /// Seed for the random generator (default: taken from the clock).
    #[arg(long)]
    pub seed: Option<u64>,
    /// Debug: write the grain log (`window start_ms length_ms`, one line per grain) to PATH.
    #[arg(long)]
    pub dump_grains: Option<PathBuf>,
}

/// Parse the amc command line for M1. Accepted: `amc` alone, `amc m rw` (the M1 mixer, stated
/// explicitly), and the `seed <n>` token (alone or after `m rw`), which sets the seed the same as
/// `--seed`. Every other amc token (`l`, `s`, `m q`, `c`, ...) is outside M1 and is rejected by
/// name, so the parity-matrix row that is still `todo` is visible in the error.
/// Returns the seed from the `seed <n>` token, if one was given.
pub fn parse_amc_line(line: &str) -> Result<Option<u64>, String> {
    let mut tokens = line.split_whitespace();
    match tokens.next() {
        Some("amc") => {}
        _ => {
            return Err(format!(
                "command string {line:?} does not start with \"amc\""
            ))
        }
    }
    let rest: Vec<&str> = tokens.collect();
    let seed_tokens: &[&str] = match rest.as_slice() {
        ["m", "rw", tail @ ..] => tail,
        other => other,
    };
    match seed_tokens {
        [] => Ok(None),
        ["seed", n] => n
            .parse::<u64>()
            .map(Some)
            .map_err(|_| format!("amc token seed takes a whole number, got {n:?}")),
        [key, ..] => Err(format!(
            "amc token {key:?} is not in M1 scope (M1 accepts \"amc\", \"amc m rw\" and \"seed <n>\"; see docs/parity-matrix.md)"
        )),
    }
}

/// Reject arguments outside the M1 scope, and resolve the seed: the `seed <n>` token and `--seed`
/// must agree when both are given. Returns the seed the amc line asked for, if any.
pub fn check_m1_scope(cli: &Cli) -> Result<Option<u64>, String> {
    let token = parse_amc_line(&cli.commands)?;
    match (token, cli.seed) {
        (Some(t), Some(f)) if t != f => Err(format!(
            "seed {t} in the amc line conflicts with --seed {f}; give one of them"
        )),
        (t, _) => Ok(t),
    }
}

/// What the M1 pipeline decided on the way to the render, for evidence and debugging.
#[derive(Debug, Clone, PartialEq)]
pub struct M1Trace {
    /// Tempo estimate from `beat_track` (BPM).
    pub tempo_bpm: f64,
    /// Beat times in ms, as used for the grid.
    pub beats_ms: Vec<i64>,
    /// Grid boundaries in ms after the 500 ms floor.
    pub grid_ms: Vec<i64>,
    /// Grain plan (window index, start, length).
    pub plan: gk_grains::Plan,
}

/// Run the M1 pipeline on decoded audio and return the rendered audio.
pub fn render_m1(source: &Audio, seed: u64) -> Audio {
    render_m1_traced(source, seed).0
}

/// Run the M1 pipeline and also return its trace (tempo, beats, grid, grain plan).
pub fn render_m1_traced(source: &Audio, seed: u64) -> (Audio, M1Trace) {
    let mono = gk_onset::mono(&source.samples, source.channels);
    let env = gk_onset::beat_onset_envelope(&mono, source.sample_rate);
    let (tempo, frames) = gk_onset::beat_track(&env, source.sample_rate, M1_TIGHTNESS, true);
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, source.sample_rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    // Duration in ms as the Python reference: int(round(len * 1000 / SR)).
    let duration_ms =
        (mono.len() as f64 * 1000.0 / f64::from(source.sample_rate)).round_ties_even();
    let grid = gk_grid::grid_ms(&beats_ms, duration_ms);
    let plan = gk_grains::plan_rw(&grid, M1_WINDOW_DIVIDER, M1_SAMPLE_LENGTH_MS, seed, None);
    let rendered = gk_mix::render_rw_nobpf(source, &plan);
    let trace = M1Trace {
        tempo_bpm: tempo,
        beats_ms,
        grid_ms: grid,
        plan,
    };
    (rendered, trace)
}

/// Grain log text: one line per grain, `window start_ms length_ms`.
pub fn grain_log(plan: &gk_grains::Plan) -> String {
    plan.grains
        .iter()
        .map(|g| format!("{} {} {}\n", g.window, g.start_ms, g.length_ms))
        .collect()
}

/// Output path for a source: `DEST_DIR/<source stem>_rw.wav`.
pub fn output_path(dest_dir: &Path, source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    dest_dir.join(format!("{stem}_rw.wav"))
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let token_seed = match check_m1_scope(&cli) {
        Ok(t) => t,
        Err(msg) => {
            eprintln!("UNSUPPORTED: {msg}");
            return ExitCode::from(2);
        }
    };
    let source = match gk_audio::read_wav(&cli.source) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("UNKNOWN: cannot decode {}: {e:?}", cli.source.display());
            return ExitCode::from(3);
        }
    };
    let seed = cli.seed.or(token_seed).unwrap_or_else(clock_seed);
    let (rendered, trace) = render_m1_traced(&source, seed);
    if let Some(path) = &cli.dump_grains {
        if let Err(e) = fs::write(path, grain_log(&trace.plan)) {
            eprintln!("UNKNOWN: cannot write grain log {}: {e}", path.display());
            return ExitCode::from(3);
        }
    }
    println!(
        "beats {} tempo_bpm {:.2} grains {} grid_segments {}",
        trace.beats_ms.len(),
        trace.tempo_bpm,
        trace.plan.grains.len(),
        trace.grid_ms.len().saturating_sub(1)
    );
    let out = output_path(&cli.dest_dir, &cli.source);
    let result = fs::create_dir_all(&cli.dest_dir)
        .and_then(|_| File::create(&out))
        .map_err(gk_audio::AudioError::Io)
        .and_then(|f| gk_audio::encode_wav_i16(BufWriter::new(f), &rendered));
    match result {
        Ok(()) => {
            println!(
                "wrote {} ({} frames at {} Hz, seed {seed})",
                out.display(),
                rendered.frames(),
                rendered.sample_rate
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("UNKNOWN: cannot write {}: {e:?}", out.display());
            ExitCode::from(3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_positional_grammar_and_seed() {
        let cli = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "amc", "--seed", "7"])
            .unwrap();
        assert_eq!(cli.source, PathBuf::from("in.wav"));
        assert_eq!(cli.dest_dir, PathBuf::from("out"));
        assert_eq!(cli.commands, "amc");
        assert_eq!(cli.seed, Some(7));
    }

    #[test]
    fn seed_is_optional() {
        let cli = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "amc"]).unwrap();
        assert_eq!(cli.seed, None);
    }

    #[test]
    fn missing_positional_is_rejected() {
        assert!(Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out"]).is_err());
    }

    #[test]
    fn non_amc_command_is_unsupported_in_m1() {
        let cli = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "xyz"]).unwrap();
        assert!(check_m1_scope(&cli).is_err());
        let amc = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "amc"]).unwrap();
        assert!(check_m1_scope(&amc).is_ok());
    }

    #[test]
    fn seed_token_sets_seed_and_must_agree_with_flag() {
        let tok = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "amc seed 5"]).unwrap();
        assert_eq!(check_m1_scope(&tok), Ok(Some(5)));
        let both = Cli::try_parse_from([
            "grainneukeln-cli",
            "in.wav",
            "out",
            "amc m rw seed 5",
            "--seed",
            "5",
        ])
        .unwrap();
        assert_eq!(check_m1_scope(&both), Ok(Some(5)));
        let clash = Cli::try_parse_from([
            "grainneukeln-cli",
            "in.wav",
            "out",
            "amc seed 5",
            "--seed",
            "6",
        ])
        .unwrap();
        assert!(check_m1_scope(&clash).unwrap_err().contains("conflicts"));
        assert!(parse_amc_line("amc seed x").is_err());
        assert!(parse_amc_line("amc seed").is_err());
    }

    #[test]
    fn amc_line_accepts_m1_tokens_only() {
        assert_eq!(parse_amc_line("amc"), Ok(None));
        assert_eq!(parse_amc_line("amc m rw"), Ok(None));
        assert_eq!(parse_amc_line("amc  m   rw "), Ok(None));
        // Out-of-M1 tokens are named in the error, not silently dropped.
        let q = parse_amc_line("amc m q").unwrap_err();
        assert!(q.contains("\"m\""), "{q}");
        assert!(parse_amc_line("amc l 250").is_err());
        assert!(parse_amc_line("amc m rw l 250").is_err());
        assert!(parse_amc_line("xyz").is_err());
    }

    #[test]
    fn output_path_uses_source_stem() {
        assert_eq!(
            output_path(Path::new("out"), Path::new("/x/track.wav")),
            PathBuf::from("out/track_rw.wav")
        );
    }

    #[test]
    fn render_m1_is_deterministic_for_a_seed_and_never_empty_on_noise() {
        // Deterministic pseudo-noise: the rhythm hallucinator must still produce a grid (floor).
        let mut s = 12345u64;
        let samples: Vec<f32> = (0..44100 * 2)
            .map(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
            })
            .collect();
        let src = Audio {
            samples,
            channels: 1,
            sample_rate: 44100,
        };
        let a = render_m1(&src, 0);
        let b = render_m1(&src, 0);
        assert_eq!(a, b);
        assert!(a.frames() > 0);
        assert_eq!(a.channels, 1);
        assert_eq!(a.sample_rate, 44100);
    }
}
