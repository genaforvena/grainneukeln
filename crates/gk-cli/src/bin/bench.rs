//! Perf bench for the Rust automixers: the shape of `scripts/bench.py` output (parity row 186).
//!
//! Each mode (rw, q, poly, lib) renders a canonical synthetic source through the real `gk`
//! binary (same directory as this one), `--seed 0`, and reports the median wall-clock time and the output
//! length. The shape is checked against `tests/reference/bench_shape_golden.json`; the timings are not.
//!
//! Not ported: the cProfile table. The `(prof: ...)` field prints `none`, and no `.prof` files are written.
//!
//! Usage:
//!   cargo run -p gk-cli --bin bench                # short source (3.2 s), 3 runs per mode
//!   cargo run -p gk-cli --bin bench -- --long      # 30 s source
//!   cargo run -p gk-cli --bin bench -- --runs 1 --mode rw

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const MODES: [&str; 4] = ["rw", "q", "poly", "lib"];
const RATE: u32 = 44_100;

struct Args {
    long: bool,
    runs: usize,
    mode: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        long: false,
        runs: 3,
        mode: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--long" => args.long = true,
            "--runs" => {
                let v = it.next().ok_or("--runs needs a number")?;
                args.runs = v
                    .parse()
                    .map_err(|_| format!("--runs: not a number: {v}"))?;
            }
            "--mode" => args.mode = Some(it.next().ok_or("--mode needs a name")?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if args.runs == 0 {
        return Err("--runs must be at least 1".to_string());
    }
    Ok(args)
}

/// A 16-bit mono WAV of clicks every 400 ms: a stand-in for the canonical source (shape only is compared).
fn write_source(path: &Path, duration_ms: u64) -> std::io::Result<()> {
    let n = (duration_ms * RATE as u64 / 1000) as usize;
    let period = (0.4 * RATE as f64) as usize;
    let mut data = Vec::with_capacity(n * 2);
    for i in 0..n {
        let phase = i % period;
        let v = if phase < 200 {
            0.6 * (2.0 * std::f64::consts::PI * 180.0 * phase as f64 / RATE as f64).sin()
        } else {
            0.0
        };
        data.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out)
}

/// One render. Returns (seconds, output milliseconds), read from the CLI's `wrote ... (N frames at R Hz` line.
fn run_once(cli: &Path, source: &Path, dest: &Path, mode: &str) -> Result<(f64, u64), String> {
    let start = Instant::now();
    let out = Command::new(cli)
        .arg("--seed")
        .arg("0")
        .arg(source)
        .arg(dest)
        .arg("amc")
        .arg("m")
        .arg(mode)
        .output()
        .map_err(|e| format!("could not start {}: {e}", cli.display()))?;
    let secs = start.elapsed().as_secs_f64();
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        return Err(format!(
            "{mode}: gk exited {:?}\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let line = stdout
        .lines()
        .find(|l| l.starts_with("wrote ") && l.contains(" frames at "))
        .ok_or_else(|| format!("{mode}: no `wrote ... frames at` line in:\n{stdout}"))?;
    let frames: u64 = line
        .split("(")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{mode}: no frame count in: {line}"))?;
    let rate: u64 = line
        .split(" frames at ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{mode}: no rate in: {line}"))?;
    Ok((secs, frames * 1000 / rate))
}

/// Python `statistics.median`: the mean of the two middle values for an even count.
fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).expect("no NaN timings"));
    let n = xs.len();
    if n % 2 == 1 {
        xs[n / 2]
    } else {
        (xs[n / 2 - 1] + xs[n / 2]) / 2.0
    }
}

fn main() -> std::process::ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("bench: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let modes: Vec<&str> = match &args.mode {
        Some(m) => {
            if !MODES.contains(&m.as_str()) {
                println!("unknown mode: {m}");
                return std::process::ExitCode::from(1);
            }
            MODES.iter().copied().filter(|x| x == m).collect()
        }
        None => MODES.to_vec(),
    };
    // The bench renders through this same program (`gk`, the sibling binary built by the same cargo run).
    let cli = std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent()
                .map(|d| d.join(format!("gk{}", std::env::consts::EXE_SUFFIX)))
        })
        .unwrap_or_else(|| PathBuf::from("gk"));
    let work = std::env::temp_dir().join(format!("gk-bench-{}", std::process::id()));
    let source_ms: u64 = if args.long { 30_000 } else { 3_200 };
    let source = work.join("canon.wav");
    if let Err(e) = std::fs::create_dir_all(&work).and_then(|_| write_source(&source, source_ms)) {
        eprintln!("bench: could not write the source: {e}");
        return std::process::ExitCode::from(1);
    }

    println!(
        "\n=== bench ({} source = {source_ms}ms, {} run(s)/mode, seed=0) ===\n",
        if args.long { "long" } else { "short" },
        args.runs
    );
    let mut rows: Vec<(&str, f64, u64)> = Vec::new();
    for mode in &modes {
        let dest = work.join(format!("out-{mode}"));
        if let Err(e) = std::fs::create_dir_all(&dest) {
            eprintln!("bench: {e}");
            return std::process::ExitCode::from(1);
        }
        let mut times = Vec::with_capacity(args.runs);
        let mut out_ms = 0;
        for _ in 0..args.runs {
            match run_once(&cli, &source, &dest, mode) {
                Ok((secs, ms)) => {
                    times.push(secs);
                    out_ms = ms;
                }
                Err(e) => {
                    eprintln!("bench: {e}");
                    let _ = std::fs::remove_dir_all(&work);
                    return std::process::ExitCode::from(1);
                }
            }
        }
        let med = median(times);
        rows.push((mode, med, out_ms));
        println!("--- {mode}: median {med:.3}s  ->  {out_ms}ms output  (prof: none) ---");
        println!();
    }
    let _ = std::fs::remove_dir_all(&work);

    println!("=== summary ===");
    println!("{:6}  {:>8}  {:>9}", "mode", "median", "output");
    for (mode, med, out_ms) in rows {
        println!("{mode:6}  {med:7.3}s  {out_ms:6}ms");
    }
    std::process::ExitCode::SUCCESS
}
