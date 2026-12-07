//! Export loudness gain against the Python reference (`tests/reference/loudness_golden.tsv`, written by
//! `tests/reference/make_loudness_reference.py` from `cutter/sample_cut_tool.py` `normalize_loudness`).
//!
//! Compares the gain decision in dB, not the output bytes: pydub rounds the gained int16 samples, which
//! the Rust gain does not model (see docs/parity-matrix.md, "Loudness normalisation on export").
//! Tolerance fixed before the first run: 1e-6 dB. "none" in the golden means Python returned the
//! segment untouched (silence), and Rust must return no gain.

use gk_audio::loudness::{normalize_gain_db, PEAK_DBFS, TARGET_DBFS};

const TOLERANCE_DB: f64 = 1e-6;

#[test]
fn gain_decision_matches_python_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/loudness_golden.tsv"))
        .expect("loudness golden is committed");
    let mut cases = 0;
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let mut cols = line.split('\t');
        let name = cols.next().unwrap();
        let want = cols.next().expect("gain column");
        let samples: Vec<f32> = cols
            .next()
            .expect("samples column")
            .split(',')
            .map(|v| v.parse::<i32>().expect("int16 sample") as f32 / 32768.0)
            .collect();
        let got = normalize_gain_db(&samples, TARGET_DBFS, PEAK_DBFS);
        match (want, got) {
            ("none", None) => {}
            (w, Some(g)) => {
                let w: f64 = w.parse().expect("gain_db");
                assert!(
                    (g - w).abs() <= TOLERANCE_DB,
                    "{name}: rust gain {g} dB, python {w} dB (diff {})",
                    (g - w).abs()
                );
            }
            (w, g) => panic!("{name}: python {w}, rust {g:?}"),
        }
        cases += 1;
    }
    assert_eq!(cases, 7, "golden has all seven cases");
}
