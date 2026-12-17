//! The render summary reads like English: one grain is "1 grain", several are "N grains"
//! (novice PROGRAM #2689).
//!
//! `gk -e 'grid 100000000' sample.wav big.wav` used to print "(1 grains, ...)" right after the
//! script's own note said "1 grain".

use std::path::Path;
use std::process::Command;

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

/// Render `script` over a 1 s silent source and return the stdout line naming the output.
fn summary(script: &str, tag: &str) -> String {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-summary-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 22050);
    let out = dir.join("out.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "{script}: {stderr}");
    stdout
}

#[test]
fn the_render_summary_uses_the_singular_for_one_grain() {
    let out = summary("grid 100000000", "one");
    assert!(
        out.contains("(1 grain,"),
        "one grain must read '1 grain': {out}"
    );
    assert!(
        !out.contains("1 grains"),
        "no '1 grains' in the summary: {out}"
    );
}

#[test]
fn the_render_summary_uses_the_plural_for_many_grains() {
    let out = summary("grid 1", "many");
    assert!(
        out.contains("grains,"),
        "several grains read 'grains': {out}"
    );
    assert!(!out.contains("(1 grain"), "unexpected singular: {out}");
}
