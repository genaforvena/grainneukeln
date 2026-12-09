//! Seam 4 structure oracle (`tests/reference/TOLERANCES.md`, "Seam 4 — rolling windows").
//!
//! Compares `gk_grains` against `tests/reference/seam4_golden.json` (Python `rolling_window`,
//! `calculate_step` and the `rw` grain loop). Every metric is an exact integer, per fixture x divider:
//! window_count, window_size, step_ms, grains_per_window, grain_count (no target cut).
//!
//! Verdicts per metric: GREEN, RED (definite mismatch), UNKNOWN (missing/malformed golden, or a
//! fixture or divider present on one side only). Exit: 0 all GREEN, 2 any RED, 3 otherwise UNKNOWN.
//!
//! Usage: oracle-structure [seam4_golden.json]

use std::path::PathBuf;
use std::process::ExitCode;

use gk_grains::{calculate_step, grains_per_window, plan_rw, rolling_windows};

#[derive(PartialEq, Clone, Copy)]
enum Verdict {
    Green,
    Red,
    Unknown,
}

fn default_golden() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../seam4_golden.json")
}

fn main() -> ExitCode {
    let path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(default_golden);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!("UNKNOWN S4 golden {}: {e}", path.display());
            return ExitCode::from(3);
        }
    };
    let json: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            println!("UNKNOWN S4 golden malformed: {e}");
            return ExitCode::from(3);
        }
    };
    let sample_length = match json["sample_length_ms"].as_i64() {
        Some(v) => v,
        None => {
            println!("UNKNOWN S4 golden has no sample_length_ms");
            return ExitCode::from(3);
        }
    };
    let cases = match json["cases"].as_array() {
        Some(c) if !c.is_empty() => c,
        _ => {
            println!("UNKNOWN S4 golden has no cases");
            return ExitCode::from(3);
        }
    };
    let grids = match load_grids(&path) {
        Ok(g) => g,
        Err(e) => {
            println!("UNKNOWN S4 grids: {e}");
            return ExitCode::from(3);
        }
    };

    let mut tally = [0usize; 3];
    let mut worst = Verdict::Green;
    for c in cases {
        let name = c["fixture"].as_str().unwrap_or("?");
        let divider = match c["divider"].as_u64() {
            Some(d) if d > 0 => d as usize,
            _ => {
                note(
                    &mut tally,
                    &mut worst,
                    Verdict::Unknown,
                    format!("S4 {name}: bad divider"),
                );
                continue;
            }
        };
        let grid = match grids.iter().find(|(n, _)| n == name) {
            Some((_, g)) => g,
            None => {
                note(
                    &mut tally,
                    &mut worst,
                    Verdict::Unknown,
                    format!("S4 {name}: no grid in golden"),
                );
                continue;
            }
        };
        let windows = rolling_windows(grid, divider);
        let step = calculate_step(grid);
        let gpw = grains_per_window(step, sample_length);
        let plan = plan_rw(grid, divider, sample_length as f64, 0, None);
        let rust = [
            ("window_count", windows.len() as i64),
            ("window_size", windows.first().map_or(0, |w| w.len()) as i64),
            ("step_ms", step),
            ("grains_per_window", gpw as i64),
            ("grain_count", plan.grains.len() as i64),
        ];
        for (metric, value) in rust {
            let want = c[metric].as_i64();
            match want {
                Some(w) if w == value => {
                    note(&mut tally, &mut worst, Verdict::Green, String::new())
                }
                Some(w) => note(
                    &mut tally,
                    &mut worst,
                    Verdict::Red,
                    format!("S4 {name} divider {divider} {metric}: rust {value}, python {w}"),
                ),
                None => note(
                    &mut tally,
                    &mut worst,
                    Verdict::Unknown,
                    format!("S4 {name} divider {divider} {metric}: golden value missing"),
                ),
            }
        }
    }
    println!(
        "S4 summary: {} GREEN, {} RED, {} UNKNOWN over {} cases x 5 metrics",
        tally[0],
        tally[1],
        tally[2],
        cases.len()
    );
    match worst {
        Verdict::Green => {
            println!("GREEN S4 structure: all metrics exact");
            ExitCode::SUCCESS
        }
        Verdict::Red => ExitCode::from(2),
        Verdict::Unknown => ExitCode::from(3),
    }
}

/// Records one metric verdict. A RED or UNKNOWN message is printed at once.
fn note(tally: &mut [usize; 3], worst: &mut Verdict, v: Verdict, msg: String) {
    let idx = match v {
        Verdict::Green => 0,
        Verdict::Red => 1,
        Verdict::Unknown => 2,
    };
    tally[idx] += 1;
    if !msg.is_empty() {
        println!(
            "{} {msg}",
            if v == Verdict::Red { "RED" } else { "UNKNOWN" }
        );
    }
    let rank = |x: Verdict| match x {
        Verdict::Green => 0,
        Verdict::Unknown => 1,
        Verdict::Red => 2,
    };
    if rank(v) > rank(*worst) {
        *worst = v;
    }
}

/// The per-fixture grid (`beat_grid_floor_ms`) from the same golden file.
fn load_grids(path: &PathBuf) -> Result<Vec<(String, Vec<i64>)>, String> {
    // The seam 4 golden stores no grids: they are the `beat_grid_floor_ms` of the hallucination
    // golden, read from `hallucination/hallucination_golden.json` next to it.
    let base = path.parent().ok_or("golden has no parent directory")?;
    let hall = base.join("hallucination").join("hallucination_golden.json");
    let text = std::fs::read_to_string(&hall).map_err(|e| format!("{}: {e}", hall.display()))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let fixtures = v["fixtures"].as_array().ok_or("no fixtures array")?;
    fixtures
        .iter()
        .map(|f| {
            let name = f["name"]
                .as_str()
                .ok_or("fixture without name")?
                .to_string();
            let grid = f["beat_grid_floor_ms"]
                .as_array()
                .ok_or("fixture without beat_grid_floor_ms")?
                .iter()
                .map(|x| x.as_i64().ok_or("non-integer grid entry"))
                .collect::<Result<Vec<i64>, _>>()?;
            Ok((name, grid))
        })
        .collect()
}
