//! Onset envelope and tempo estimate for the grainneukeln Rust port (seam 2, first piece).
//!
//! The onset envelope follows librosa 0.11 `onset_strength` with its defaults (sr as given,
//! n_fft 2048, hop 512, Hann window, centred frames with zero padding, 128 Slaney mel bands up to
//! sr/2, `power_to_db` with ref 1, amin 1e-10, top_db 80, positive first difference over frames,
//! mean over bands, three leading zero frames). It is checked against
//! `tests/reference/seam2_golden.json` ("onset_env", 517 frames) in this crate's tests.
//!
//! The tempo is still a simple autocorrelation estimate, NOT librosa's `beat_track`. It is not
//! passing the seam-2 gate yet (`tests/reference/TOLERANCES.md`, tempo within 1 % of 117.453835).

/// Analysis window / FFT length in samples (librosa `n_fft`).
pub const N_FFT: usize = 2048;
/// Hop between frames in samples (librosa `hop_length`).
pub const HOP: usize = 512;
/// Number of Slaney mel bands (librosa `n_mels`).
pub const N_MELS: usize = 128;

/// Mono mixdown of interleaved samples (mean over channels).
pub fn mono(samples: &[f32], channels: u16) -> Vec<f32> {
    let ch = usize::from(channels.max(1));
    samples
        .chunks(ch)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect()
}

/// In-place iterative radix-2 complex FFT. `re`/`im` length must be a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Slaney mel scale, as librosa uses by default (`htk=False`).
fn hz_to_mel(f: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = 6.4f64.ln() / 27.0;
    if f >= MIN_LOG_HZ {
        min_log_mel + (f / MIN_LOG_HZ).ln() / logstep
    } else {
        f / F_SP
    }
}

fn mel_to_hz(m: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = 6.4f64.ln() / 27.0;
    if m >= min_log_mel {
        MIN_LOG_HZ * (logstep * (m - min_log_mel)).exp()
    } else {
        F_SP * m
    }
}

/// Slaney-normalised mel filterbank, `N_MELS` rows by `N_FFT / 2 + 1` columns (librosa
/// `filters.mel(sr, n_fft, n_mels)` with fmin 0, fmax sr/2).
fn mel_filterbank(sample_rate: u32) -> Vec<Vec<f64>> {
    let sr = f64::from(sample_rate);
    let n_bins = N_FFT / 2 + 1;
    let fft_freqs: Vec<f64> = (0..n_bins).map(|k| k as f64 * sr / N_FFT as f64).collect();
    let (m_lo, m_hi) = (hz_to_mel(0.0), hz_to_mel(sr / 2.0));
    let mel_f: Vec<f64> = (0..N_MELS + 2)
        .map(|i| mel_to_hz(m_lo + (m_hi - m_lo) * i as f64 / (N_MELS + 1) as f64))
        .collect();
    let fdiff: Vec<f64> = mel_f.windows(2).map(|w| w[1] - w[0]).collect();
    (0..N_MELS)
        .map(|i| {
            let enorm = 2.0 / (mel_f[i + 2] - mel_f[i]);
            fft_freqs
                .iter()
                .map(|&f| {
                    let lower = (f - mel_f[i]) / fdiff[i];
                    let upper = (mel_f[i + 2] - f) / fdiff[i + 1];
                    lower.min(upper).max(0.0) * enorm
                })
                .collect()
        })
        .collect()
}

