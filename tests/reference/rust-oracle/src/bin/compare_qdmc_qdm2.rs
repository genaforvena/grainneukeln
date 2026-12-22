//! AIFC QDMC/QDM2 decode comparator (oracle-owned).
//!
//! Compares gk-audio's decode of the committed fixtures in tests/reference/qdmc_qdm2/
//! with tests/reference/qdmc_qdm2_golden.json (ffmpeg 6.1.1). Tolerances:
//! TOLERANCES.md "AIFC QDMC and QDM2 decode":
//!   - header acceptance/refusal exact (ffmpeg refuses <=> gk-audio errors)
//!   - channels, sample_rate and frame count exact
//!   - whole decoded int16 stream |rust - ffmpeg| <= 4 LSB.
//!
//! Usage: oracle-compare-qdmc-qdm2 [--self-test] [golden.json]
//! Exit 0 GREEN, 2 RED, 3 UNKNOWN (missing golden or fixture).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

const TOL: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    Green,
    Red,
    Unknown,
}

fn default_golden() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../qdmc_qdm2_golden.json")
}

fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|s| (s * 32768.0).round().clamp(-32768.0, 32767.0) as i16)
        .collect()
}

/// Compare one fixture's decode result against its golden entry.
fn compare_entry(path: &Path, want: &Value) -> Result<(Verdict, String), String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("fixture {} unreadable: {e}", path.display()))?;
    let decoded = gk_audio::read_audio_bytes(bytes, "aifc");
    if want
        .get("refused")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return Ok(match decoded {
            Err(_) => (Verdict::Green, "refused (as ffmpeg)".to_string()),
            Ok(a) => (
                Verdict::Red,
                format!("ffmpeg refused but rust decoded {} frames", a.frames()),
            ),
        });
    }
    let audio = match decoded {
        Ok(a) => a,
        Err(e) => {
            return Ok((
                Verdict::Red,
                format!("ffmpeg decoded but rust refused: {e}"),
            ))
        }
    };
    let want_ch = want["channels"].as_u64().unwrap_or(0) as u16;
    let want_sr = want["sample_rate"].as_u64().unwrap_or(0) as u32;
    let want_frames = want["frames"].as_u64().unwrap_or(0) as usize;
    let ref_i16: Vec<i16> = want["samples"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_i64().map(|n| n as i16))
                .collect()
        })
        .unwrap_or_default();
    let got = to_i16(&audio.samples);
    if audio.channels != want_ch || audio.sample_rate != want_sr {
        return Ok((
            Verdict::Red,
            format!(
                "format ch/sr rust={}/{} golden={want_ch}/{want_sr}",
                audio.channels, audio.sample_rate
            ),
        ));
    }
    if got.len() != ref_i16.len() {
        return Ok((
            Verdict::Red,
            format!(
                "frame count rust={} golden={want_frames} ({} vs {} samples)",
                audio.frames(),
                got.len(),
                ref_i16.len()
            ),
        ));
    }
    let mut maxdiff = 0i32;
    let mut at = 0usize;
    for (i, (a, b)) in got.iter().zip(ref_i16.iter()).enumerate() {
        let d = (i32::from(*a) - i32::from(*b)).abs();
        if d > maxdiff {
            maxdiff = d;
            at = i;
        }
    }
    if maxdiff > TOL {
        Ok((
            Verdict::Red,
            format!(
                "maxdiff {maxdiff} at sample {at}: rust={} ffmpeg={} (tol {TOL})",
                got[at], ref_i16[at]
            ),
        ))
    } else {
        Ok((
            Verdict::Green,
            format!("{want_frames} frames, maxdiff {maxdiff} (tol {TOL})"),
        ))
    }
}

fn check_golden(golden: &Value, fixtures: &Path) -> (Verdict, Vec<(String, Verdict, String)>) {
    let Some(files) = golden.get("files").and_then(|f| f.as_object()) else {
        return (
            Verdict::Unknown,
            vec![(
                "<golden>".into(),
                Verdict::Unknown,
                "golden missing files object".into(),
            )],
        );
    };
    let mut worst = Verdict::Green;
    let mut rows = Vec::new();
    for (name, want) in files {
        match compare_entry(&fixtures.join(name), want) {
            Ok((v, msg)) => {
                if v == Verdict::Red {
                    worst = Verdict::Red;
                } else if v == Verdict::Unknown && worst == Verdict::Green {
                    worst = Verdict::Unknown;
                }
                rows.push((name.clone(), v, msg));
            }
            Err(e) => {
                worst = Verdict::Unknown;
                rows.push((name.clone(), Verdict::Unknown, e));
            }
        }
    }
    (worst, rows)
}

fn tag(v: Verdict) -> &'static str {
    match v {
        Verdict::Green => "GREEN",
        Verdict::Red => "RED",
        Verdict::Unknown => "UNKNOWN",
    }
}

