//! End-to-end render coverage for the source formats the decoder supports (wav, mp3, ogg, flac,
//! m4a, webm), through the script CLI (`gk -e`) and `gk lib`. `gk-audio/tests/decode_formats.rs`
//! checks decoded samples; this checks a real render from each container, and an 8-bit WAV layout
//! built by hand so the format set does not depend on ffmpeg being installed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gk-source-formats-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp output dir");
    dir
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/decode")
        .join(name)
}

fn assert_wav_and_mp3(out: &Path) {
    let wav = std::fs::read(out).expect("the rendered WAV is written");
    assert!(wav.len() > 44, "the WAV has samples after its header");
    assert_eq!(&wav[..4], b"RIFF", "WAV starts with RIFF");
    assert_eq!(&wav[8..12], b"WAVE", "WAV has the WAVE tag");
    let mp3 = out.with_extension("mp3");
    let bytes = std::fs::metadata(&mp3).expect("the MP3 is written beside the WAV");
    assert!(bytes.len() > 0, "the MP3 is non-empty");
}

/// Render with `gk -e 'grid 2'` and return stdout.
fn render(tag: &str, source: &Path, out_name: &str) -> (PathBuf, String) {
    let dir = workdir(tag);
    let out = dir.join(out_name);
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(source)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert!(
        run.status.success(),
        "{tag} must render: {:?}\nstdout: {stdout}\nstderr: {}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert_wav_and_mp3(&out);
    // Keep the directory until the caller reads the header, then it removes it.
    (dir, stdout)
}

#[test]
fn every_documented_source_format_renders_through_the_script_cli() {
    // The decode goldens are gapless-trimmed to the same 70560 frames (m4a 70656); the render
    // summary pins the decoded frame count and rate reaching the grid and renderer.
    let cases = [
        ("F1.mp3", "78387 frames at 22050 Hz"),
        ("F1.ogg", "78387 frames at 22050 Hz"),
        ("F1.flac", "78387 frames at 22050 Hz"),
        ("F1.m4a", "78387 frames at 22050 Hz"),
        ("F1.webm", "170640 frames at 48000 Hz"),
    ];
    for (name, expect) in cases {
        let src = fixture(name);
        let (dir, stdout) = render(name, &src, "out.wav");
        assert!(
            stdout.contains(expect),
            "{name}: expected {expect:?} in the summary, got {stdout:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Mono unsigned 8-bit PCM WAV of a 440 Hz tone at 22050 Hz, 2 seconds.
fn write_u8_tone_wav(path: &Path, frames: u32, sample_rate: u32) {
    let data_len = frames;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        let s = (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        b.push((128.0 + 100.0 * s).round() as u8);
    }
    std::fs::write(path, b).expect("write the 8-bit fixture WAV");
}

#[test]
fn an_eight_bit_wav_renders_at_its_own_rate() {
    let dir = workdir("u8");
    let src = dir.join("tone8.wav");
    write_u8_tone_wav(&src, 44100, 22050);
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert!(
        run.status.success(),
        "8-bit WAV must render: {:?}\n{stdout}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout.contains("at 22050 Hz"), "{stdout:?}");
    assert_wav_and_mp3(&out);
    let wav = std::fs::read(&out).expect("read rendered WAV");
    let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
    assert_eq!(rate, 22050, "the output keeps the source rate");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_low_sample_rate_wav_renders_to_wav_and_mp3() {
    // A 4 kHz WAV is below the MP3's 8 kHz minimum: LAME resamples it up, so the MP3 output
    // buffer needs the expanded frame count instead of failing with "flush: BufferTooSmall".
    let dir = workdir("lowrate");
    let src = dir.join("low.wav");
    write_u8_tone_wav(&src, 8000, 4000); // 2 s at 4 kHz
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert!(
        run.status.success(),
        "4 kHz WAV must render: {:?}\n{stdout}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert_wav_and_mp3(&out);
    let wav = std::fs::read(&out).expect("read rendered WAV");
    let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
    assert_eq!(rate, 4000, "the WAV keeps the source rate");
    let mp3 = std::fs::read(out.with_extension("mp3")).expect("read rendered MP3");
    assert!(mp3.len() > 1000, "the MP3 has frames, {} bytes", mp3.len());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_zero_rate_wav_is_refused_with_exit_2_instead_of_an_allocation_abort() {
    let dir = workdir("zerorate");
    let src = dir.join("zero_rate.wav");
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36u32 + 2000).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&0u32.to_le_bytes()); // 0 Hz
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&2000u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 2000]);
    std::fs::write(&src, b).expect("write the 0 Hz WAV");
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(2), "a 0 Hz WAV must exit 2");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("cannot read source") && stderr.contains("0 Hz"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("memory allocation"), "stderr: {stderr}");
    assert!(!out.exists(), "nothing may be written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gk_lib_renders_a_compressed_source() {
    let dir = workdir("lib");
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .arg(fixture("F1.m4a"))
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert!(
        run.status.success(),
        "gk lib must render F1.m4a: {:?}\n{stdout}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert_wav_and_mp3(&out);
    let _ = std::fs::remove_dir_all(&dir);
}
