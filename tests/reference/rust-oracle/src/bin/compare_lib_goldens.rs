//! Independent CLI check of `gk lib` against the committed Python reference goldens.
//!
//! Oracle-owned comparison for the `gk lib` tool. Exact comparison, no tolerance.
//! Exit: 0 all requested cases PASS, 2 any sample/frame/hash differs, 3 missing gk,
//! missing golden or unreadable output (UNKNOWN, not a pass).
//!
//! Usage: oracle-lib-goldens --gk PATH [--only NAME]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use base64::Engine;
use sha2::{Digest, Sha256};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "lib_similarity_6",
        "lib_similarity_6_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        "--seed 0 --clusters 6 --policy similarity --slice 120 --env 0",
    ),
    (
        "lib_similarity_3",
        "lib_similarity_3_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        "--seed 0 --clusters 3 --policy similarity --slice 120 --env 0",
    ),
    (
        "lib_similarity_6_l250",
        "lib_similarity_6_l250_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        "--seed 0 --clusters 6 --policy similarity --slice 250 --env 0",
    ),
    (
        "lib_contrast_6",
        "lib_contrast_6_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        "--seed 0 --clusters 6 --policy contrast --slice 120 --env 0",
    ),
    (
        "lib_stereo",
        "lib_stereo_golden.json",
        "tests/reference/cut_fixture_stereo_22050.wav",
        "--seed 0 --clusters 6 --policy similarity --slice 120 --env 0",
    ),
];

struct Wav16 {
    channels: usize,
    rate: u32,
    frames: usize,
    raw: Vec<u8>,
}

