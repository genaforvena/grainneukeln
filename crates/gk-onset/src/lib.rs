//! Onset envelope and tempo estimate for the grainneukeln Rust port (seam 2, first piece).
//!
//! This is a simple, deterministic stand-in for librosa's `onset_strength` + `beat_track`:
//! a half-wave-rectified first difference of log frame energy, and a tempo from the
//! autocorrelation of that envelope with parabolic peak refinement. It is not a beat tracker
//! and it is not bit-identical to librosa.
//!
//! Status: NOT yet passing the seam-2 gate (`tests/reference/seam2_golden.json`, tolerance in
//! `tests/reference/TOLERANCES.md`). On `seam2_click_120bpm_22050.wav` this estimator gives
//! 120.12 BPM against librosa's 117.45 (2.3 % off, gate is 1 %). Its envelope has hop 128, so it
//! does not produce the 517-frame envelope the gate requires. Next: an STFT (n_fft 2048, hop 512)
//! mel onset strength with librosa's framing, then librosa's beat tracker.

/// Analysis frame length in samples.
pub const FRAME: usize = 512;
/// Hop between frames in samples.
pub const HOP: usize = 128;

/// Mono mixdown of interleaved samples (mean over channels).
pub fn mono(samples: &[f32], channels: u16) -> Vec<f32> {
    let ch = usize::from(channels.max(1));
    samples
        .chunks(ch)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect()
}

/// Onset envelope: half-wave-rectified first difference of log frame energy, one value per hop.
/// Returns an empty vector when the input is shorter than one frame.
pub fn onset_envelope(mono: &[f32]) -> Vec<f32> {
    let mut log_energy = Vec::new();
    let mut start = 0;
    while start + FRAME <= mono.len() {
        let sum: f32 = mono[start..start + FRAME].iter().map(|x| x * x).sum();
        log_energy.push((sum / FRAME as f32 + 1e-10).ln());
        start += HOP;
    }
    log_energy
        .windows(2)
        .map(|w| (w[1] - w[0]).max(0.0))
        .collect()
}

/// Normalised autocorrelation of a zero-mean signal at `lag`.
fn norm_autocorr(x: &[f64], lag: usize) -> f64 {
    let n = x.len() - lag;
    let s: f64 = x[..n].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum();
    s / n as f64
}

/// Tempo in BPM from an onset envelope at `sample_rate`, searched within `[min_bpm, max_bpm]`.
/// Returns `None` for an empty, flat or too-short envelope.
pub fn estimate_tempo_bpm(
    env: &[f32],
    sample_rate: u32,
    min_bpm: f64,
    max_bpm: f64,
) -> Option<f64> {
    let fps = f64::from(sample_rate) / HOP as f64;
    // Lags in envelope frames; the shortest lag is the fastest tempo.
    let lo = (60.0 / max_bpm * fps).floor() as usize;
    let hi = (60.0 / min_bpm * fps).ceil() as usize;
    if lo < 2 || env.len() < 2 * hi + 2 {
        return None;
    }
    let mean = env.iter().map(|&v| f64::from(v)).sum::<f64>() / env.len() as f64;
    let x: Vec<f64> = env.iter().map(|&v| f64::from(v) - mean).collect();
    if x.iter().all(|v| v.abs() < 1e-12) {
        return None;
    }
    // Score lags lo-1 ..= hi+1 so the peak at either end can still be interpolated. A periodic
    // click train also correlates at 2x and 1/2x the beat period, so the score is weighted by a
    // log-Gaussian prior centred on 120 BPM with one octave of spread (librosa's default prior).
    let scores: Vec<f64> = (lo - 1..=hi + 1)
        .map(|l| {
            let bpm = 60.0 * fps / l as f64;
            let octaves = (bpm / 120.0).log2();
            norm_autocorr(&x, l) * (-0.5 * octaves * octaves).exp()
        })
        .collect();
    let best = (1..scores.len() - 1).max_by(|&a, &b| scores[a].total_cmp(&scores[b]))?;
    let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
    let denom = a - 2.0 * b + c;
    let offset = if denom.abs() < 1e-12 {
        0.0
    } else {
        0.5 * (a - c) / denom
    };
    let lag = (lo - 1 + best) as f64 + offset;
    Some(60.0 * fps / lag)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Click train: a short decaying 1 kHz burst at every beat of `bpm`.
    fn click_train(bpm: f64, sr: u32, seconds: f64) -> Vec<f32> {
        let n = (f64::from(sr) * seconds) as usize;
        let mut out = vec![0.0f32; n];
        let period = 60.0 / bpm * f64::from(sr);
        let mut k = 0usize;
        loop {
            let start = (k as f64 * period).round() as usize;
            if start >= n {
                break;
            }
            for i in 0..256.min(n - start) {
                let t = i as f64 / f64::from(sr);
                let env = (-(i as f64) / 50.0).exp();
                out[start + i] +=
                    (0.5 * env * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as f32;
            }
            k += 1;
        }
        out
    }

    #[test]
    fn tempo_of_120_bpm_click_train() {
        let sr = 22050;
        let env = onset_envelope(&click_train(120.0, sr, 10.0));
        let bpm = estimate_tempo_bpm(&env, sr, 60.0, 200.0).expect("tempo");
        assert!((bpm - 120.0).abs() < 0.6, "got {bpm}");
    }

    #[test]
    fn tempo_of_90_bpm_click_train() {
        let sr = 44100;
        let env = onset_envelope(&click_train(90.0, sr, 12.0));
        let bpm = estimate_tempo_bpm(&env, sr, 60.0, 200.0).expect("tempo");
        assert!((bpm - 90.0).abs() < 0.6, "got {bpm}");
    }

    #[test]
    fn silence_has_no_tempo() {
        let sr = 22050;
        let env = onset_envelope(&vec![0.0f32; sr as usize * 5]);
        assert_eq!(estimate_tempo_bpm(&env, sr, 60.0, 200.0), None);
    }

    #[test]
    fn short_input_has_empty_envelope() {
        assert!(onset_envelope(&[0.0; 100]).is_empty());
    }

    #[test]
    fn mono_averages_channels() {
        assert_eq!(mono(&[1.0, 3.0, -1.0, 1.0], 2), vec![2.0, 0.0]);
    }
}
