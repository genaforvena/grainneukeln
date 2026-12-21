//! Add the levelled (CLI-view) fields to the four mono lib goldens, matching the former
//! tests/reference/make_lib_cli_view.py.
//!
//! Takes a raw int16le dump whose sha256 equals the golden's `full_sha256_i16le`, applies the
//! Python export levelling (`normalize_loudness`: pure `audioop.mul` gain, target -16 dBFS RMS,
//! peak ceiling -1 dBFS) and writes the `cli_*` fields into the golden JSON. Existing raw fields
//! are untouched and key order is preserved; the JSON is formatted like Python `json.dump(indent=1)`.
//!
//! Usage: oracle-lib-cli-view [--golden-dir DIR] --raw NAME=PATH [--raw NAME=PATH ...] [--check]
//! With `--check`, compare the golden's existing `cli_*` fields against the computed values and do
//! not write; exit 0 equal, 2 differ, 3 error/UNKNOWN.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;
use sha2::{Digest, Sha256};

const TARGET_DBFS: f64 = -16.0;
const PEAK_DBFS: f64 = -1.0;

fn sha_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();
    let mut s = String::with_capacity(64);
    for b in digest {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn normalize(raw: &[u8]) -> Result<(Vec<i16>, f64), String> {
    let n = raw.len() / 2;
    let mut samples = Vec::with_capacity(n);
    for chunk in raw.chunks_exact(2) {
        samples.push(i16::from_le_bytes([chunk[0], chunk[1]]));
    }
    if samples.is_empty() {
        return Err("raw dump has no samples".into());
    }
    let sum: i128 = samples.iter().map(|&x| (x as i128) * (x as i128)).sum();
    let rms = ((sum as f64) / (n as f64)).sqrt().floor();
    if rms == 0.0 {
        return Err("raw render is silent (rms 0), levelling undefined".into());
    }
    let peak = samples.iter().map(|&x| (x as i32).abs()).max().unwrap_or(0) as f64;
    let dbfs = 20.0 * (rms / 32768.0).log10();
    let max_dbfs = 20.0 * (peak / 32768.0).log10();
    let gain_db = (TARGET_DBFS - dbfs).min(PEAK_DBFS - max_dbfs);
    let factor = 10.0f64.powf(gain_db / 20.0);
    let levelled: Vec<i16> = samples
        .iter()
        .map(|&x| {
            let v = ((x as f64) * factor).floor();
            v.clamp(-32768.0, 32767.0) as i16
        })
        .collect();
    Ok((levelled, gain_db))
}

/// Python `json.dumps(value, indent=1)` (ensure_ascii=True, default separators) output.
fn py_json(value: &Value, level: usize, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => py_json_string(s, out),
        Value::Array(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, v) in a.iter().enumerate() {
                for _ in 0..level + 1 {
                    out.push(' ');
                }
                py_json(v, level + 1, out);
                if i + 1 < a.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..level {
                out.push(' ');
            }
            out.push(']');
        }
        Value::Object(m) => {
            if m.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let len = m.len();
            for (i, (k, v)) in m.iter().enumerate() {
                for _ in 0..level + 1 {
                    out.push(' ');
                }
                py_json_string(k, out);
                out.push_str(": ");
                py_json(v, level + 1, out);
                if i + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..level {
                out.push(' ');
            }
            out.push('}');
        }
    }
}

fn py_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x7f => out.push(c),
            c => {
                let cp = c as u32;
                if cp <= 0xffff {
                    out.push_str(&format!("\\u{cp:04x}"));
                } else {
                    let v = cp - 0x10000;
                    out.push_str(&format!(
                        "\\u{:04x}\\u{:04x}",
                        0xd800 + (v >> 10),
                        0xdc00 + (v & 0x3ff)
                    ));
                }
            }
        }
    }
    out.push('"');
}

fn int_array(samples: &[i16]) -> Value {
    Value::Array(samples.iter().map(|&x| Value::from(x as i64)).collect())
}

