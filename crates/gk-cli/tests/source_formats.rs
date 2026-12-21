//! End-to-end render coverage for the source formats the decoder supports (wav, mp3, ogg, flac,
//! m4a, aac, webm), through the script CLI (`gk -e`) and `gk lib`. `gk-audio/tests/decode_formats.rs`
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
        ("F1.aac", "78387 frames at 22050 Hz"),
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

#[test]
fn opus_and_oga_extensions_render_the_same_bytes_as_ogg() {
    let dir = workdir("opus-ext");
    let data = std::fs::read(fixture("opus_trim.ogg")).expect("read the Ogg Opus fixture");
    let mut rendered = Vec::new();
    for name in ["take.ogg", "take.opus", "take.oga"] {
        let src = dir.join(name);
        std::fs::write(&src, &data).expect("write the Opus fixture under another extension");
        let out = dir.join(format!("out-{name}.wav"));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("-e")
            .arg("grid 2")
            .arg(&src)
            .arg(&out)
            .output()
            .expect("the CLI runs");
        assert!(
            run.status.success(),
            "{name} must render: {:?}\nstdout: {}\nstderr: {}",
            run.status,
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        rendered.push((name, std::fs::read(&out).expect("read the rendered WAV")));
    }
    let (_, first) = &rendered[0];
    for (name, wav) in &rendered[1..] {
        assert_eq!(wav, first, "{name} renders the same bytes as take.ogg");
    }
    let _ = std::fs::remove_dir_all(&dir);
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

/// Mono 16-bit 22050 Hz WAV and an AIFF with the same big-endian samples.
fn write_wav_and_aiff_tone(wav_path: &Path, aiff_path: &Path, frames: u32, sample_rate: u32) {
    let mut pcm = Vec::with_capacity(frames as usize * 2);
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        let s = ((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 12000.0) as i16;
        pcm.extend_from_slice(&s.to_be_bytes());
    }
    let mut w: Vec<u8> = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&sample_rate.to_le_bytes());
    w.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    let samples_le: Vec<u8> = pcm.chunks_exact(2).flat_map(|c| [c[1], c[0]]).collect(); // the WAV holds the same values little-endian
    w.extend_from_slice(&samples_le);
    std::fs::write(wav_path, w).expect("write the tone WAV");

    // 22050 Hz as 80-bit extended: 0x400D AC44000000000000.
    let mut comm = Vec::new();
    comm.extend_from_slice(&1u16.to_be_bytes());
    comm.extend_from_slice(&frames.to_be_bytes());
    comm.extend_from_slice(&16u16.to_be_bytes());
    comm.extend_from_slice(&[0x40, 0x0d, 0xac, 0x44, 0, 0, 0, 0, 0, 0]);
    let mut ssnd = Vec::new();
    ssnd.extend_from_slice(&0u32.to_be_bytes());
    ssnd.extend_from_slice(&0u32.to_be_bytes());
    ssnd.extend_from_slice(&pcm);
    let mut body = Vec::new();
    body.extend_from_slice(b"COMM");
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&(ssnd.len() as u32).to_be_bytes());
    body.extend_from_slice(&ssnd);
    let mut a = Vec::new();
    a.extend_from_slice(b"FORM");
    a.extend_from_slice(&((4 + body.len()) as u32).to_be_bytes());
    a.extend_from_slice(b"AIFF");
    a.extend_from_slice(&body);
    std::fs::write(aiff_path, a).expect("write the tone AIFF");
}