fn read_wav_i16(path: &Path) -> Result<Wav16, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body = pos + 8;
        if body + len > bytes.len() {
            return Err("truncated chunk".into());
        }
        if id == b"fmt " && len >= 16 {
            let tag = u16::from_le_bytes([bytes[body], bytes[body + 1]]);
            let ch = u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]);
            let rate = u32::from_le_bytes([
                bytes[body + 4],
                bytes[body + 5],
                bytes[body + 6],
                bytes[body + 7],
            ]);
            let bits = u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]);
            fmt = Some((tag, ch, rate, bits));
        } else if id == b"data" {
            data = Some(&bytes[body..body + len]);
        }
        pos = body + len + (len & 1);
    }
    let Some((tag, channels, rate, bits)) = fmt else {
        return Err("WAV missing fmt chunk".into());
    };
    let Some(data) = data else {
        return Err("WAV missing data chunk".into());
    };
    if tag != 1 && tag != 0xFFFE {
        return Err(format!("WAV format tag {tag}, expected PCM"));
    }
    if bits != 16 {
        return Err(format!("WAV sample width is {bits}, expected 16-bit PCM"));
    }
    if channels == 0 {
        return Err("WAV has 0 channels".into());
    }
    let channels = channels as usize;
    let frames = data.len() / (channels * 2);
    let raw = data[..frames * channels * 2].to_vec();
    if raw.len() != frames * channels * 2 {
        return Err("WAV data length is not a whole frame count".into());
    }
    Ok(Wav16 {
        channels,
        rate,
        frames,
        raw,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn samples_i16(raw: &[u8]) -> Vec<i64> {
    raw.chunks_exact(2)
        .map(|c| i64::from(i16::from_le_bytes([c[0], c[1]])))
        .collect()
}

fn json_i64_vec(v: &serde_json::Value) -> Vec<i64> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default()
}

fn eq_vec_detail(got: &[i64], want: &[i64]) -> String {
    if got.len() != want.len() {
        return String::new();
    }
    for (i, (a, b)) in got.iter().zip(want.iter()).enumerate() {
        if a != b {
            return format!("index {i}: {a} != {b}");
        }
    }
    String::new()
}

fn check_m1_case(g: &serde_json::Value, wav: &Wav16, checks: &mut Vec<(String, bool, String)>) {
    let want_ch = g["channel_count"].as_u64().unwrap_or(0) as usize;
    let want_rate = g["frame_rate"].as_u64().unwrap_or(0) as u32;
    let want_frames = g["frames"].as_u64().unwrap_or(0) as usize;
    checks.push((
        "channels".into(),
        wav.channels == want_ch,
        format!("{} != {want_ch}", wav.channels),
    ));
    checks.push((
        "rate".into(),
        wav.rate == want_rate,
        format!("{} != {want_rate}", wav.rate),
    ));
    checks.push((
        "frames".into(),
        wav.frames == want_frames,
        format!("{} != {want_frames}", wav.frames),
    ));
    if wav.channels != 1 || wav.rate != want_rate || wav.frames != want_frames {
        return;
    }
    let full_sha = sha256_hex(&wav.raw);
    let want_full = g["cli_full_sha256_i16le"].as_str().unwrap_or("");
    checks.push((
        "cli_full_sha256_i16le".into(),
        full_sha == want_full,
        format!(
            "{} != {}",
            &full_sha[..full_sha.len().min(16)],
            &want_full[..want_full.len().min(16)]
        ),
    ));
    let samples = samples_i16(&wav.raw);
    let head: Vec<i64> = samples.iter().take(4096).copied().collect();
    let head_bytes: Vec<u8> = head
        .iter()
        .flat_map(|v| (*v as i16).to_le_bytes())
        .collect();
    let head_sha = sha256_hex(&head_bytes);
    let want_head = g["cli_head_sha256_i16le"].as_str().unwrap_or("");
    checks.push((
        "cli_head_sha256_i16le".into(),
        head_sha == want_head,
        format!(
            "{} != {}",
            &head_sha[..head_sha.len().min(16)],
            &want_head[..want_head.len().min(16)]
        ),
    ));
    let want_head_i = json_i64_vec(&g["cli_head_i16le"]);
    checks.push((
        "cli_head_i16le".into(),
        head == want_head_i,
        eq_vec_detail(&head, &want_head_i),
    ));
    let stride: Vec<i64> = samples.iter().step_by(997).copied().collect();
    let want_stride = json_i64_vec(&g["cli_stride997_i16le"]);
    checks.push((
        "cli_stride997_i16le".into(),
        stride == want_stride,
        if stride.len() != want_stride.len() {
            format!("len {} != {}", stride.len(), want_stride.len())
        } else {
            eq_vec_detail(&stride, &want_stride)
        },
    ));
    let tail: Vec<i64> = samples.iter().rev().take(4096).rev().copied().collect();
    let want_tail = json_i64_vec(&g["cli_tail4096_i16le"]);
    checks.push((
        "cli_tail4096_i16le".into(),
        tail == want_tail,
        if tail.len() != want_tail.len() {
            format!("len {} != {}", tail.len(), want_tail.len())
        } else {
            eq_vec_detail(&tail, &want_tail)
        },
    ));
}

fn check_stereo_case(g: &serde_json::Value, wav: &Wav16, checks: &mut Vec<(String, bool, String)>) {
    let want_ch = g["channels"].as_u64().unwrap_or(0) as usize;
    let want_rate = g["rate"].as_u64().unwrap_or(0) as u32;
    let want_frames = g["frames"].as_u64().unwrap_or(0) as usize;
    checks.push((
        "channels".into(),
        wav.channels == want_ch,
        format!("{} != {want_ch}", wav.channels),
    ));
    checks.push((
        "rate".into(),
        wav.rate == want_rate,
        format!("{} != {want_rate}", wav.rate),
    ));
    checks.push((
        "frames".into(),
        wav.frames == want_frames,
        format!("{} != {want_frames}", wav.frames),
    ));
    let sha = sha256_hex(&wav.raw);
    let want_sha = g["sha256_interleaved_i16"].as_str().unwrap_or("");
    checks.push((
        "sha256_interleaved_i16".into(),
        sha == want_sha,
        format!(
            "{} != {}",
            &sha[..sha.len().min(16)],
            &want_sha[..want_sha.len().min(16)]
        ),
    ));
    let b64 = g["i16_zlib_b64"].as_str().unwrap_or("");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| e.to_string());
    let full = decoded.and_then(|bytes| {
        let mut d = flate2::read::ZlibDecoder::new(&bytes[..]);
        let mut out = Vec::new();
        d.read_to_end(&mut out)
            .map(|_| out)
            .map_err(|e| e.to_string())
    });
    match full {
        Ok(full) => {
            let first_diff = wav.raw.iter().zip(full.iter()).position(|(a, b)| a != b);
            checks.push((
                "full_i16 (zlib payload)".into(),
                wav.raw == full,
                format!("{} bytes, first diff at {first_diff:?}", wav.raw.len()),
            ));
        }
        Err(e) => checks.push((
            "full_i16 (zlib payload)".into(),
            false,
            format!("cannot decode golden payload: {e}"),
        )),
    }
    let n = g["head_frames"].as_u64().unwrap_or(0) as usize;
    let ints = samples_i16(&wav.raw);
    for c in 0..want_ch {
        let got: Vec<i64> = ints
            .iter()
            .skip(c)
            .step_by(want_ch.max(1))
            .take(n)
            .copied()
            .collect();
        let key = format!("ch{c}");
        let want = json_i64_vec(&g["head_i16"][&key]);
        checks.push((
            format!("head_i16 ch{c}"),
            got == want,
            eq_vec_detail(&got, &want),
        ));
    }
}

enum Outcome {
    Pass,
    Fail,
    Unknown,
}

