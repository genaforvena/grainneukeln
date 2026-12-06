//! Pins centroid and rms of the library mixer to tests/reference/lib_axes_golden.json (raw,
//! rel 1e-4 against librosa 0.11.0). Grains are cut the way the oracle cut them: pydub slices
//! of the fixture by milliseconds, mono, peak-normalised.

use gk_mix::calibrate::calibrate_axis;
use gk_mix::features::{
    hpss_ratio, mono_peak_normalised, rhythm_density, rms_mean, spectral_centroid_mean,
};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/reference/lib_axes_golden.json"
);

#[test]
fn library_axes_match_librosa_golden() {
    let text = std::fs::read_to_string(GOLDEN).expect("lib axes golden is committed");
    let v: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
    let axes: Vec<&str> = v["axes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let ci = axes.iter().position(|a| *a == "centroid").unwrap();
    let ri = axes.iter().position(|a| *a == "rms").unwrap();
    let hi = axes.iter().position(|a| *a == "hpss_ratio").unwrap();
    let di = axes.iter().position(|a| *a == "rhythm_density").unwrap();
    let mut worst_d = 0.0_f64;
    let grains = v["grains"].as_array().unwrap();
    let raw = v["raw"].as_array().unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

    let n = grains.len();
    let mut cols: Vec<Vec<f64>> = vec![Vec::with_capacity(n); axes.len()];
    let mut cache: std::collections::HashMap<String, gk_audio::Audio> = Default::default();
    let mut worst_c = 0.0_f64;
    let mut worst_r = 0.0_f64;
    let mut worst_h = 0.0_f64;
    for (g, row) in grains.iter().zip(raw) {
        let fixture = g["fixture"].as_str().unwrap().to_string();
        let audio = cache.entry(fixture.clone()).or_insert_with(|| {
            gk_audio::read_wav(format!("{root}/{fixture}")).expect("fixture decodes")
        });
        let sr = audio.sample_rate;
        let start = (g["start_ms"].as_u64().unwrap() * sr as u64 / 1000) as usize;
        let len = (g["len_ms"].as_u64().unwrap() * sr as u64 / 1000) as usize;
        let ch = audio.channels as usize;
        let seg = &audio.samples[start * ch..(start + len) * ch];
        let y = mono_peak_normalised(seg, audio.channels);
        let c = spectral_centroid_mean(&y, sr);
        let r = rms_mean(&y);
        let hp = hpss_ratio(&y);
        let dens = rhythm_density(&y, sr);
        let want_c = row[ci].as_f64().unwrap();
        let want_r = row[ri].as_f64().unwrap();
        let want_h = row[hi].as_f64().unwrap();
        let eh = (hp - want_h).abs() / want_h.abs().max(1e-12);
        worst_h = worst_h.max(eh);
        let want_d = row[di].as_f64().unwrap();
        let ed = (dens - want_d).abs() / want_d.abs().max(1e-12);
        worst_d = worst_d.max(ed);
        for (col, val) in cols.iter_mut().zip([c, r, dens, hp]) {
            col.push(val);
        }
        let ec = (c - want_c).abs() / want_c.abs().max(1e-12);
        let er = (r - want_r).abs() / want_r.abs().max(1e-12);
        worst_c = worst_c.max(ec);
        worst_r = worst_r.max(er);
    }
    eprintln!("worst rel err: centroid {worst_c:e}, rms {worst_r:e}, hpss_ratio {worst_h:e}, rhythm_density {worst_d:e}");
    assert!(worst_c <= 1e-4, "centroid worst rel err {worst_c:e}");
    assert!(worst_r <= 1e-4, "rms worst rel err {worst_r:e}");
    assert!(worst_h <= 1e-4, "hpss_ratio worst rel err {worst_h:e}");
    assert!(worst_d <= 1e-4, "rhythm_density worst rel err {worst_d:e}");

    // Rank calibration of the pooled corpus, compared to the golden `calibrated` matrix.
    let calibrated = v["calibrated"].as_array().unwrap();
    let mut worst_cal = 0.0_f64;
    for (a, col) in cols.iter().enumerate() {
        let ranks = calibrate_axis(col);
        for (i, rank) in ranks.iter().enumerate() {
            let want = calibrated[i].as_array().unwrap()[a].as_f64().unwrap();
            worst_cal = worst_cal.max((rank - want).abs());
        }
    }
    eprintln!("calibrated worst abs err {worst_cal:e}");
    assert!(worst_cal <= 1e-12, "calibrated worst abs err {worst_cal:e}");
}
