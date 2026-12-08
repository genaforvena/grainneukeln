//! A plain `amc` run writes its MP3 next to the WAV with the same stem, as Python's `_save_mix` does
//! (`cutter/sample_cut_tool.py`, `mp3_export_kwargs`: 320k). Uxn tick files keep WAV only (row 109).

use std::path::Path;
use std::process::Command;

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-plain-mp3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("output dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn plain_amc_writes_an_mp3_beside_the_wav() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/float32_mono_44100.wav"
    );
    let dir = scratch("plain");
    let out = Command::new(env!("CARGO_BIN_EXE_grainneukeln-cli"))
        .args(["--seed", "0", source])
        .arg(&dir)
        .arg("amc m rw l 120 w 2 env 8 rv 0 seed 0")
        .output()
        .expect("run the CLI");
    assert!(out.status.success(), "CLI failed: {out:?}");
    let files = names(&dir);
    let wav = files.iter().find(|f| f.ends_with(".wav")).expect("a WAV");
    let stem = wav.trim_end_matches(".wav");
    let mp3 = format!("{stem}.mp3");
    assert!(files.contains(&mp3), "no {mp3} beside {wav}: {files:?}");
    let bytes = std::fs::read(dir.join(&mp3)).expect("read mp3");
    assert!(
        bytes.len() > 1000,
        "MP3 is implausibly small: {} bytes",
        bytes.len()
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(".mp3"),
        "stdout does not name the MP3: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
