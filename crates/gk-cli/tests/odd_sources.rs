//! Odd source files must render, not panic: a 0-frame WAV (silence by contract) and a 1-frame WAV, under the
//! quantized and library mixers. Found by running odd inputs by hand (porter, 2026-12-09); a crash here is a
//! regression in the grid or the render, never a reason to drop the output.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Write a mono 16-bit 22050 Hz WAV with `frames` zero samples (a plain 44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn render_ok(frames: u32, amc: &[&str], tag: &str) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("odd.wav");
    write_silent_wav(&src, frames);
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("3")
        .arg(&src)
        .arg(&out_dir)
        .arg("amc")
        .args(amc)
        .output()
        .expect("the CLI runs");
    assert!(
        out.status.success(),
        "{frames}-frame source with amc {amc:?} must render: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let rendered =
        std::fs::metadata(out_dir.join("odd_rw.wav")).expect("the render writes odd_rw.wav");
    assert!(rendered.len() > 44, "the render has samples");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_source_renders_under_quantized_mixer() {
    render_ok(0, &["l", "120", "m", "q"], "q0");
}

#[test]
fn one_frame_source_renders_under_quantized_mixer() {
    render_ok(1, &["l", "120", "m", "q"], "q1");
}

#[test]
fn empty_source_renders_under_library_mixer_with_reverse() {
    render_ok(0, &["l", "120", "m", "lib", "rv", "0.5"], "lib0");
}

#[test]
fn one_frame_source_renders_under_library_mixer_with_reverse() {
    render_ok(1, &["l", "120", "m", "lib", "rv", "0.5"], "lib1");
}

/// `--dump-grains` writes its file for a render with no grains too (an empty file), as the rw path does. A
/// caller that reads the log after the render (the gk-bot video step) needs the file to exist.
#[test]
fn one_frame_source_writes_an_empty_grain_log_under_quantized_mixer() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("odd.wav");
    write_silent_wav(&src, 1);
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let log = dir.join("grains.txt");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("3")
        .arg("--dump-grains")
        .arg(&log)
        .arg(&src)
        .arg(&out_dir)
        .args(["amc", "l", "120", "m", "q"])
        .output()
        .expect("the CLI runs");
    assert!(out.status.success(), "must render: {:?}", out.status);
    assert!(
        log.exists(),
        "the grain log file is written even with no grains"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rw path writes its grain log before the output; that log must survive the output step (a 1-second
/// sine gives grains, so an empty file here would mean the output step overwrote them).
#[test]
fn rw_grain_log_keeps_its_grains() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-rw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("tone.wav");
    let frames: u32 = 22050 * 2;
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + frames * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(frames * 2).to_le_bytes());
    for i in 0..frames {
        let v = ((i as f64 * 2.0 * std::f64::consts::PI * 220.0 / 22050.0).sin() * 12000.0) as i16;
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(&src, b).expect("write the tone");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let log = dir.join("grains.txt");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("7")
        .arg("--dump-grains")
        .arg(&log)
        .arg(&src)
        .arg(&out_dir)
        .arg("amc")
        .output()
        .expect("the CLI runs");
    assert!(out.status.success(), "must render: {:?}", out.status);
    let text = std::fs::read_to_string(&log).expect("the grain log exists");
    assert!(!text.trim().is_empty(), "the rw grain log keeps its grains");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Render `src` (any format gk reads) with `amc` args into a fresh temp dir; returns the rendered rw WAV bytes.
fn render_file(src: &Path, amc: &[&str], tag: &str) -> Vec<u8> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-render-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("output dir");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("3")
        .arg(src)
        .arg(&out_dir)
        .arg("amc")
        .args(amc)
        .output()
        .expect("the CLI runs");
    assert!(
        out.status.success(),
        "{} with amc {amc:?} must render: {:?}\n{}",
        src.display(),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = std::fs::read(out_dir.join(format!(
        "{}_rw.wav",
        src.file_stem().unwrap().to_string_lossy()
    )))
    .expect("the render writes the rw WAV");
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

/// A 2-second 440 Hz tone as an unsigned 8-bit mono 22050 Hz WAV (the 8-bit PCM format, not 16-bit).
fn write_u8_tone_wav(path: &Path) {
    let frames: u32 = 22050 * 2;
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + frames).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes()); // 1 byte per sample
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&frames.to_le_bytes());
    for i in 0..frames {
        let v = (i as f64 * 2.0 * std::f64::consts::PI * 440.0 / 22050.0).sin();
        b.push((128.0 + v * 100.0) as u8);
    }
    std::fs::write(path, b).expect("write the 8-bit tone");
}

/// An 8-bit WAV renders with its tone in the output (not silence, not an error).
#[test]
fn eight_bit_wav_renders_its_tone() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-u8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("tone8.wav");
    write_u8_tone_wav(&src);
    let bytes = render_file(&src, &["l", "120", "m", "q"], "u8");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        bytes[44..].iter().any(|&b| b != 0),
        "the 8-bit tone must reach the output"
    );
}

