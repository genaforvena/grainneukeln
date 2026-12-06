//! Rhythm-hallucination oracle (`tests/reference/TOLERANCES.md`, "Rhythm hallucination").
//!
//! Gates, all read from the TSV written by `crates/gk-onset/tests/hallucination_dump.rs` (columns:
//! name, tempo, beat_count, beat_times_s, floor_ms) and the librosa golden
//! `hallucination/hallucination_golden.json`:
//!
//! - H1 regime (exact): Rust detects 0 beats iff librosa detects 0 beats, per fixture.
//! - H2 beat count: `|rust_count - librosa_count| <= 1`, per fixture.
//! - H3 tempo: librosa tempo > 0 gives `|rust - librosa| / librosa <= 0.01`; librosa tempo 0 gives
//!   Rust tempo 0.
//! - H5 noise prior: median of Rust tempo over the 20 `white_noise_seed*` clips within 2 BPM of the
//!   golden `noise_median_tempo_bpm`. Self-checks: 20 clips present, the golden median equals the
//!   median of the golden per-clip tempos, and the golden median lies in [90, 130]; otherwise UNKNOWN.
//! - H6 `beat_grid_floor` (exact): Rust `floor_ms` equals golden `beat_grid_floor_ms`, integer for
//!   integer, per fixture.
//!
//! Not in this binary: H4 (click period; deviation pending owner confirmation) and H7 (render grid
//! alignment; needs a grain log). H8 is covered by the H1-H3 and H6 verdicts.
//!
//! Verdicts: GREEN, RED (definite mismatch), UNKNOWN (missing golden/dump, malformed row, fixture on
//! one side only, self-check failure). Exit: 0 all GREEN, 2 any RED, 3 otherwise UNKNOWN. RED wins
//! over UNKNOWN in the exit code.
//!
//! Usage: oracle-hallucination <dump.tsv> [golden.json]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(PartialEq, Clone, Copy)]
enum Verdict {
    Green,
    Red,
    Unknown,
}

struct Golden {
    name: String,
    tempo: f64,
    count: i64,
    floor: Vec<i64>,
}

struct Row {
    tempo: f64,
    count: i64,
    floor: Vec<i64>,
}

struct Summary {
    golden_noise_median: f64,
    golden_noise_clips: Vec<f64>,
}

#[derive(Default)]
struct Tally {
    worst: Option<Verdict>,
}

impl Tally {
    fn note(&mut self, v: Verdict, line: String) {
        let tag = match v {
            Verdict::Green => "GREEN",
            Verdict::Red => "RED",
            Verdict::Unknown => "UNKNOWN",
        };
        println!("{tag} {line}");
        self.worst = Some(match (self.worst, v) {
            (Some(Verdict::Red), _) | (_, Verdict::Red) => Verdict::Red,
            (Some(Verdict::Unknown), _) | (_, Verdict::Unknown) => Verdict::Unknown,
            _ => Verdict::Green,
        });
    }
}

fn default_golden() -> PathBuf {
    // tests/reference/rust-oracle -> tests/reference/hallucination
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../hallucination/hallucination_golden.json")
}

fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

fn parse_golden(path: &PathBuf) -> Result<(Vec<Golden>, Summary), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("golden: {e}"))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("golden JSON: {e}"))?;
    let fixtures = json["fixtures"]
        .as_array()
        .ok_or("golden has no fixtures array")?;
    let mut out = Vec::new();
    for f in fixtures {
        let name = f["name"].as_str().ok_or("golden fixture without name")?;
        let floor = f["beat_grid_floor_ms"]
            .as_array()
            .ok_or_else(|| format!("golden {name} without beat_grid_floor_ms"))?;
        let ms: Option<Vec<i64>> = floor.iter().map(|v| v.as_i64()).collect();
        let ms = ms.ok_or_else(|| format!("golden {name}: non-integer floor_ms"))?;
        let tempo = f["librosa_tempo_bpm"]
            .as_f64()
            .ok_or_else(|| format!("golden {name} without librosa_tempo_bpm"))?;
        let count = f["librosa_beat_count"]
            .as_i64()
            .ok_or_else(|| format!("golden {name} without librosa_beat_count"))?;
        out.push(Golden {
            name: name.to_string(),
            tempo,
            count,
            floor: ms,
        });
    }
    let golden_noise_clips: Vec<f64> = out
        .iter()
        .filter(|g| g.name.starts_with("white_noise_seed"))
        .map(|g| g.tempo)
        .collect();
    let golden_noise_median = json["noise_median_tempo_bpm"]
        .as_f64()
        .ok_or("golden without noise_median_tempo_bpm")?;
    Ok((
        out,
        Summary {
            golden_noise_median,
            golden_noise_clips,
        },
    ))
}

