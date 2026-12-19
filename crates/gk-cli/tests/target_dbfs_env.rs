//! The export loudness targets are tunable from the environment (novice PROGRAM #2734):
//! `GRAINNEUKELN_TARGET_DBFS` moves the RMS level and `GRAINNEUKELN_PEAK_DBFS` caps the peak,
//! while the defaults stay -16 / -1 dBFS.

use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 22050;

/// Mono 16-bit WAV of a 0.05-amplitude 440 Hz sine over `secs` seconds.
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
            (0.05 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / RATE as f64).sin() * 32767.0)
                .round() as i16;
        b.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, b).expect("write the fixture WAV");
}

/// Render `grid 1` over the sine with optional env vars and return (rms_dbfs, peak_dbfs, stderr).
fn render_levels(tag: &str, target: Option<&str>, peak: Option<&str>) -> (f64, f64, String) {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-dbfs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_sine_wav(&src, 2);
    let out = dir.join("out.wav");
    let mut cmd = Command::new(cli);
    cmd.arg("-e").arg("grid 1").arg(&src).arg(&out);
    if let Some(v) = target {
        cmd.env("GRAINNEUKELN_TARGET_DBFS", v);
    } else {
        cmd.env_remove("GRAINNEUKELN_TARGET_DBFS");
    }
    if let Some(v) = peak {
        cmd.env("GRAINNEUKELN_PEAK_DBFS", v);
    } else {
        cmd.env_remove("GRAINNEUKELN_PEAK_DBFS");
    }
    let run = cmd.output().expect("the CLI runs");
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
    let samples: Vec<f64> = bytes[pos + 8..]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0)
        .collect();
    assert!(!samples.is_empty(), "{tag}: empty output");
    let rms = (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt();
    let peak = samples.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
    let _ = std::fs::remove_dir_all(&dir);
    (
        20.0 * rms.log10(),
        20.0 * peak.log10(),
        String::from_utf8_lossy(&run.stderr).into_owned(),
    )
}

#[test]
fn target_dbfs_and_peak_dbfs_environments_change_the_export() {
    let (rms, peak, stderr) = render_levels("default", None, None);
    assert!((rms + 16.0).abs() < 0.2, "default RMS {rms}");
    assert!(peak < -1.0, "default peak {peak}");
    assert!(stderr.is_empty(), "default should not warn: {stderr}");

    let (rms, peak, stderr) = render_levels("target", Some("-6"), None);
    assert!((rms + 6.0).abs() < 0.2, "target -6 RMS {rms}");
    assert!(peak > -4.0 && peak <= -1.0, "target -6 peak {peak}");
    assert!(
        stderr.is_empty(),
        "unlimited target should not warn: {stderr}"
    );

    let (rms, peak, stderr) = render_levels("peak", Some("-6"), Some("-10"));
    assert!(peak <= -9.95, "peak ceiling -10 gave peak {peak}");
    assert!(rms < -6.0, "peak ceiling must hold RMS under -6: {rms}");
    assert!(
        stderr.contains("GRAINNEUKELN_TARGET_DBFS=-6 not reached")
            && stderr.contains("GRAINNEUKELN_PEAK_DBFS=-10"),
        "a capped target must say what limited it: {stderr}"
    );
}

#[test]
fn a_quiet_target_not_capped_by_the_ceiling_does_not_blame_the_ceiling() {
    // target -80 with the default -1 peak is limited by int16 sample flooring, not the ceiling;
    // the note must not claim GRAINNEUKELN_PEAK_DBFS prevented it.
    let (rms, _peak, stderr) = render_levels("quiet", Some("-80"), None);
    assert!(rms <= -70.0, "quiet target rendered near -80 dBFS: {rms}");
    assert!(
        !stderr.contains("not reached") && !stderr.contains("PEAK_DBFS"),
        "uncapped quiet target must not blame the peak ceiling: {stderr}"
    );
}
