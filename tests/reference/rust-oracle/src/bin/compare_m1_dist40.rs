//! M1 distributional comparator (oracle, owner option b). Criteria and tolerances:
//! `tests/reference/TOLERANCES.md`, sections "Milestone M1 — distributional gate over 40 seeds",
//! "Revision 2026-12-06 16:3x UTC" and "Owner amendment 2026-12-06". Golden:
//! `m1_dist40_golden.json` (Python reference, seeds 0..199 per fixture).
//!
//! Usage: oracle-m1-dist40 <rust_root> <fixture F1|F2|F3>
//! `<rust_root>/<fixture>/s<N>/*.wav` is one render per seed for N in 0..39 (`gk ... amc --seed N`).
//! A render is measured with the port's librosa `beat_track` defaults (`gk-onset`), and the two
//! two-sample KS tests use the exact null distribution (scipy `ks_2samp(method="auto")` for these
//! sample sizes).
//!
//! Prints one verdict line per criterion. Exit: 0 PASS, 2 RED (any criterion fails), 3 UNKNOWN
//! (missing golden, missing or unreadable render, or a seed with no render).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gk_onset::{beat_onset_envelope, beat_track, TIGHTNESS};

/// Rust renders: seeds 0..39. Python reference: all rows in the golden (200).
const RUST_SEEDS: std::ops::Range<u32> = 0..40;
/// Owner amendment (DM #70): criteria 2 and 4 are two-sample KS tests.
const KS_P_MIN: f64 = 0.01;

struct Row {
    fc: i64,
    tempo: f64,
    beats: i64,
}

fn golden_path() -> PathBuf {
    // tests/reference/rust-oracle -> tests/reference/m1_dist40_golden.json
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../m1_dist40_golden.json")
}

fn measure(path: &Path) -> Result<(i64, f64, i64), String> {
    let audio = gk_audio::read_wav(path).map_err(|e| e.to_string())?;
    let mono = gk_onset::mono(&audio.samples, audio.channels);
    let fc = mono.len() as i64;
    let env = beat_onset_envelope(&mono, audio.sample_rate);
    let (tempo, frames) = beat_track(&env, audio.sample_rate, TIGHTNESS, true);
    Ok((fc, tempo, frames.len() as i64))
}

