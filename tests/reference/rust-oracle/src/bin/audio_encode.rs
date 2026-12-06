//! WAV encode oracle (seam 1, encode side). Rebuilds the deterministic ramp used by
//! tests/reference/make_audio_encode_reference.py, encodes it with gk-audio, decodes the bytes
//! again and compares the float32 sha256 with the soundfile golden (tests/reference/audio_encode_golden.tsv).
//!
//! Checks (tolerance fixed before comparison, never loosened):
//!   float_roundtrip: encode_wav_f32 -> decode equals the input bit-for-bit (lossless).
//!   pcm16_readback:  encode_wav_i16 -> decode equals soundfile PCM_16 write -> read, bit-for-bit.
//! Exit: 0 all GREEN, 2 any RED, 3 any UNKNOWN.

use std::io::Cursor;
use std::path::PathBuf;
use std::process::ExitCode;

use sha2::{Digest, Sha256};

fn sha256_f32_le(samples: &[f32]) -> String {
    let mut h = Sha256::new();
    for s in samples {
        h.update(s.to_le_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// x[i] = f32(((i*7919) % 2001) - 1000) / f32(1000) * f32(1.2)
fn ramp(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let k = ((i as i64 * 7919) % 2001 - 1000) as f32;
            k / 1000.0_f32 * 1.2_f32
        })
        .collect()
}

fn main() -> ExitCode {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."));
    let tsv = match std::fs::read_to_string(dir.join("audio_encode_golden.tsv")) {
        Ok(t) => t,
        Err(e) => {
            println!("UNKNOWN golden: {e}");
            return ExitCode::from(3);
        }
    };
    let get = |key: &str| -> Option<String> {
        tsv.lines().skip(1).find_map(|l| {
            let mut c = l.splitn(2, '\t');
            (c.next()? == key).then(|| c.next().unwrap_or("").to_string())
        })
    };
    let (Some(count), Some(rt_want), Some(pcm_want), Some(pcm_count)) = (
        get("count"),
        get("float_roundtrip_sha256"),
        get("pcm16_readback_sha256"),
        get("pcm16_readback_count"),
    ) else {
        println!("UNKNOWN golden missing keys");
        return ExitCode::from(3);
    };
    let n: usize = count.parse().unwrap_or(0);
    let x = ramp(n);
    if sha256_f32_le(&x) != get("input_sha256").unwrap_or_default() {
        println!("UNKNOWN input ramp does not match golden input_sha256 (generator drift)");
        return ExitCode::from(3);
    }
    let mut worst = 0u8; // 0 green, 2 red, 3 unknown
    let audio = gk_audio::Audio {
        samples: x.clone(),
        channels: 1,
        sample_rate: 44100,
    };

    // float round trip
    let mut buf = Cursor::new(Vec::new());
    let rt = gk_audio::encode_wav_f32(&mut buf, &audio)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            buf.set_position(0);
            gk_audio::decode_wav(&mut buf).map_err(|e| e.to_string())
        });
    match rt {
        Ok(back) => {
            let got = sha256_f32_le(&back.samples);
            if got == rt_want {
                println!("GREEN float_roundtrip {n} samples bit-identical");
            } else {
                println!("RED float_roundtrip sha256 {got} != golden {rt_want}");
                worst = worst.max(2);
            }
        }
        Err(e) => {
            println!("UNKNOWN float_roundtrip: {e}");
            worst = worst.max(3);
        }
    }

    // pcm16 read-back
    let mut buf = Cursor::new(Vec::new());
    let pcm = gk_audio::encode_wav_i16(&mut buf, &audio)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            buf.set_position(0);
            gk_audio::decode_wav(&mut buf).map_err(|e| e.to_string())
        });
    match pcm {
        Ok(back) => {
            let got = sha256_f32_le(&back.samples);
            if back.samples.len().to_string() != pcm_count {
                println!(
                    "RED pcm16_readback count {} != golden {pcm_count}",
                    back.samples.len()
                );
                worst = worst.max(2);
            } else if got == pcm_want {
                println!("GREEN pcm16_readback {n} samples bit-identical");
            } else {
                println!("RED pcm16_readback sha256 {got} != golden {pcm_want}");
                worst = worst.max(2);
            }
        }
        Err(e) => {
            println!("UNKNOWN pcm16_readback: {e}");
            worst = worst.max(3);
        }
    }
    ExitCode::from(worst)
}
