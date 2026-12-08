//! Pattern-render SHA oracle (row 75: `amc m q pat ...`). Replaces the former
//! tests/reference/compare_pattern_render_sha.py (pure Python `wave` reader).
//!
//! Compares a Rust render WAV with a Python pattern-render golden. Tolerance: EXACT.
//!   - the WAV must be PCM with sample width 2 bytes (int16), else RED;
//!   - frame count, frame rate and channel count must equal the golden's `frames`,
//!     `frame_rate` and `channel_count`;
//!   - sha256 of the int16 PCM bytes (whole frames of the data chunk, as Python `wave`
//!     reads them) must equal `normalised_full_sha256_i16le_record_only`.
//! Goldens come from the Python build_golden() output at tag python-final. Never regenerate
//! one to match a Rust render.
//!
//! Usage (from the repository root or anywhere):
//!   oracle-pattern-sha <rust_render.wav> <golden.json>
//! Exit: 0 GREEN (exact), 2 RED (mismatch or wrong sample width), 3 UNKNOWN (unreadable
//! input, malformed golden or bad usage).

use std::process::ExitCode;

use sha2::{Digest, Sha256};

/// The PCM payload of a WAV file as Python's `wave` module reports it.
struct Pcm {
    channels: u16,
    rate: u32,
    sample_width: u16,
    frames: u64,
    data: Vec<u8>,
}

/// Parses a RIFF/WAVE file and returns its fmt fields and data-chunk payload truncated to
/// whole frames (mirrors `wave.Wave_read.readframes(getnframes())`).
fn read_wav(bytes: &[u8]) -> Result<Pcm, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // (format, channels, rate, bits)
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body_start = pos + 8;
        let body_end = body_start
            .checked_add(size)
            .ok_or("chunk size overflow")?
            .min(bytes.len());
        let body = &bytes[body_start..body_end];
        if id == b"fmt " {
            if body.len() < 16 {
                return Err("fmt chunk too short".into());
            }
            let format = u16::from_le_bytes([body[0], body[1]]);
            let channels = u16::from_le_bytes([body[2], body[3]]);
            let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            let bits = u16::from_le_bytes([body[14], body[15]]);
            fmt = Some((format, channels, rate, bits));
        } else if id == b"data" {
            data = Some(body);
        }
        // Chunks are word-aligned.
        pos = body_start + size + (size & 1);
    }
    let (format, channels, rate, bits) = fmt.ok_or("no fmt chunk")?;
    let data = data.ok_or("no data chunk")?;
    // Only format 1 (PCM) is readable: Python `wave` raises wave.Error for anything else
    // (including WAVE_FORMAT_EXTENSIBLE), and that maps to UNKNOWN here too.
    if format != 1 {
        return Err(format!("format tag {format} is not PCM"));
    }
    if channels == 0 {
        return Err("zero channels".into());
    }
    let sample_width = bits.div_ceil(8);
    let block_align = channels as usize * sample_width as usize;
    if block_align == 0 {
        return Err("zero block align".into());
    }
    let frames = (data.len() / block_align) as u64;
    let keep = frames as usize * block_align;
    Ok(Pcm {
        channels,
        rate,
        sample_width,
        frames,
        data: data[..keep].to_vec(),
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn golden_u64(g: &serde_json::Value, key: &str) -> Result<u64, String> {
    g.get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("golden missing integer field `{key}`"))
}

fn golden_str<'a>(g: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    g.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("golden missing string field `{key}`"))
}

fn run(wav_path: &str, golden_path: &str) -> ExitCode {
    let golden: serde_json::Value = match std::fs::read_to_string(golden_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(g) => g,
        Err(e) => {
            println!("UNKNOWN: cannot read golden: {e}");
            return ExitCode::from(3);
        }
    };
    let want_frames = golden_u64(&golden, "frames");
    let want_rate = golden_u64(&golden, "frame_rate");
    let want_channels = golden_u64(&golden, "channel_count");
    let want_sha = golden_str(&golden, "normalised_full_sha256_i16le_record_only");
    let (want_frames, want_rate, want_channels, want_sha) =
        match (want_frames, want_rate, want_channels, want_sha) {
            (Ok(a), Ok(b), Ok(c), Ok(d)) => (a, b, c, d.to_string()),
            (a, b, c, d) => {
                let e = [a.err(), b.err(), c.err(), d.err()]
                    .into_iter()
                    .flatten()
                    .next()
                    .unwrap_or_default();
                println!("UNKNOWN: {e}");
                return ExitCode::from(3);
            }
        };

    let bytes = match std::fs::read(wav_path) {
        Ok(b) => b,
        Err(e) => {
            println!("UNKNOWN: cannot read WAV: {e}");
            return ExitCode::from(3);
        }
    };
    let pcm = match read_wav(&bytes) {
        Ok(p) => p,
        Err(e) => {
            println!("UNKNOWN: cannot parse WAV: {e}");
            return ExitCode::from(3);
        }
    };
    if pcm.sample_width != 2 {
        println!(
            "RED: sample width {} bytes, expected 2 (int16)",
            pcm.sample_width
        );
        return ExitCode::from(2);
    }

    let mut problems: Vec<String> = Vec::new();
    if pcm.frames != want_frames {
        problems.push(format!("frames {} != golden {want_frames}", pcm.frames));
    }
    if pcm.rate as u64 != want_rate {
        problems.push(format!("rate {} != golden {want_rate}", pcm.rate));
    }
    if pcm.channels as u64 != want_channels {
        problems.push(format!(
            "channels {} != golden {want_channels}",
            pcm.channels
        ));
    }
    let got = sha256_hex(&pcm.data);
    if got != want_sha {
        problems.push(format!(
            "sha256 {} != golden {}",
            &got[..16],
            &want_sha[..want_sha.len().min(16)]
        ));
    }
    if !problems.is_empty() {
        println!("RED: {}", problems.join("; "));
        return ExitCode::from(2);
    }
    println!(
        "GREEN: exact match, {} frames, sha256 {}",
        pcm.frames,
        &got[..16]
    );
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        println!("usage: oracle-pattern-sha <rust_render.wav> <golden.json>");
        return ExitCode::from(3);
    }
    run(&args[0], &args[1])
}
