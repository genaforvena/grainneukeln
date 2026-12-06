//! `grainneukeln-cli SOURCE DEST_DIR amc [--seed N]`: the M1 single-line binary.
//!
//! M1 pipeline: decode (seam 1, done) -> onset/tempo/beats (seam 2, todo) -> grid (seam 3, todo)
//! -> grains (seam 4, todo) -> nobpf mixer (seam 5, todo) -> WAV out. Until seam 2 lands this
//! binary decodes SOURCE and exits with an explicit UNKNOWN status. It never writes a fake render.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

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
    /// Command string. M1 accepts only `amc`.
    pub commands: String,
    /// Seed for the random generator (default: unseeded).
    #[arg(long)]
    pub seed: Option<u64>,
}

/// Outcome of a run, separated from I/O so it can be tested.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The arguments are outside the M1 scope.
    Unsupported(String),
    /// The source decoded; the named stage is not implemented yet.
    StageMissing {
        frames: usize,
        sample_rate: u32,
        stage: &'static str,
    },
}

/// Decide the M1 outcome for parsed arguments and a decoded source.
pub fn run_m1(cli: &Cli, frames: usize, sample_rate: u32) -> Outcome {
    if cli.commands != "amc" {
        return Outcome::Unsupported(format!(
            "command string {:?} is not in M1 scope (only \"amc\")",
            cli.commands
        ));
    }
    Outcome::StageMissing {
        frames,
        sample_rate,
        stage: "onset envelope and tempo (seam 2)",
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let audio = match gk_audio::read_wav(&cli.source) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("UNKNOWN: cannot decode {}: {e:?}", cli.source.display());
            return ExitCode::from(3);
        }
    };
    match run_m1(&cli, audio.frames(), audio.sample_rate) {
        Outcome::Unsupported(msg) => {
            eprintln!("UNSUPPORTED: {msg}");
            ExitCode::from(2)
        }
        Outcome::StageMissing {
            frames,
            sample_rate,
            stage,
        } => {
            eprintln!(
                "UNKNOWN: decoded {frames} frames at {sample_rate} Hz; stage not implemented: {stage}"
            );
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
        assert!(matches!(run_m1(&cli, 10, 44100), Outcome::Unsupported(_)));
    }

    #[test]
    fn amc_reports_the_missing_onset_stage_not_a_fake_render() {
        let cli = Cli::try_parse_from(["grainneukeln-cli", "in.wav", "out", "amc"]).unwrap();
        assert_eq!(
            run_m1(&cli, 100, 44100),
            Outcome::StageMissing {
                frames: 100,
                sample_rate: 44100,
                stage: "onset envelope and tempo (seam 2)"
            }
        );
    }
}