fn parse_dump(path: &str) -> Result<BTreeMap<String, Result<Row, String>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("dump: {e}"))?;
    let mut out = BTreeMap::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 5 {
            return Err(format!("dump row with {} columns: {line}", cols.len()));
        }
        let row = (|| -> Result<Row, String> {
            let tempo = cols[1]
                .parse::<f64>()
                .map_err(|e| format!("tempo {:?}: {e}", cols[1]))?;
            let count = cols[2]
                .parse::<i64>()
                .map_err(|e| format!("beat_count {:?}: {e}", cols[2]))?;
            let floor: Vec<i64> = if cols[4].is_empty() {
                Vec::new()
            } else {
                cols[4]
                    .split(',')
                    .map(|s| s.parse::<i64>().map_err(|e| format!("floor_ms {s:?}: {e}")))
                    .collect::<Result<_, _>>()?
            };
            Ok(Row {
                tempo,
                count,
                floor,
            })
        })();
        out.insert(cols[0].to_string(), row);
    }
    Ok(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Some(dump_path) = args.get(1) else {
        println!("UNKNOWN usage: oracle-hallucination <dump.tsv> [golden.json]");
        return ExitCode::from(3);
    };
    let golden_path = args
        .get(2)
        .map(PathBuf::from)
        .unwrap_or_else(default_golden);
    let (golden, summary) = match parse_golden(&golden_path) {
        Ok(g) if !g.0.is_empty() => g,
        Ok(_) => {
            println!("UNKNOWN H6 golden has no fixtures");
            return ExitCode::from(3);
        }
        Err(e) => {
            println!("UNKNOWN H1-H6 {e}");
            return ExitCode::from(3);
        }
    };
    let dump = match parse_dump(dump_path) {
        Ok(d) => d,
        Err(e) => {
            println!("UNKNOWN H1-H6 {e}");
            return ExitCode::from(3);
        }
    };

    let mut tally = Tally::default();

    for g in &golden {
        let row = match dump.get(&g.name) {
            None => {
                for gate in ["H1", "H2", "H3", "H6"] {
                    tally.note(
                        Verdict::Unknown,
                        format!("{gate} {} missing from dump", g.name),
                    );
                }
                continue;
            }
            Some(Err(e)) => {
                for gate in ["H1", "H2", "H3", "H6"] {
                    tally.note(Verdict::Unknown, format!("{gate} {} {e}", g.name));
                }
                continue;
            }
            Some(Ok(r)) => r,
        };

        // H1 regime (exact).
        if (row.count == 0) == (g.count == 0) {
            tally.note(
                Verdict::Green,
                format!(
                    "H1 {} regime exact (rust {} beats, librosa {})",
                    g.name, row.count, g.count
                ),
            );
        } else {
            tally.note(
                Verdict::Red,
                format!(
                    "H1 {} regime: rust {} beats, librosa {}",
                    g.name, row.count, g.count
                ),
            );
        }

        // H2 beat count within 1.
        let dc = (row.count - g.count).abs();
        if dc <= 1 {
            tally.note(
                Verdict::Green,
                format!(
                    "H2 {} beat count within 1 (rust {}, librosa {})",
                    g.name, row.count, g.count
                ),
            );
        } else {
            tally.note(
                Verdict::Red,
                format!(
                    "H2 {} beat count: rust {}, librosa {}",
                    g.name, row.count, g.count
                ),
            );
        }

        // H3 tempo within 1 percent, or exactly 0 when librosa gives 0.
        if g.tempo > 0.0 {
            let rel = (row.tempo - g.tempo).abs() / g.tempo;
            if rel <= 0.01 {
                tally.note(
                    Verdict::Green,
                    format!(
                        "H3 {} tempo within 1% (rust {:.6}, librosa {:.6})",
                        g.name, row.tempo, g.tempo
                    ),
                );
            } else {
                tally.note(
                    Verdict::Red,
                    format!(
                        "H3 {} tempo: rust {:.6}, librosa {:.6}, rel {:.4}",
                        g.name, row.tempo, g.tempo, rel
                    ),
                );
            }
        } else if row.tempo == 0.0 {
            tally.note(Verdict::Green, format!("H3 {} tempo 0 as librosa", g.name));
        } else {
            tally.note(
                Verdict::Red,
                format!("H3 {} tempo: rust {:.6}, librosa 0", g.name, row.tempo),
            );
        }

        // H6 beat_grid_floor exact.
        if row.floor == g.floor {
            tally.note(
                Verdict::Green,
                format!("H6 {} floor_ms exact ({} entries)", g.name, g.floor.len()),
            );
        } else {
            tally.note(
                Verdict::Red,
                format!(
                    "H6 {} floor_ms {:?} != golden {:?}",
                    g.name, row.floor, g.floor
                ),
            );
        }
    }
    for name in dump
        .keys()
        .filter(|n| !golden.iter().any(|g| &g.name == *n))
    {
        for gate in ["H1", "H2", "H3", "H6"] {
            tally.note(
                Verdict::Unknown,
                format!("{gate} {name} in dump but not in golden"),
            );
        }
    }

    // H5 noise prior over the white-noise clips.
    let golden_clip_median = median(&summary.golden_noise_clips);
    let rust_clips: Vec<f64> = golden
        .iter()
        .filter(|g| g.name.starts_with("white_noise_seed"))
        .filter_map(|g| match dump.get(&g.name) {
            Some(Ok(r)) => Some(r.tempo),
            _ => None,
        })
        .collect();
    let self_ok = summary.golden_noise_clips.len() == 20;
    match (golden_clip_median, self_ok) {
        (Some(gm), true)
            if (gm - summary.golden_noise_median).abs() < 1e-6
                && (90.0..=130.0).contains(&summary.golden_noise_median) =>
        {
            if rust_clips.len() != summary.golden_noise_clips.len() {
                tally.note(
                    Verdict::Unknown,
                    format!(
                        "H5 noise clips: {} of {} present in dump",
                        rust_clips.len(),
                        summary.golden_noise_clips.len()
                    ),
                );
            } else if let Some(rm) = median(&rust_clips) {
                let d = (rm - summary.golden_noise_median).abs();
                if d <= 2.0 {
                    tally.note(
                        Verdict::Green,
                        format!(
                            "H5 noise median tempo within 2 BPM (rust {rm:.6}, librosa {:.6}, n={})",
                            summary.golden_noise_median,
                            rust_clips.len()
                        ),
                    );
                } else {
                    tally.note(
                        Verdict::Red,
                        format!(
                            "H5 noise median tempo: rust {rm:.6}, librosa {:.6}, diff {d:.4} BPM",
                            summary.golden_noise_median
                        ),
                    );
                }
            }
        }
        _ => tally.note(
            Verdict::Unknown,
            format!(
                "H5 golden self-check failed (noise median {:?}, clip median {:?}, clips {})",
                summary.golden_noise_median,
                golden_clip_median,
                summary.golden_noise_clips.len()
            ),
        ),
    }

    match tally.worst {
        Some(Verdict::Red) => ExitCode::from(2),
        Some(Verdict::Green) => ExitCode::from(0),
        _ => ExitCode::from(3),
    }
}
