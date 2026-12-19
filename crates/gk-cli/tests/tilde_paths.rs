//! A quoted `~/...` path is expanded to the home folder (novice PROGRAM #2827: gk used to take
//! `~/x.wav` literally, so OUT silently created a folder named `~` in the current directory).

use std::path::{Path, PathBuf};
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

#[test]
fn quoted_tilde_source_out_and_grain_log_use_the_home_folder() {
    let base: PathBuf = std::env::temp_dir().join(format!("gk-tilde-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let home = base.join("home");
    let work = base.join("work");
    std::fs::create_dir_all(&home).expect("home dir");
    std::fs::create_dir_all(&work).expect("work dir");
    write_silent_wav(&home.join("src.wav"), 44100);

    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&work)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .args([
            "-e",
            "grid 2",
            "~/src.wav",
            "~/take.wav",
            "--dump-grains",
            "~/grains.tsv",
        ])
        .output()
        .expect("the CLI runs");
    assert!(run.status.success(), "run: {run:?}");
    assert!(home.join("take.wav").exists(), "OUT expanded into home");
    assert!(home.join("take.mp3").exists(), "MP3 beside it in home");
    assert!(home.join("grains.tsv").exists(), "grain log expanded");
    assert!(
        !work.join("~").exists(),
        "no literal ~ folder is created in the working directory"
    );
    let second = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&work)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .args(["-e", "grid 2", "~/src.wav", "~//take2.wav"])
        .output()
        .expect("the CLI runs");
    assert!(second.status.success(), "run: {second:?}");
    assert!(
        home.join("take2.wav").exists(),
        "~// is HOME/, not the filesystem root"
    );
    let _ = std::fs::remove_dir_all(&base);
}
