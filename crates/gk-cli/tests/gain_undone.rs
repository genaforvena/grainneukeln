//! A `gain` on the only layer is undone by export loudness normalisation (docs/language.md):
//! `gain 2` used to clip the mix to full scale before normalising, so the waveform came out
//! distorted, and a huge finite gain overflowed f32. Compare the rendered samples against unity.

use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 22050;

/// Mono 16-bit WAV of a 0.6-amplitude 440 Hz sine over `secs` seconds (so `gain 2` exceeds full scale).
fn write_sine_wav(path: &Path, secs: u32) {
    let frames = RATE * secs;
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let sample =
            (0.6 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / RATE as f64).sin() * 32767.0)
                .round() as i16;
        b.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn render(tag: &str, dir: &Path, src: &Path, gain: &str) -> Vec<i16> {
    let out = dir.join(format!("{tag}.wav"));
    let script = format!("grid 1 | gain {gain}");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg(&script)
        .arg(src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "{tag}: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = std::fs::read(&out).expect("read the output WAV");
    let pos = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("a data chunk");
    bytes[pos + 8..]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

#[test]
fn over_unity_and_extreme_gains_leave_the_normalised_waveform_alone() {
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-gain-undone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_sine_wav(&src, 2);

    let unity = render("unity", &dir, &src, "1");
    let peak = unity.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    assert!(peak > 0, "the sine renders audible samples");
    for gain in ["2", "10", "1e30", "1e300"] {
        let got = render(gain, &dir, &src, gain);
        assert_eq!(got.len(), unity.len(), "gain {gain} changes no length");
        let worst = got
            .iter()
            .zip(&unity)
            .map(|(g, u)| i32::from(*g) - i32::from(*u))
            .map(i32::abs)
            .max()
            .unwrap_or(0);
        assert!(
            worst <= 3,
            "gain {gain}: waveform differs from unity by {worst} LSB (clipped before normalisation?)"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