#[test]
fn an_aiff_source_renders_the_same_bytes_as_the_same_wav_pcm() {
    let dir = workdir("aiff");
    let wav = dir.join("tone.wav");
    let aiff = dir.join("tone.aiff");
    write_wav_and_aiff_tone(&wav, &aiff, 22050, 22050);
    let mut rendered = Vec::new();
    for (name, src) in [("wav", &wav), ("aiff", &aiff)] {
        let out = dir.join(format!("out-{name}.wav"));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("-e")
            .arg("grid 2")
            .arg(src)
            .arg(&out)
            .output()
            .expect("the CLI runs");
        assert!(
            run.status.success(),
            "AIFF must render: {:?}\n{}\n{}",
            run.status,
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        rendered.push(std::fs::read(&out).expect("read rendered WAV"));
    }
    assert_eq!(
        rendered[0], rendered[1],
        "AIFF and WAV render identical bytes"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_w64_source_renders_the_same_bytes_as_the_same_wav_pcm() {
    let dir = workdir("w64");
    let frames: u32 = 22050;
    let rate: u32 = 22050;
    let samples: Vec<i16> = (0..frames)
        .map(|i| {
            let t = i as f32 / rate as f32;
            ((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 12000.0) as i16
        })
        .collect();
    let pcm_le: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut wav: Vec<u8> = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm_le.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm_le.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm_le);
    let wav_path = dir.join("tone.wav");
    std::fs::write(&wav_path, wav).expect("write tone WAV");

    const TAIL: [u8; 12] = [
        0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
    ];
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    fmt.extend_from_slice(&(rate * 2).to_le_bytes());
    fmt.extend_from_slice(&2u16.to_le_bytes());
    fmt.extend_from_slice(&16u16.to_le_bytes());
    let chunk = |tag: &[u8; 4], body: &[u8]| -> Vec<u8> {
        let mut c = Vec::new();
        c.extend_from_slice(tag);
        c.extend_from_slice(&TAIL);
        c.extend_from_slice(&((24 + body.len()) as u64).to_le_bytes());
        c.extend_from_slice(body);
        while !c.len().is_multiple_of(8) {
            c.push(0);
        }
        c
    };
    let mut body = chunk(b"fmt ", &fmt);
    body.extend_from_slice(&chunk(b"data", &pcm_le));
    let mut w64 = Vec::new();
    w64.extend_from_slice(b"riff");
    w64.extend_from_slice(&[
        0x2e, 0x91, 0xcf, 0x11, 0xa5, 0xd6, 0x28, 0xdb, 0x04, 0xc1, 0x00, 0x00,
    ]);
    w64.extend_from_slice(&((40 + body.len()) as u64).to_le_bytes());
    w64.extend_from_slice(b"wave");
    w64.extend_from_slice(&TAIL);
    w64.extend_from_slice(&body);
    let w64_path = dir.join("tone.w64");
    std::fs::write(&w64_path, w64).expect("write tone W64");

    let mut rendered = Vec::new();
    for (name, src) in [("wav", &wav_path), ("w64", &w64_path)] {
        let out = dir.join(format!("out-{name}.wav"));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("-e")
            .arg("grid 2")
            .arg(src)
            .arg(&out)
            .output()
            .expect("the CLI runs");
        assert!(
            run.status.success(),
            "W64 must render: {:?}\n{}\n{}",
            run.status,
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        rendered.push(std::fs::read(&out).expect("read rendered WAV"));
    }
    assert_eq!(
        rendered[0], rendered[1],
        "W64 and WAV render identical bytes"
    );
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

/// Mono 16-bit 22050 Hz WAV with `frames` zero samples (a plain 44-byte header).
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
    std::fs::write(path, b).expect("write the silent WAV");
}

/// A 60-second silent WAV renders (silence by contract) at its full grid length, not an error.
#[test]
fn a_minute_of_silence_renders_as_silence() {
    let dir = workdir("silence60");
    let src = dir.join("silence60.wav");
    write_silent_wav(&src, 22050 * 60);
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "a minute of silence must render: {:?}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let wav = std::fs::read(&out).expect("the rendered WAV is written");
    let frames = (wav.len() - 44) / 2;
    assert!(
        frames > 22050 * 50,
        "a minute of silence keeps its length, got {frames} frames"
    );
    assert!(
        wav[44..].iter().all(|&b| b == 0),
        "silent input renders as silence"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A 20-minute mono 22050 Hz WAV of deterministic noise (an LCG, no RNG crate). About 53 MB;
/// measured on the release build 2026-12-18: `gk -e 'grid 2'` took 13.7 s, 291 MB peak RSS, and
/// wrote 1200 s (26460000 frames).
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

/// A 20-minute mono file renders with its full length (about 1200 s), not an error.
/// Ignored by default; run with `cargo test --release -p gk-cli --test source_formats -- --ignored`.
#[test]
#[ignore = "20-minute render: run with --release -- --ignored"]
fn twenty_minute_mono_renders_at_full_length() {
    let dir = workdir("20min");
    let src = dir.join("noise20min.wav");
    write_twenty_minute_noise_wav(&src);
    let out = dir.join("out.wav");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "a 20-minute mono file must render: {:?}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let wav = std::fs::read(&out).expect("the rendered WAV is written");
    let frames = (wav.len() - 44) / 2;
    let secs = frames as f64 / 22050.0;
    assert!(
        (1190.0..=1210.0).contains(&secs),
        "a 20-minute source renders about 1200 s, got {secs:.1} s"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
