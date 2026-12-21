//! Decode golden generator (replaces `tests/reference/make_decode_reference.py`).
//!
//! Regenerates `tests/reference/decode/*` (only the files that are missing) and
//! `tests/reference/decode_golden.json` byte-for-byte from the committed inputs. Reference
//! decoder for compressed formats: ffmpeg with the same `ffprobe`-driven codec selection
//! pydub 0.25 uses (`AudioSegment.from_file`); for the two WAV layouts pydub cannot read
//! (64-bit float, 18-byte WAVEFORMATEX PCM32): `gk_audio::read_wav` (soundfile semantics)
//! scaled to int16 the same way the Rust dump does. Tolerances: TOLERANCES.md section
//! "Decode mp3, ogg, flac, m4a, aac, webm".
//!
//! Usage: cargo run -q --manifest-path tests/reference/rust-oracle/Cargo.toml --bin oracle-decode-golden

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

const HEAD: usize = 4096;

const ENCODES: &[(&str, &[&str])] = &[
    ("F1.mp3", &["-codec:a", "libmp3lame", "-b:a", "128k"]),
    ("F1.ogg", &["-codec:a", "libvorbis", "-q:a", "4"]),
    ("F1.flac", &["-codec:a", "flac"]),
    ("F1.m4a", &["-codec:a", "aac", "-b:a", "128k"]),
    ("F1.webm", &["-codec:a", "libopus", "-b:a", "96k"]),
    ("F1.aac", &["-codec:a", "aac", "-b:a", "96k", "-f", "adts"]),
];

const FORMAT_NAMES: &[(&str, &str)] = &[
    ("F1.mp3", "mp3"),
    ("F1.ogg", "ogg"),
    ("F1.flac", "flac"),
    ("F1.m4a", "m4a"),
    ("F1.webm", "webm"),
    ("F1.aac", "aac"),
];

const NEW_ENCODES: &[(&str, &[&str])] = &[
    ("alac.m4a", &["-codec:a", "alac"]),
    ("opus_trim.ogg", &["-codec:a", "libopus", "-b:a", "64k"]),
];

const NEW_FORMAT_NAMES: &[(&str, &str)] = &[
    ("alac.m4a", "m4a"),
    ("opus_trim.ogg", "ogg"),
    ("pcm_f64le.wav", "wav"),
    ("pcm32_fmtex18.wav", "wav"),
];

fn format_name(name: &str) -> Option<&'static str> {
    FORMAT_NAMES
        .iter()
        .chain(NEW_FORMAT_NAMES.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, f)| *f)
}

fn synthetic_source() -> (u32, Vec<f64>) {
    let sr = 22050u32;
    let n = 11025usize;
    let mut x = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / sr as f64;
        let pulses = if i % 500 < 20 { 1.0 } else { -1.0 };
        let v = 0.5 * (2.0 * std::f64::consts::PI * 200.0 * t).sin() + 0.2 * pulses;
        x.push(v.clamp(-1.0, 1.0));
    }
    (sr, x)
}

fn wav_header(
    file_len: usize,
    format: u16,
    channels: u16,
    sr: u32,
    block_align: u16,
    bits: u16,
) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&((file_len - 8) as u32).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&format.to_le_bytes());
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&sr.to_le_bytes());
    h.extend_from_slice(&(sr * block_align as u32).to_le_bytes());
    h.extend_from_slice(&block_align.to_le_bytes());
    h.extend_from_slice(&bits.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&((file_len - 44) as u32).to_le_bytes());
    h
}

fn run(cmd: &mut Command, what: &str) -> Result<std::process::Output, String> {
    let out = cmd.output().map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out)
}

fn ffmpeg_encode(src: &Path, out: &Path, codec: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(src)
        .arg("-vn")
        .args(codec)
        .arg(out);
    run(&mut cmd, &format!("ffmpeg encode {}", out.display()))?;
    Ok(())
}

fn encode_inputs(dir: &Path, src: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    for (name, codec) in ENCODES {
        let out = dir.join(name);
        if out.exists() {
            continue;
        }
        ffmpeg_encode(src, &out, codec)?;
    }
    Ok(())
}

