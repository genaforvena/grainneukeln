//! `gk -e SCRIPT SOURCE OUT --dump-grains PATH` writes the edit list as `place_ms source_ms reversed` lines, the
//! same columns the grid modes log, so the script's edit list can be diffed against tests/reference goldens from
//! the release binary (oracle's ask, 2026-12-10). The places are those of gk_lang_pat_golden.tsv (beat 500 ms,
//! source 2000 ms, tresillo), and `backwards` marks every grain reversed.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header), as odd_sources.rs writes.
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

/// Run `gk -e SCRIPT SRC OUT --dump-grains LOG` on a 2-second source and return the dumped lines.
fn dump(script: &str, tag: &str) -> Vec<String> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("grains.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "script {script:?} must run: {:?}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let text = std::fs::read_to_string(&log).expect("the grain log is written");
    let _ = std::fs::remove_dir_all(&dir);
    text.lines().map(str::to_string).collect()
}

#[test]
fn tresillo_dump_has_the_golden_places_and_identity_sources() {
    let lines = dump("grid 1 | pat tresillo", "pat");
    let places: Vec<i64> = lines
        .iter()
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(
        places.first(),
        Some(&0),
        "the first tresillo hit is at 0 ms"
    );
    assert!(
        places.windows(2).all(|w| w[0] <= w[1]),
        "lines are sorted by place"
    );
    for l in &lines {
        let cols: Vec<&str> = l.split(' ').collect();
        assert_eq!(cols.len(), 3, "place source reversed: {l}");
        assert_eq!(
            cols[0], cols[1],
            "identity source: a grain reads its own slot: {l}"
        );
        assert_eq!(cols[2], "0", "no backwards in the script: {l}");
    }
}

#[test]
fn backwards_dump_marks_every_grain_reversed() {
    let lines = dump("grid 1 | pat tresillo | backwards", "back");
    assert!(!lines.is_empty());
    for l in &lines {
        assert!(l.ends_with(" 1"), "every grain is reversed: {l}");
    }
}
