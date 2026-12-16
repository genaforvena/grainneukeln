//! Script pins for the mode-to-script table in `docs/language.md`. Exact bytes for the rows that
//! do not pass through the phase vocoder; the two `snap` rows ring the vocoder (`gk-stretch`),
//! whose f64/f32 libm calls differ by ULPs between platforms, so they pin exact frame count and
//! samples within the seam-6 bound of 4 LSB against `tests/reference/lang_mode_pins/`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/seam2_click_120bpm_22050.wav")
}

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gk-lang-mode-pins-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp output dir");
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn script_hash(tag: &str, script: &str) -> String {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir(tag);
    let target = dir.join("o.wav");
    let out = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(src())
        .arg(&target)
        .output()
        .expect("gk runs");
    assert!(
        out.status.success(),
        "script {script:?} must run: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    // `-e` writes o.wav beside o.mp3; its name is fixed by the OUT argument.
    let h = sha256_hex(&std::fs::read(&target).expect("read the rendered WAV"));
    let _ = std::fs::remove_dir_all(&dir);
    h
}

/// Render a script and return its WAV samples (mono 16-bit in these rows).
fn script_wav(tag: &str, script: &str) -> Vec<i16> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir(tag);
    let target = dir.join("o.wav");
    let out = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(src())
        .arg(&target)
        .output()
        .expect("gk runs");
    assert!(
        out.status.success(),
        "script {script:?} must run: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let audio = gk_audio::read_wav(&target).expect("read the rendered WAV");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(audio.channels, 1, "pin rows render mono");
    audio
        .samples
        .iter()
        .map(|&s| (s * 32768.0).round() as i16)
        .collect()
}

/// The vocoder rows: exact frame count, samples within 4 LSB (the seam-6 bound) of the golden.
fn assert_close_to_golden(tag: &str, script: &str, golden: &str) {
    let got = script_wav(tag, script);
    let want_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/lang_mode_pins")
        .join(golden);
    let want_audio = gk_audio::read_wav(&want_path).expect("read the golden WAV");
    let want: Vec<i16> = want_audio
        .samples
        .iter()
        .map(|&s| (s * 32768.0).round() as i16)
        .collect();
    assert_eq!(got.len(), want.len(), "{script:?}: frame count");
    let max = got
        .iter()
        .zip(&want)
        .map(|(a, b)| i32::from(*a).abs_diff(i32::from(*b)))
        .max()
        .unwrap_or(0);
    assert!(
        max <= 4,
        "{script:?}: max abs diff {max} LSB > 4 (golden {golden})"
    );
}

#[test]
fn rw_script_pin() {
    assert_eq!(
        script_hash("rw-script", "seed 7 | slice *1 | grid 2 | pick random"),
        "b88b2a522059c2f15266bac9fdbb2478b3a99896821b58b7a00acd52caad754e"
    );
}

#[test]
fn q_pat_and_euclid_pins() {
    assert_close_to_golden(
        "qpat-script",
        "seed 7 | grid 1 | pat tresillo | snap",
        "pat_snap_script.wav",
    );
    assert_close_to_golden(
        "qek-script",
        "seed 7 | grid 1 | euclid 3 8 | snap",
        "euclid_snap_script.wav",
    );
}

#[test]
fn poly_script_pin() {
    assert_eq!(
        script_hash("poly-script", "seed 7 | grid 1 | poly 4 against 3"),
        "566b432534e38d7a8b2973c88663131f955a3521c968ab144455c5134774cceb"
    );
}
