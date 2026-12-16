//! L2 pre-refactor pins: the mode-to-script table in `docs/language.md` (oracle-verified at
//! 9941ab4, commit a77c8d2; porter reproduced all eight hashes 2026-12-16). No row is
//! byte-identical: amc `q` fills rests and tiles one cycle per beat while the script places
//! only hits in the pattern's own cycle; `poly` draws differ; `rw`'s sliding window is not
//! expressed by `slice|grid|pick`. Before and after L2 both sides must keep these bytes, or
//! the change is a behaviour change and the oracle re-pins deliberately — never edit a hash
//! here to make this pass.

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

fn sole_wav(dir: &Path) -> Vec<u8> {
    let mut wavs: Vec<PathBuf> = read_dir_wavs(dir);
    wavs.sort();
    assert_eq!(wavs.len(), 1, "exactly one WAV in {dir:?}, found {wavs:?}");
    std::fs::read(&wavs[0]).expect("read the rendered WAV")
}

fn read_dir_wavs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).expect("list output dir") {
        let p = e.expect("dir entry").path();
        if p.is_dir() {
            out.extend(read_dir_wavs(&p));
        } else if p.extension().is_some_and(|x| x == "wav") {
            out.push(p);
        }
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn amc_hash(tag: &str, args: &[&str]) -> String {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = workdir(tag);
    let out = Command::new(cli)
        .arg("--seed")
        .arg("7")
        .arg(src())
        .arg(&dir)
        .arg("amc")
        .args(args)
        .output()
        .expect("gk runs");
    assert!(
        out.status.success(),
        "amc {args:?} must run: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let h = sha256_hex(&sole_wav(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    h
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

#[test]
fn rw_amc_and_script_pins() {
    assert_eq!(
        amc_hash("rw-amc", &["m", "rw"]),
        "d82f27d689bcbe8984e566e702f672aabb18a884bd88d835af470e06d1bdff6e"
    );
    assert_eq!(
        script_hash("rw-script", "seed 7 | slice *1 | grid 2 | pick random"),
        "b88b2a522059c2f15266bac9fdbb2478b3a99896821b58b7a00acd52caad754e"
    );
}

#[test]
fn q_pat_and_euclid_pins() {
    assert_eq!(
        amc_hash("qpat-amc", &["m", "q", "pat", "tresillo"]),
        "1bedc02dd0182d36dc6d746f75b5a64ef9c4ea4c991da5955a6c040ae2207dd3"
    );
    assert_eq!(
        script_hash("qpat-script", "seed 7 | grid 1 | pat tresillo | snap"),
        "e9e046ccca86c9cd2efd90559d685a5f28ff18f6aed2f97409a8a75e90b2f70a"
    );
    assert_eq!(
        amc_hash("qek-amc", &["m", "q", "ek", "3", "en", "8"]),
        "23ab9d3a26ce49ac6999ad692d7893bfacf8610be92dd269d15d93907c53b443"
    );
    assert_eq!(
        script_hash("qek-script", "seed 7 | grid 1 | euclid 3 8 | snap"),
        "d1bc3b762cf6697abbf8d213f5179b84b01a2fec73944aec5ab47a42e6f32786"
    );
}

#[test]
fn poly_amc_and_script_pins() {
    assert_eq!(
        amc_hash("poly-amc", &["m", "poly"]),
        "1008b3bc5ff54060566b2155eaea61353a56b58d06c15ab8aa3210c35b44da58"
    );
    assert_eq!(
        script_hash("poly-script", "seed 7 | grid 1 | poly 4 against 3"),
        "566b432534e38d7a8b2973c88663131f955a3521c968ab144455c5134774cceb"
    );
}