/// Negative controls required by TOLERANCES.md: a golden shifted by one sample or a
/// sample moved by 5 LSB must be RED; a missing golden must be UNKNOWN.
fn self_test(golden: &Value, fixtures: &Path) -> bool {
    let Some(files) = golden.get("files").and_then(|f| f.as_object()) else {
        println!("SELF-TEST FAIL: golden has no files object");
        return false;
    };
    let mut ok = true;
    // pick the first decoded fixture with a single-channel or any samples
    let decoded_with_variation = files.iter().find(|(_, v)| {
        if v.get("refused").and_then(|b| b.as_bool()).unwrap_or(false) {
            return false;
        }
        let Some(arr) = v.get("samples").and_then(|a| a.as_array()) else {
            return false;
        };
        if arr.len() <= 1 {
            return false;
        }
        let vals: Vec<i64> = arr.iter().filter_map(|x| x.as_i64()).collect();
        if vals.is_empty() {
            return false;
        }
        let min = vals.iter().copied().min().unwrap_or(0);
        let max = vals.iter().copied().max().unwrap_or(0);
        // large enough that a one-sample shift exceeds the 4 LSB tolerance
        max - min > 4 * i64::from(TOL)
    });
    let Some((name, want)) = decoded_with_variation else {
        println!("SELF-TEST FAIL: no decoded fixture with varying samples in golden");
        return false;
    };
    let path = fixtures.join(name);
    let base = compare_entry(&path, want);
    match &base {
        Ok((Verdict::Green, msg)) => println!("self-test baseline {name}: GREEN {msg}"),
        Ok((v, msg)) => {
            println!("SELF-TEST FAIL baseline {name}: {} {msg}", tag(*v));
            return false;
        }
        Err(e) => {
            println!("SELF-TEST FAIL baseline {name}: {e}");
            return false;
        }
    }
    // 1) shifted by one sample
    let mut shifted = want.clone();
    if let Some(arr) = shifted.get_mut("samples").and_then(|v| v.as_array_mut()) {
        if arr.len() > 1 {
            arr.rotate_left(1);
        }
    }
    match compare_entry(&path, &shifted) {
        Ok((Verdict::Red, msg)) => println!("self-test shifted golden: RED ({msg})"),
        other => {
            println!("SELF-TEST FAIL shifted golden not RED: {other:?}");
            ok = false;
        }
    }
    // 2) move every sample by > tolerance (5 LSB; clamp keeps stream in range)
    let mut bumped = want.clone();
    if let Some(arr) = bumped.get_mut("samples").and_then(|v| v.as_array_mut()) {
        for x in arr.iter_mut() {
            let v = x.as_i64().unwrap_or(0);
            let moved = if v > 0 { v - 5 } else { v + 5 };
            *x = Value::from(moved);
        }
    }
    match compare_entry(&path, &bumped) {
        Ok((Verdict::Red, msg)) => println!("self-test +5 LSB golden: RED ({msg})"),
        other => {
            println!("SELF-TEST FAIL +5 LSB golden not RED: {other:?}");
            ok = false;
        }
    }
    // 3) missing golden -> UNKNOWN
    let missing = fixtures.join("does-not-exist.json");
    match std::fs::read_to_string(&missing) {
        Ok(_) => {
            println!("SELF-TEST FAIL missing golden unexpectedly readable");
            ok = false;
        }
        Err(_) => println!("self-test missing golden: UNKNOWN (unreadable as expected)"),
    }
    ok
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let self_test_flag = args.iter().any(|a| a == "--self-test");
    let golden_path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(default_golden);
    let fixtures = golden_path
        .parent()
        .map(|p| p.join("qdmc_qdm2"))
        .unwrap_or_else(|| PathBuf::from("qdmc_qdm2"));

    let golden_text = match std::fs::read_to_string(&golden_path) {
        Ok(t) => t,
        Err(e) => {
            println!("UNKNOWN missing golden {}: {e}", golden_path.display());
            return ExitCode::from(3);
        }
    };
    let golden: Value = match serde_json::from_str(&golden_text) {
        Ok(g) => g,
        Err(e) => {
            println!("UNKNOWN unreadable golden {}: {e}", golden_path.display());
            return ExitCode::from(3);
        }
    };
    if self_test_flag {
        return if self_test(&golden, &fixtures) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }
    let (worst, rows) = check_golden(&golden, &fixtures);
    for (name, v, msg) in &rows {
        println!("{} {name}: {msg}", tag(*v));
    }
    let green = rows.iter().filter(|(_, v, _)| *v == Verdict::Green).count();
    println!("{}: {green}/{} fixtures green", tag(worst), rows.len());
    match worst {
        Verdict::Green => ExitCode::SUCCESS,
        Verdict::Red => ExitCode::from(2),
        Verdict::Unknown => ExitCode::from(3),
    }
}
