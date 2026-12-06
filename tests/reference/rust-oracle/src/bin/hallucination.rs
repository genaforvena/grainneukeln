//! Rhythm-hallucination oracle, gate H6 (`tests/reference/TOLERANCES.md`, "Rhythm hallucination"):
//! the Rust `beat_grid_floor` output must equal the librosa golden `beat_grid_floor_ms` exactly,
//! integer for integer, on every fixture.
//!
//! Input is the TSV written by `crates/gk-onset/tests/hallucination_dump.rs` (columns: name, tempo,
//! beat_count, beat_times_s, floor_ms). The golden is `hallucination/hallucination_golden.json`.
//!
//! Verdicts per fixture: GREEN (exact match), RED (mismatch), UNKNOWN (missing golden/dump, malformed
//! row, or fixture present on one side only). Exit: 0 all GREEN, 2 any RED, 3 otherwise UNKNOWN.
//! RED wins over UNKNOWN in the exit code: a definite mismatch is reported as RED even if another
//! fixture could not be read.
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

fn default_golden() -> PathBuf {
    // tests/reference/rust-oracle -> tests/reference/hallucination
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../hallucination/hallucination_golden.json")
}

fn parse_golden(path: &PathBuf) -> Result<BTreeMap<String, Vec<i64>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("golden: {e}"))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("golden JSON: {e}"))?;
    let fixtures = json["fixtures"]
        .as_array()
        .ok_or("golden has no fixtures array")?;
    let mut out = BTreeMap::new();
    for f in fixtures {
        let name = f["name"].as_str().ok_or("golden fixture without name")?;
        let floor = f["beat_grid_floor_ms"]
            .as_array()
            .ok_or_else(|| format!("golden {name} without beat_grid_floor_ms"))?;
        let ms: Option<Vec<i64>> = floor.iter().map(|v| v.as_i64()).collect();
        let ms = ms.ok_or_else(|| format!("golden {name}: non-integer floor_ms"))?;
        out.insert(name.to_string(), ms);
    }
    Ok(out)
}

fn parse_dump(path: &str) -> Result<BTreeMap<String, Result<Vec<i64>, String>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("dump: {e}"))?;
    let mut out = BTreeMap::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 5 {
            return Err(format!("dump row with {} columns: {line}", cols.len()));
        }
        let floor: Result<Vec<i64>, String> = if cols[4].is_empty() {
            Ok(Vec::new())
        } else {
            cols[4]
                .split(',')
                .map(|s| s.parse::<i64>().map_err(|e| format!("floor_ms {s:?}: {e}")))
                .collect()
        };
        out.insert(cols[0].to_string(), floor);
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
    let golden = match parse_golden(&golden_path) {
        Ok(g) if !g.is_empty() => g,
        Ok(_) => {
            println!("UNKNOWN H6 golden has no fixtures");
            return ExitCode::from(3);
        }
        Err(e) => {
            println!("UNKNOWN H6 {e}");
            return ExitCode::from(3);
        }
    };
    let dump = match parse_dump(dump_path) {
        Ok(d) => d,
        Err(e) => {
            println!("UNKNOWN H6 {e}");
            return ExitCode::from(3);
        }
    };

    let mut worst = Verdict::Green;
    let note = |v: Verdict, line: String, worst: &mut Verdict| {
        let tag = match v {
            Verdict::Green => "GREEN",
            Verdict::Red => "RED",
            Verdict::Unknown => "UNKNOWN",
        };
        println!("{tag} {line}");
        *worst = match (*worst, v) {
            (Verdict::Red, _) | (_, Verdict::Red) => Verdict::Red,
            (Verdict::Unknown, _) | (_, Verdict::Unknown) => Verdict::Unknown,
            _ => Verdict::Green,
        };
    };

    for (name, want) in &golden {
        match dump.get(name) {
            None => note(
                Verdict::Unknown,
                format!("H6 {name} missing from dump"),
                &mut worst,
            ),
            Some(Err(e)) => note(Verdict::Unknown, format!("H6 {name} {e}"), &mut worst),
            Some(Ok(got)) if got == want => note(
                Verdict::Green,
                format!("H6 {name} floor_ms exact ({} entries)", want.len()),
                &mut worst,
            ),
            Some(Ok(got)) => note(
                Verdict::Red,
                format!("H6 {name} floor_ms {got:?} != golden {want:?}"),
                &mut worst,
            ),
        }
    }
    for name in dump.keys().filter(|n| !golden.contains_key(*n)) {
        note(
            Verdict::Unknown,
            format!("H6 {name} in dump but not in golden"),
            &mut worst,
        );
    }

    match worst {
        Verdict::Green => ExitCode::from(0),
        Verdict::Red => ExitCode::from(2),
        Verdict::Unknown => ExitCode::from(3),
    }
}