fn process(name: &str, raw_path: &str, dir: &Path, check: bool) -> Result<bool, String> {
    let golden_path: PathBuf = dir.join(format!("{name}_golden.json"));
    let text = fs::read_to_string(&golden_path)
        .map_err(|e| format!("cannot read {}: {e}", golden_path.display()))?;
    let mut golden: Value =
        serde_json::from_str(&text).map_err(|e| format!("bad golden JSON: {e}"))?;
    let raw = fs::read(raw_path).map_err(|e| format!("cannot read raw {raw_path}: {e}"))?;
    let obj = golden
        .as_object()
        .ok_or_else(|| "golden is not a JSON object".to_string())?;
    let frames = obj
        .get("frames")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "golden lacks numeric frames".to_string())? as usize;
    if raw.len() != frames * 2 {
        return Err(format!(
            "{name}: raw dump has {} bytes, expected {}",
            raw.len(),
            frames * 2
        ));
    }
    let raw_sha = sha_hex(&raw);
    let want_sha = obj
        .get("full_sha256_i16le")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "golden lacks full_sha256_i16le".to_string())?;
    if raw_sha != want_sha {
        return Err(format!(
            "{name}: raw dump sha {} != golden full_sha256_i16le {}",
            &raw_sha[..16],
            &want_sha[..16.min(want_sha.len())]
        ));
    }
    let head_samples =
        obj.get("head_samples")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "golden lacks numeric head_samples".to_string())? as usize;
    let (levelled, gain_db) = normalize(&raw)?;
    let lev_bytes: Vec<u8> = levelled.iter().flat_map(|x| x.to_le_bytes()).collect();
    let head = &levelled[..head_samples.min(levelled.len())];
    let head_bytes: Vec<u8> = head.iter().flat_map(|x| x.to_le_bytes()).collect();
    let stride: Vec<i16> = levelled.iter().copied().step_by(997).collect();
    let tail_start = levelled.len().saturating_sub(4096);
    let tail = &levelled[tail_start..];

    let mut updates: Vec<(String, Value)> = Vec::new();
    updates.push((
        "cli_view".into(),
        Value::String(format!(
            "levelled by normalize_loudness (Python _save_mix, audioop.mul): {gain_db:.12} dB gain applied to the raw render"
        )),
    ));
    updates.push(("cli_level_gain_db".into(), Value::from(gain_db)));
    updates.push((
        "cli_full_sha256_i16le".into(),
        Value::String(sha_hex(&lev_bytes)),
    ));
    updates.push((
        "cli_head_sha256_i16le".into(),
        Value::String(sha_hex(&head_bytes)),
    ));
    updates.push(("cli_head_i16le".into(), int_array(head)));
    updates.push(("cli_stride997_i16le".into(), int_array(&stride)));
    updates.push(("cli_tail4096_i16le".into(), int_array(tail)));

    if check {
        let obj = golden.as_object().unwrap();
        let mut same = true;
        for (k, v) in &updates {
            if obj.get(k) != Some(v) {
                println!("DIFF {name} {k}");
                same = false;
            }
        }
        println!(
            "{name}: {}",
            if same {
                "GREEN cli_* fields match"
            } else {
                "RED cli_* fields differ"
            }
        );
        return Ok(same);
    }

    let map = golden.as_object_mut().unwrap();
    for (k, v) in updates {
        map.insert(k, v);
    }
    let mut out = String::new();
    py_json(&golden, 0, &mut out);
    out.push('\n');
    fs::write(&golden_path, out)
        .map_err(|e| format!("cannot write {}: {e}", golden_path.display()))?;
    let full_sha = golden["cli_full_sha256_i16le"].as_str().unwrap_or("");
    println!(
        "{name}: cli gain {gain_db:.6} dB, full sha {}, frames {frames}",
        &full_sha[..16.min(full_sha.len())]
    );
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut dir = PathBuf::from("tests/reference");
    let mut raws: Vec<(String, String)> = Vec::new();
    let mut check = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--golden-dir" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("UNKNOWN: --golden-dir needs a path");
                    return ExitCode::from(3);
                }
                dir = PathBuf::from(&args[i]);
            }
            "--raw" => {
                i += 1;
                let spec = match args.get(i) {
                    Some(s) => s,
                    None => {
                        eprintln!("UNKNOWN: --raw needs NAME=PATH");
                        return ExitCode::from(3);
                    }
                };
                match spec.split_once('=') {
                    Some((name, path)) if !name.is_empty() => {
                        raws.push((name.to_string(), path.to_string()));
                    }
                    _ => {
                        eprintln!("UNKNOWN: --raw expects NAME=PATH, not {spec:?}");
                        return ExitCode::from(3);
                    }
                }
            }
            "--check" => check = true,
            other => {
                eprintln!("UNKNOWN: unknown argument {other:?}");
                return ExitCode::from(3);
            }
        }
        i += 1;
    }
    if raws.is_empty() {
        eprintln!("UNKNOWN usage: oracle-lib-cli-view [--golden-dir DIR] --raw NAME=PATH [--raw NAME=PATH ...] [--check]");
        return ExitCode::from(3);
    }
    let mut all_same = true;
    for (name, path) in &raws {
        match process(name, path, &dir, check) {
            Ok(same) => all_same &= same,
            Err(e) => {
                eprintln!("UNKNOWN {e}");
                return ExitCode::from(3);
            }
        }
    }
    if check && !all_same {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