fn sorted_f64(values: &[f64]) -> Vec<f64> {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// Exact two-sided two-sample Kolmogorov-Smirnov test, matching scipy `ks_2samp(method="auto")`
/// for n1, n2 <= 10000. Returns `(statistic, p_value)`.
fn ks_2samp(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n1 = x.len();
    let n2 = y.len();
    let xs = sorted_f64(x);
    let ys = sorted_f64(y);
    // ECDF differences at every pooled observation (right-continuous, scipy semantics).
    let mut pooled: Vec<f64> = Vec::with_capacity(n1 + n2);
    pooled.extend_from_slice(&xs);
    pooled.extend_from_slice(&ys);
    pooled.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut d = 0.0f64;
    let (mut ix, mut iy) = (0usize, 0usize);
    let mut i = 0usize;
    while i < pooled.len() {
        let v = pooled[i];
        while ix < n1 && xs[ix] <= v {
            ix += 1;
        }
        while iy < n2 && ys[iy] <= v {
            iy += 1;
        }
        let diff = (ix as f64 / n1 as f64 - iy as f64 / n2 as f64).abs();
        if diff > d {
            d = diff;
        }
        i += 1;
    }
    let g = gcd(n1, n2);
    let lcm = (n1 / g) * n2;
    let h = (d * lcm as f64).round_ties_even() as i64;
    if h == 0 {
        return (d, 1.0);
    }
    // Exact P(D >= h/lcm): count lattice paths that stay strictly inside
    // |i/n1 - j/n2| < h/lcm, i.e. |i*n2 - j*n1| < h*g, and complement.
    let n1i = n1 as i64;
    let n2i = n2 as i64;
    let hg = h * g as i64;
    let mut dp = vec![0.0f64; n2 + 1];
    for i in 0..=n1 {
        for j in 0..=n2 {
            if (i as i64 * n2i - j as i64 * n1i).abs() < hg {
                if i == 0 && j == 0 {
                    dp[j] = 1.0;
                } else {
                    let up = if i > 0 { dp[j] } else { 0.0 };
                    let left = if j > 0 { dp[j - 1] } else { 0.0 };
                    dp[j] = up + left;
                }
            } else {
                dp[j] = 0.0;
            }
        }
    }
    let inside = dp[n2];
    // Total paths binom(n1 + n2, n1), as float (n1 + n2 <= 240 here, well within f64 range).
    let small = n1.min(n2);
    let large = n1.max(n2);
    let mut total = 1.0f64;
    for k in 1..=small {
        total = total * (large + k) as f64 / k as f64;
    }
    // Floating-point may make the complement a hair below zero (scipy clips too).
    let p = (1.0 - inside / total).clamp(0.0, 1.0);
    (d, p)
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round_ties_even() / 1000.0
}

fn fmt_int_list(values: &BTreeSet<i64>) -> String {
    let parts: Vec<String> = values.iter().map(|v| v.to_string()).collect();
    format!("[{}]", parts.join(", "))
}

fn fmt_float_list(values: &[f64]) -> String {
    let parts: Vec<String> = values.iter().map(|v| format!("{v:?}")).collect();
    format!("[{}]", parts.join(", "))
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().collect();
    if argv.len() != 3 {
        println!("UNKNOWN usage: oracle-m1-dist40 <rust_root> <F1|F2|F3>");
        return ExitCode::from(3);
    }
    let root = &argv[1];
    let fid = &argv[2];
    let text = match std::fs::read_to_string(golden_path()) {
        Ok(t) => t,
        Err(e) => {
            println!("UNKNOWN golden {fid}: {e}");
            return ExitCode::from(3);
        }
    };
    let golden: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            println!("UNKNOWN golden {fid}: {e}");
            return ExitCode::from(3);
        }
    };
    let rows_json = match golden
        .get("fixtures")
        .and_then(|f| f.get(fid))
        .and_then(|f| f.get("rows"))
        .and_then(|r| r.as_array())
    {
        Some(rows) => rows,
        None => {
            println!("UNKNOWN golden {fid}: missing fixtures/{fid}/rows");
            return ExitCode::from(3);
        }
    };
    let mut py_rows: Vec<Row> = Vec::with_capacity(rows_json.len());
    for r in rows_json {
        let row = (|| {
            Some(Row {
                fc: r.get("fc")?.as_i64()?,
                tempo: r.get("tempo")?.as_f64()?,
                beats: r.get("beats")?.as_i64()?,
            })
        })();
        match row {
            Some(row) => py_rows.push(row),
            None => {
                println!("UNKNOWN golden {fid}: malformed row");
                return ExitCode::from(3);
            }
        }
    }
    let py_fc: BTreeSet<i64> = py_rows.iter().map(|r| r.fc).collect();
    let py_tempo: Vec<f64> = py_rows.iter().map(|r| r.tempo).collect();
    let py_beats: Vec<f64> = py_rows.iter().map(|r| r.beats as f64).collect();

    let mut rs: Vec<Row> = Vec::with_capacity(RUST_SEEDS.len());
    for s in RUST_SEEDS {
        let dir = PathBuf::from(root).join(fid).join(format!("s{s}"));
        let mut wavs: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("wav") {
                    wavs.push(path);
                }
            }
        }
        if wavs.len() != 1 {
            println!("UNKNOWN render missing for {fid} seed {s} under {root}");
            return ExitCode::from(3);
        }
        match measure(&wavs[0]) {
            Ok((fc, tempo, beats)) => rs.push(Row { fc, tempo, beats }),
            Err(e) => {
                println!("UNKNOWN decode {fid} seed {s}: {e}");
                return ExitCode::from(3);
            }
        }
    }

    let mut verdicts: Vec<(&str, bool, String)> = Vec::new();
    let mut diags: Vec<(&str, bool, String)> = Vec::new();
    let rust_fc: BTreeSet<i64> = rs.iter().map(|r| r.fc).collect();
    let ok = rust_fc == py_fc;
    verdicts.push((
        "fc",
        ok,
        format!(
            "rust fc {} vs python {} (exact)",
            fmt_int_list(&rust_fc),
            fmt_int_list(&py_fc)
        ),
    ));

    let lo = py_tempo.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = py_tempo.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let bad_t: Vec<f64> = rs
        .iter()
        .filter(|r| !(lo <= r.tempo && r.tempo <= hi))
        .map(|r| round3(r.tempo))
        .collect();
    let rmin = rs.iter().map(|r| r.tempo).fold(f64::INFINITY, f64::min);
    let rmax = rs.iter().map(|r| r.tempo).fold(f64::NEG_INFINITY, f64::max);
    diags.push((
        "tempo_range_diag",
        bad_t.is_empty(),
        format!(
            "rust tempo {:.2}..{:.2} inside python {:.2}..{:.2}; outside: {}",
            rmin,
            rmax,
            lo,
            hi,
            if bad_t.is_empty() {
                "none".to_string()
            } else {
                fmt_float_list(&bad_t)
            }
        ),
    ));
    let rust_tempo: Vec<f64> = rs.iter().map(|r| r.tempo).collect();
    let (dt, pt) = ks_2samp(&rust_tempo, &py_tempo);
    verdicts.push((
        "tempo_ks",
        pt >= KS_P_MIN,
        format!("KS rust(40) vs python(200) tempo D={dt:.4} p={pt:.4} >= {KS_P_MIN}"),
    ));
    let med_r = median(rust_tempo.clone());
    let med_p = median(py_tempo.clone());
    let d = (med_r / med_p - 1.0).abs();
    verdicts.push((
        "tempo_median",
        d <= 0.10,
        format!("rust median {med_r:.2} vs python {med_p:.2}, |d|={d:.4} <= 0.1000"),
    ));

    let blo_i = py_rows.iter().map(|r| r.beats).min().unwrap();
    let bhi_i = py_rows.iter().map(|r| r.beats).max().unwrap();
    let bad_b: Vec<i64> = rs
        .iter()
        .filter(|r| !(blo_i <= r.beats && r.beats <= bhi_i))
        .map(|r| r.beats)
        .collect();
    let rbmin = rs.iter().map(|r| r.beats).min().unwrap();
    let rbmax = rs.iter().map(|r| r.beats).max().unwrap();
    diags.push((
        "beats_range_diag",
        bad_b.is_empty(),
        format!(
            "rust beats {rbmin}..{rbmax} inside python {blo_i}..{bhi_i}; outside: {}",
            if bad_b.is_empty() {
                "none".to_string()
            } else {
                let parts: Vec<String> = bad_b.iter().map(|v| v.to_string()).collect();
                format!("[{}]", parts.join(", "))
            }
        ),
    ));
    let rust_beats: Vec<f64> = rs.iter().map(|r| r.beats as f64).collect();
    let (db, pb) = ks_2samp(&rust_beats, &py_beats);
    verdicts.push((
        "beats_ks",
        pb >= KS_P_MIN,
        format!("KS rust(40) vs python(200) beats D={db:.4} p={pb:.4} >= {KS_P_MIN}"),
    ));

    for (name, good, detail) in &verdicts {
        println!(
            "{} {} {fid}: {detail}",
            if *good { "GREEN" } else { "RED" },
            name
        );
    }
    for (name, good, detail) in &diags {
        println!(
            "DIAG {name} {fid} ({}): {detail}",
            if *good { "would pass" } else { "would fail" }
        );
    }
    if verdicts.iter().all(|(_, good, _)| *good) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}
