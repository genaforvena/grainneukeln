//! Decode oracle comparator (row: mp3, ogg, flac, aac / m4a, webm decode).
//!
//! Compares Rust decode dumps with tests/reference/decode_golden.json. Tolerances:
//! TOLERANCES.md "Decode mp3, ogg, flac, m4a, aac, webm". Per file: frame count exact
//! (frames = samples / channels); first 4096 samples |rust - python| <= 4 LSB.
//!
//! Usage: oracle-compare-decode <dump_dir>
//! The dump dir is filled by `GK_DECODE_DUMP_DIR=<dump_dir> cargo test -p gk-audio --test
//! decode_formats`.
//! Exit 0 when every file passes, 1 when any file fails, 2 when no file fails but a dump is missing.

use std::path::PathBuf;
use std::process::ExitCode;

const TOL: i32 = 4;
const HEAD: usize = 4096;

fn main() -> ExitCode {
    let Some(dump_dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: oracle-compare-decode <dump_dir>");
        return ExitCode::from(1);
    };
    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../decode_golden.json");
    let golden: serde_json::Value = match std::fs::read_to_string(&golden_path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(g) => g,
        Err(e) => {
            eprintln!("cannot read golden {}: {e}", golden_path.display());
            return ExitCode::from(1);
        }
    };
    let Some(files) = golden.get("files").and_then(|f| f.as_object()) else {
        eprintln!("golden missing files object");
        return ExitCode::from(1);
    };

    let mut failed = false;
    let mut missing = false;
    for (name, want) in files {
        let path = dump_dir.join(format!("{name}.i16"));
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => {
                println!(
                    "{name}: MISSING dump {} (no Rust decode for this format yet)",
                    path.display()
                );
                missing = true;
                continue;
            }
        };
        let ch = want.get("channels").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
        let want_frames = want.get("frames").and_then(|v| v.as_u64()).unwrap_or(0);
        let got_frames = (bytes.len() / 2 / ch.max(1)) as u64;
        let dump_i16: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        let head = &dump_i16[..dump_i16.len().min(HEAD)];
        let ref_head: Vec<i32> = want
            .get("head_i16le")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_i64().map(|n| n as i32))
                    .collect()
            })
            .unwrap_or_default();
        let n = head.len().min(ref_head.len());
        let diff: Option<i32> = if n == 0 {
            None
        } else {
            Some(
                (0..n)
                    .map(|i| (i32::from(head[i]) - ref_head[i]).abs())
                    .max()
                    .unwrap_or(0),
            )
        };
        let frames_ok = got_frames == want_frames;
        let head_ok = diff.is_some() && diff.unwrap() <= TOL && head.len() == ref_head.len();
        let ok = frames_ok && head_ok;
        failed |= !ok;
        let diff_str = diff.map(|d| d.to_string()).unwrap_or_else(|| "None".into());
        println!(
            "{name}: {} frames rust={got_frames} golden={want_frames} head max diff={diff_str} (tolerance {TOL})",
            if ok { "PASS" } else { "FAIL" }
        );
    }
    if failed {
        ExitCode::from(1)
    } else if missing {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