/// Compressed inputs the bot's users can send (ogg/vorbis, ogg/opus, AAC in m4a) decode and render. The fixtures are
/// 2-second tones made with a desktop encoder and committed (small; no encoder runs in the test).
#[test]
fn compressed_odd_containers_render() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (name, tag) in [
        ("odd_vorbis_2s.ogg", "vorbis"),
        ("odd_opus_2s.ogg", "opus"),
        ("odd_aac_2s.m4a", "aac"),
    ] {
        let bytes = render_file(&fixtures.join(name), &["l", "120", "m", "q"], tag);
        assert!(
            bytes[44..].iter().any(|&b| b != 0),
            "{name} must decode to audible samples"
        );
    }
}

/// A 60-second silent WAV renders (silence by contract) with its full length of grid output, not an error.
#[test]
fn long_silence_renders() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-silence-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("silence60.wav");
    write_silent_wav(&src, 22050 * 60);
    let bytes = render_file(&src, &["l", "120", "m", "q"], "silence");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        bytes.len() > 44 + 22050 * 2 * 50,
        "a minute of silence renders"
    );
    assert!(
        bytes[44..].iter().all(|&b| b == 0),
        "silent input renders as silence"
    );
}

/// A 20-minute mono 22050 Hz WAV of deterministic noise (an LCG, no RNG crate). Long enough for the
/// full-length path: about 53 MB, rendered in about 30 s and 600 MB peak on the release build (porter,
/// 2026-12-09: `l 120 m q` 28.8 s / 598 MB, `l 120 m lib lk 6` 32.5 s / 599 MB).
fn write_twenty_minute_noise_wav(path: &Path) {
    let frames: u32 = 22050 * 1200;
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    let mut state: u32 = 0x1234_5678;
    for _ in 0..frames {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let v = ((state >> 16) as i16) / 4; // about a quarter of full scale
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).expect("write the 20-minute fixture WAV");
}

/// A 20-minute mono file renders under both mixers with its full length (about 1200 s), not an error.
/// Ignored by default (about 66 s for both renders on release, 2026-12-09 on the plant): `cargo test --release -p gk-cli --test odd_sources -- --ignored`.
#[test]
#[ignore = "20-minute render: run with --release -- --ignored"]
fn twenty_minute_mono_renders_at_full_length() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-odd-20min-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("noise20min.wav");
    write_twenty_minute_noise_wav(&src);
    for (amc, tag) in [
        (&["l", "120", "m", "q"][..], "q"),
        (&["l", "120", "m", "lib", "lk", "6"][..], "lib"),
    ] {
        let bytes = render_file(&src, amc, tag);
        let frames = (bytes.len() - 44) / 2;
        let secs = frames as f64 / 22050.0;
        assert!(
            (1190.0..=1210.0).contains(&secs),
            "{tag}: a 20-minute source renders about 1200 s, got {secs:.1} s"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