fn run_case(
    gk: &Path,
    here: &Path,
    root: &Path,
    name: &str,
    golden_file: &str,
    source: &str,
    flags: &str,
    workdir: &Path,
) -> Outcome {
    let golden_path = here.join(golden_file);
    let golden: serde_json::Value = match std::fs::read_to_string(&golden_path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(g) => g,
        Err(e) => {
            println!("UNKNOWN {name}: golden {golden_file}: {e}");
            return Outcome::Unknown;
        }
    };
    let src = root.join(source);
    if !src.exists() {
        println!("UNKNOWN {name}: source missing {source}");
        return Outcome::Unknown;
    }
    let out = workdir.join(format!("{name}.wav"));
    let mut cmd = Command::new(gk);
    cmd.arg("lib").arg(&src).arg(&out);
    for flag in flags.split_whitespace() {
        cmd.arg(flag);
    }
    let proc = match cmd.output() {
        Ok(p) => p,
        Err(e) => {
            println!("UNKNOWN {name}: cannot run {}: {e}", gk.display());
            return Outcome::Unknown;
        }
    };
    if !proc.status.success() {
        let code = proc.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&proc.stderr);
        let trimmed: String = stderr.trim().chars().take(300).collect();
        println!("RED {name}: gk lib exited {code}: {trimmed}");
        return Outcome::Fail;
    }
    let wav = match read_wav_i16(&out) {
        Ok(w) => w,
        Err(e) => {
            println!("UNKNOWN {name}: unreadable output {}: {e}", out.display());
            return Outcome::Unknown;
        }
    };
    let mut checks = Vec::new();
    if golden.get("channel_count").is_some() {
        if golden.get("cli_full_sha256_i16le").is_none() {
            println!(
                "UNKNOWN {name}: golden lacks the levelled cli_* fields (run make_lib_cli_view.sh)"
            );
            return Outcome::Unknown;
        }
        check_m1_case(&golden, &wav, &mut checks);
    } else {
        check_stereo_case(&golden, &wav, &mut checks);
    }
    let bad: Vec<&(String, bool, String)> = checks.iter().filter(|c| !c.1).collect();
    if !bad.is_empty() {
        for (key, ok, _) in &checks {
            println!("  {name} {key}: {}", if *ok { "PASS" } else { "FAIL" });
        }
        let details: Vec<String> = bad.iter().map(|(k, _, d)| format!("{k} ({d})")).collect();
        println!(
            "RED {name}: {} of {} checks differ: {}",
            bad.len(),
            checks.len(),
            details.join("; ")
        );
        return Outcome::Fail;
    }
    println!(
        "PASS {name}: {} checks exact ({} frames, {} ch, {} Hz)",
        checks.len(),
        wav.frames,
        wav.channels,
        wav.rate
    );
    Outcome::Pass
}

fn main() -> ExitCode {
    let mut gk: Option<PathBuf> = None;
    let mut only: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--gk" => gk = args.next().map(PathBuf::from),
            "--only" => match args.next() {
                Some(v) => only.push(v),
                None => {
                    eprintln!("usage: oracle-lib-goldens --gk PATH [--only NAME]");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("usage: oracle-lib-goldens --gk PATH [--only NAME]");
                return ExitCode::from(2);
            }
        }
    }
    let Some(gk) = gk else {
        eprintln!("usage: oracle-lib-goldens --gk PATH [--only NAME]");
        return ExitCode::from(2);
    };
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let here = manifest.parent().unwrap().to_path_buf();
    let root = here.parent().unwrap().parent().unwrap().to_path_buf();
    if !gk.is_file() {
        println!("UNKNOWN gk binary not executable: {}", gk.display());
        return ExitCode::from(3);
    }
    let names: Vec<&str> = if only.is_empty() {
        CASES.iter().map(|c| c.0).collect()
    } else {
        for n in &only {
            if !CASES.iter().any(|c| c.0 == n) {
                eprintln!("unknown case {n}");
                return ExitCode::from(2);
            }
        }
        only.iter().map(|s| s.as_str()).collect()
    };
    let tmp = std::env::temp_dir().join(format!("gk-lib-golden-{}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        println!("UNKNOWN cannot create temp dir: {e}");
        return ExitCode::from(3);
    }
    let mut results = Vec::new();
    for name in &names {
        let (_, golden_file, source, flags) = CASES.iter().find(|c| c.0 == *name).unwrap();
        let outcome = run_case(&gk, &here, &root, name, golden_file, source, flags, &tmp);
        results.push(outcome);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let unknown = results.iter().any(|r| matches!(r, Outcome::Unknown));
    let fail = results.iter().any(|r| matches!(r, Outcome::Fail));
    if unknown {
        println!("UNKNOWN: at least one case could not be decided");
        return ExitCode::from(3);
    }
    if fail {
        let n = results
            .iter()
            .filter(|r| matches!(r, Outcome::Fail))
            .count();
        println!("RED: {n} of {} cases differ", results.len());
        return ExitCode::from(2);
    }
    println!("GREEN: {} of {} cases exact", results.len(), results.len());
    ExitCode::SUCCESS
}