fn write_new_inputs(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let (sr, x) = synthetic_source();
    let need_encode = NEW_ENCODES.iter().any(|(name, _)| !dir.join(name).exists());
    if need_encode {
        let mut raw = Vec::with_capacity(x.len() * 2);
        for &v in &x {
            let pcm16 = (v.clamp(-1.0, 1.0) * 32767.0)
                .round_ties_even()
                .clamp(-32768.0, 32767.0) as i16;
            raw.extend_from_slice(&pcm16.to_le_bytes());
        }
        let mut file = wav_header(44 + raw.len(), 1, 1, sr, 2, 16);
        file.extend_from_slice(&raw);
        let tmp = std::env::temp_dir().join(format!("gk-decode-src-{}.wav", std::process::id()));
        fs::write(&tmp, &file).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        for (name, codec) in NEW_ENCODES {
            let out = dir.join(name);
            if out.exists() {
                continue;
            }
            let res = ffmpeg_encode(&tmp, &out, codec);
            if res.is_err() {
                let _ = fs::remove_file(&tmp);
                return res;
            }
        }
        let _ = fs::remove_file(&tmp);
    }
    let f64_path = dir.join("pcm_f64le.wav");
    if !f64_path.exists() {
        let mut raw = Vec::with_capacity(x.len() * 8);
        for &v in &x {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let mut file = wav_header(44 + raw.len(), 3, 1, sr, 8, 64);
        file.extend_from_slice(&raw);
        fs::write(&f64_path, &file).map_err(|e| format!("write {}: {e}", f64_path.display()))?;
    }
    let pcm32_path = dir.join("pcm32_fmtex18.wav");
    if !pcm32_path.exists() {
        let mut raw = Vec::with_capacity(x.len() * 4);
        for &v in &x {
            let pcm = (v.clamp(-1.0, 1.0) * 2147483647.0)
                .round_ties_even()
                .clamp(-2147483648.0, 2147483647.0) as i32;
            raw.extend_from_slice(&pcm.to_le_bytes());
        }
        // 18-byte WAVEFORMATEX fmt chunk (cbSize = 0), as the Python generator writes it.
        let fmt_len = 18u32;
        let mut file = Vec::with_capacity(52 + raw.len());
        file.extend_from_slice(b"RIFF");
        let riff_size = 4 + 8 + fmt_len as usize + 8 + raw.len();
        file.extend_from_slice(&(riff_size as u32).to_le_bytes());
        file.extend_from_slice(b"WAVEfmt ");
        file.extend_from_slice(&fmt_len.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&sr.to_le_bytes());
        file.extend_from_slice(&(sr * 4).to_le_bytes());
        file.extend_from_slice(&4u16.to_le_bytes());
        file.extend_from_slice(&32u16.to_le_bytes());
        file.extend_from_slice(&0u16.to_le_bytes());
        file.extend_from_slice(b"data");
        file.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        file.extend_from_slice(&raw);
        fs::write(&pcm32_path, &file)
            .map_err(|e| format!("write {}: {e}", pcm32_path.display()))?;
    }
    Ok(())
}

/// First audio stream fields from `ffprobe -of json -v info -show_format -show_streams`,
/// including pydub's stderr fallback (`fltp` -> 32 bits) when ffprobe reports 0.
fn probe_audio(path: &Path) -> Result<(String, String, u32), String> {
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-of", "json", "-v", "info", "-show_format", "-show_streams"])
        .arg(path);
    let out = run(&mut cmd, &format!("ffprobe {}", path.display()))?;
    let info: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe json: {e}"))?;
    let stream = info
        .get("streams")
        .and_then(|s| s.as_array())
        .and_then(|a| {
            a.iter()
                .find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio"))
        })
        .ok_or_else(|| format!("{}: no audio stream", path.display()))?;
    let codec = stream
        .get("codec_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut sample_fmt = stream
        .get("sample_fmt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut bits = stream
        .get("bits_per_sample")
        .map(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(0)
        })
        .unwrap_or(0) as u32;
    if bits == 0 {
        // pydub utils.py get_extra_info + mediainfo_json: fill from the ffprobe stderr
        // "Audio: codec, rate, channels, <sample_fmt>, bitrate" line.
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(line) = stderr.lines().find(|l| l.contains("Audio:")) {
            let rest = line.split("Audio:").nth(1).unwrap_or("");
            for tok in rest.split(',') {
                let tok = tok.trim();
                let tok = tok.split(" (").next().unwrap_or(tok);
                let tok = tok.split(' ').next().unwrap_or(tok);
                if tok == "flt" || tok == "fltp" {
                    if sample_fmt.is_empty() || bits == 0 {
                        sample_fmt = if sample_fmt.is_empty() {
                            tok.to_string()
                        } else {
                            sample_fmt
                        };
                        bits = 32;
                    }
                } else if tok == "dbl" || tok == "dblp" {
                    if bits == 0 {
                        bits = 64;
                    }
                } else if let Some(rest) = tok.strip_prefix('s').or_else(|| tok.strip_prefix('u')) {
                    let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if bits == 0 && !d.is_empty() {
                        if let Ok(n) = d.parse::<u32>() {
                            bits = n;
                        }
                    }
                }
            }
        }
    }
    Ok((codec, sample_fmt, bits))
}

fn parse_wav_pcm(data: &[u8]) -> Result<(u16, u32, u16, &[u8]), String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("ffmpeg output is not a WAV".into());
    }
    let mut pos = 12usize;
    let mut channels = 0u16;
    let mut rate = 0u32;
    let mut bits = 0u16;
    let mut payload: Option<&[u8]> = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        if id == b"fmt " {
            if size < 16 || body_start + 16 > data.len() {
                return Err("short WAV fmt chunk".into());
            }
            let body = &data[body_start..];
            let audio_format = u16::from_le_bytes([body[0], body[1]]);
            if audio_format != 1 && audio_format != 0xfffe {
                return Err(format!("unknown WAV audio format 0x{audio_format:X}"));
            }
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            // pydub rewrites the data chunk size to the remaining bytes before reading it.
            payload = Some(&data[body_start..]);
            break;
        }
        pos = body_start + size;
    }
    let payload = payload.ok_or_else(|| "WAV has no data chunk".to_string())?;
    Ok((channels, rate, bits, payload))
}