/// librosa-style onset envelope (`onset_strength` defaults) of a mono signal at `sample_rate`.
/// Returns `1 + len / HOP` values, or an empty vector for an empty input.
pub fn onset_envelope(mono: &[f32], sample_rate: u32) -> Vec<f32> {
    if mono.is_empty() {
        return Vec::new();
    }
    let n_frames = 1 + mono.len() / HOP;
    let bins = N_FFT / 2 + 1;
    let window: Vec<f64> = (0..N_FFT)
        .map(|n| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / N_FFT as f64).cos())
        .collect();
    let filters = mel_filterbank(sample_rate);
    let half = (N_FFT / 2) as isize;

    // Mel power per frame, then dB (ref 1, amin 1e-10), then top_db 80 over the whole matrix.
    let mut frames: Vec<Vec<f64>> = Vec::with_capacity(n_frames);
    let mut re = vec![0.0f64; N_FFT];
    let mut im = vec![0.0f64; N_FFT];
    for t in 0..n_frames {
        let centre = (t * HOP) as isize;
        for n in 0..N_FFT {
            // Zero padding at both ends (librosa `center=True`, `pad_mode="constant"`).
            let idx = centre - half + n as isize;
            let x = if idx >= 0 && (idx as usize) < mono.len() {
                f64::from(mono[idx as usize])
            } else {
                0.0
            };
            re[n] = x * window[n];
            im[n] = 0.0;
        }
        fft(&mut re, &mut im);
        let power: Vec<f64> = (0..bins).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
        frames.push(
            filters
                .iter()
                .map(|row| {
                    let p: f64 = row.iter().zip(&power).map(|(w, p)| w * p).sum();
                    10.0 * p.max(1e-10).log10()
                })
                .collect(),
        );
    }
    let top = frames
        .iter()
        .flatten()
        .fold(f64::NEG_INFINITY, |m, &v| m.max(v));
    for v in frames.iter_mut().flatten() {
        *v = v.max(top - 80.0);
    }

    // Positive first difference over frames, mean over bands, then 3 leading zero frames
    // (`lag + n_fft // (2 * hop)`), truncated to the frame count.
    let pad = 1 + N_FFT / (2 * HOP);
    let mut out = vec![0.0f32; n_frames];
    for (j, pair) in frames.windows(2).enumerate() {
        let mean: f64 = pair[0]
            .iter()
            .zip(&pair[1])
            .map(|(prev, next)| (next - prev).max(0.0))
            .sum::<f64>()
            / N_MELS as f64;
        // D[j] = S[j+1] - S[j] lands at index j + pad.
        if j + pad < n_frames {
            out[j + pad] = mean as f32;
        }
    }
    out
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
        let env = onset_envelope(&click_train(120.0, sr, 10.0), sr);
        let bpm = estimate_tempo_bpm(&env, sr, 60.0, 200.0).expect("tempo");
        assert!((bpm - 120.0).abs() < 0.6, "got {bpm}");
    }

    #[test]
    fn tempo_of_90_bpm_click_train() {
        let sr = 44100;
        let env = onset_envelope(&click_train(90.0, sr, 12.0), sr);
        let bpm = estimate_tempo_bpm(&env, sr, 60.0, 200.0).expect("tempo");
        assert!((bpm - 90.0).abs() < 0.6, "got {bpm}");
    }

    #[test]
    fn silence_has_no_tempo() {
        let sr = 22050;
        let env = onset_envelope(&vec![0.0f32; sr as usize * 5], sr);
        assert_eq!(estimate_tempo_bpm(&env, sr, 60.0, 200.0), None);
    }

    #[test]
    fn empty_input_has_empty_envelope() {
        assert!(onset_envelope(&[], 22050).is_empty());
    }

    #[test]
    fn mono_averages_channels() {
        assert_eq!(mono(&[1.0, 3.0, -1.0, 1.0], 2), vec![2.0, 0.0]);
    }

    /// Golden onset envelope from librosa 0.11 on the committed seam-2 clip (`seam2_golden.json`).
    fn golden_onset_env() -> Vec<f32> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_golden.json"
        );
        let text = std::fs::read_to_string(path).expect("golden json");
        let key = text.find("\"onset_env\"").expect("onset_env key");
        let open = key + text[key..].find('[').expect("array open");
        let close = open + text[open..].find(']').expect("array close");
        text[open + 1..close]
            .split(',')
            .map(|v| v.trim().parse::<f32>().expect("float"))
            .collect()
    }

    #[test]
    fn onset_envelope_matches_librosa_golden() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_click_120bpm_22050.wav"
        );
        let audio = gk_audio::read_wav(path).expect("wav");
        let mono = mono(&audio.samples, audio.channels);
        let ours = onset_envelope(&mono, audio.sample_rate);
        let golden = golden_onset_env();
        assert_eq!(ours.len(), 517);
        assert_eq!(golden.len(), 517);
        let max_ours = ours.iter().cloned().fold(0.0f32, f32::max);
        let max_gold = golden.iter().cloned().fold(0.0f32, f32::max);
        let a: Vec<f32> = ours.iter().map(|v| v / max_ours).collect();
        let b: Vec<f32> = golden.iter().map(|v| v / max_gold).collect();
        let n = a.len() as f32;
        let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
        let cov: f32 = a.iter().zip(&b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f32 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f32 = b.iter().map(|y| (y - mb).powi(2)).sum();
        let pearson = cov / (va * vb).sqrt();
        let max_diff = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max);
        assert!(pearson >= 0.99, "pearson {pearson}");
        assert!(max_diff <= 0.02, "max diff {max_diff}");
    }
}