/// pydub `AudioSegment.from_file` + `set_sample_width(2)`: ffprobe selects the output codec
/// exactly as pydub's `mediainfo_json` workaround does; ffmpeg decodes to a WAV stream; width 4
/// is narrowed with audioop's signed right shift by 16 (truncation toward -inf).
fn decode_pydub(path: &Path, fmt: &str) -> Result<(u32, u16, Vec<i16>, u32), String> {
    let (codec, sample_fmt, mut bits) = probe_audio(path)?;
    if sample_fmt == "fltp" && matches!(codec.as_str(), "mp3" | "mp4" | "aac" | "webm" | "ogg") {
        bits = 16;
    }
    if bits == 0 {
        bits = 16;
    }
    let acodec = if bits == 8 {
        "pcm_u8".to_string()
    } else {
        format!("pcm_s{bits}le")
    };
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-f", fmt, "-i"])
        .arg(path)
        .args(["-acodec", &acodec, "-vn", "-f", "wav", "-"]);
    let out = run(&mut cmd, &format!("ffmpeg decode {}", path.display()))?;
    let (channels, rate, bits, payload) = parse_wav_pcm(&out.stdout)?;
    let width = (bits / 8) as u32;
    let samples: Vec<i16> = match width {
        1 => payload
            .iter()
            .map(|&u| ((u as i16 - 128) as i16) << 8)
            .collect(),
        2 => payload
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect(),
        3 => payload
            .chunks_exact(3)
            .map(|c| {
                let v = i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8;
                v as i16
            })
            .collect(),
        4 => payload
            .chunks_exact(4)
            .map(|c| (i32::from_le_bytes([c[0], c[1], c[2], c[3]]) >> 16) as i16)
            .collect(),
        _ => {
            return Err(format!(
                "{}: unsupported WAV sample width {width}",
                path.display()
            ))
        }
    };
    Ok((rate, channels, samples, width))
}

fn decode_wav_layout(path: &Path) -> Result<(u32, u16, Vec<i16>, u32), String> {
    let audio = gk_audio::read_wav(path)
        .map_err(|e| format!("soundfile decode {}: {e}", path.display()))?;
    let samples: Vec<i16> = audio
        .samples
        .iter()
        .map(|&s| {
            (s as f64 * 32768.0)
                .round_ties_even()
                .clamp(-32768.0, 32767.0) as i16
        })
        .collect();
    Ok((audio.sample_rate, audio.channels, samples, 4))
}

fn sha_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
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

fn files_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn main() -> Result<(), String> {
    let reference = files_dir();
    let src = reference.join("m1").join("m1_F1_canonical.wav");
    let dir = reference.join("decode");
    let golden_path = reference.join("decode_golden.json");

    encode_inputs(&dir, &src)?;
    write_new_inputs(&dir)?;

    let mut files = Map::new();
    let mut names: Vec<String> = ENCODES
        .iter()
        .chain(NEW_ENCODES.iter())
        .map(|(n, _)| n.to_string())
        .collect();
    names.push("pcm_f64le.wav".to_string());
    names.push("pcm32_fmtex18.wav".to_string());
    for name in &names {
        let path = dir.join(name);
        let fmt = format_name(name)
            .ok_or_else(|| format!("{name}: unknown format"))?
            .to_string();
        let (rate, channels, samples, original_width) =
            if name == "pcm_f64le.wav" || name == "pcm32_fmtex18.wav" {
                decode_wav_layout(&path)?
            } else {
                decode_pydub(&path, &fmt)?
            };
        if !samples.iter().any(|&s| s != 0) {
            return Err(format!(
                "{name}: decoded silence; the golden would be meaningless"
            ));
        }
        let head = &samples[..samples.len().min(HEAD)];
        let mut head_bytes = Vec::with_capacity(head.len() * 2);
        for &s in head {
            head_bytes.extend_from_slice(&s.to_le_bytes());
        }
        let mut full_bytes = Vec::with_capacity(samples.len() * 2);
        for &s in &samples {
            full_bytes.extend_from_slice(&s.to_le_bytes());
        }
        let frames = samples.len() / channels as usize;
        let mut entry = Map::new();
        entry.insert("format".into(), Value::from(fmt.clone()));
        entry.insert("frame_rate".into(), Value::from(rate));
        entry.insert("channels".into(), Value::from(channels));
        entry.insert("sample_width".into(), Value::from(2));
        entry.insert("decoded_sample_width".into(), Value::from(original_width));
        entry.insert("frames".into(), Value::from(frames as u64));
        entry.insert(
            "head_sha256_i16le".into(),
            Value::from(sha_hex(&head_bytes)),
        );
        entry.insert(
            "full_sha256_i16le".into(),
            Value::from(sha_hex(&full_bytes)),
        );
        entry.insert(
            "head_i16le".into(),
            Value::Array(head.iter().map(|&s| Value::from(s as i64)).collect()),
        );
        let head_sha = sha_hex(&head_bytes);
        println!(
            "{name}: rate={rate} ch={channels} frames={frames} head_sha={}",
            &head_sha[..16]
        );
        files.insert(name.clone(), Value::Object(entry));
    }

    let mut golden = Map::new();
    golden.insert(
        "generator".into(),
        Value::from("tests/reference/rust-oracle/src/bin/decode_golden.rs"),
    );
    golden.insert(
        "command".into(),
        Value::from("cargo run -q --manifest-path tests/reference/rust-oracle/Cargo.toml --bin oracle-decode-golden"),
    );
    golden.insert(
        "tolerance".into(),
        Value::from(
            "tests/reference/TOLERANCES.md section 'Decode mp3, ogg, flac, m4a, aac, webm'",
        ),
    );
    golden.insert("head_samples".into(), Value::from(HEAD as u64));
    golden.insert("files".into(), Value::Object(files));

    let mut out = String::new();
    py_json(&Value::Object(golden), 0, &mut out);
    out.push('\n');
    fs::write(&golden_path, out).map_err(|e| format!("write {}: {e}", golden_path.display()))?;
    Ok(())
}
