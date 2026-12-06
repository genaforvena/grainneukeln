//! Library-mixer axes, part 1: spectral centroid and RMS of one grain (Python
//! `automixer.features.measure_grain`, librosa 0.11 defaults).
//!
//! The grain is reduced to mono and peak-normalised first (`_to_mono_float`), then:
//! - `centroid`: mean over frames of the magnitude-weighted mean frequency of
//!   `|stft|` (n_fft 2048, hop 512, periodic Hann, centre pad with zeros).
//! - `rms`: mean over frames of `sqrt(mean(x^2))` over each 2048-sample frame (no window,
//!   same framing and zero centre pad).
//!
//! The FFT is an in-crate radix-2 transform: no dependency is added for it.

use std::f64::consts::PI;

pub const N_FFT: usize = 2048;
pub const HOP: usize = 512;
/// Median-filter length of librosa `hpss` (kernel_size default).
const KERNEL: usize = 31;
/// numpy/librosa `util.tiny` for float32: the smallest positive normal.
const TINY: f64 = 1.175_494_4e-38;

/// Interleaved samples to mono (mean over channels), then divided by the peak.
/// A silent input stays silent. Matches `_to_mono_float` for mono and stereo.
pub fn mono_peak_normalised(samples: &[f32], channels: u16) -> Vec<f64> {
    let ch = channels.max(1) as usize;
    let mut mono: Vec<f64> = samples
        .chunks(ch)
        .map(|c| c.iter().map(|&s| s as f64).sum::<f64>() / c.len() as f64)
        .collect();
    let peak = mono.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
    if peak > 0.0 {
        for v in &mut mono {
            *v /= peak;
        }
    }
    mono
}

/// Zero-pad by `N_FFT / 2` on both sides (librosa `center=True, pad_mode="constant"`).
fn centre_pad(y: &[f64]) -> Vec<f64> {
    let p = N_FFT / 2;
    let mut out = vec![0.0; y.len() + 2 * p];
    out[p..p + y.len()].copy_from_slice(y);
    out
}

/// Number of frames librosa produces for a centre-padded signal of `padded_len` samples.
fn n_frames(padded_len: usize) -> usize {
    if padded_len < N_FFT {
        0
    } else {
        1 + (padded_len - N_FFT) / HOP
    }
}

/// In-place iterative radix-2 complex FFT. `re.len()` must be a power of two.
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
        let ang = -2.0 * PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0_f64, 0.0_f64);
            for k in 0..len / 2 {
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

/// Periodic Hann window of length `N_FFT` (scipy `get_window("hann", fftbins=True)`).
fn hann() -> Vec<f64> {
    (0..N_FFT)
        .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f64 / N_FFT as f64).cos())
        .collect()
}

/// STFT of a centre-padded signal (librosa `stft`, periodic Hann, n_fft 2048, hop 512).
/// Returns `(re, im)`, each `frames x (N_FFT/2 + 1)`.
fn stft_centre(y: &[f64]) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    let padded = centre_pad(y);
    let frames = n_frames(padded.len());
    let win = hann();
    let bins = N_FFT / 2 + 1;
    let mut out_re = Vec::with_capacity(frames);
    let mut out_im = Vec::with_capacity(frames);
    for t in 0..frames {
        let off = t * HOP;
        let mut re: Vec<f64> = (0..N_FFT).map(|n| padded[off + n] * win[n]).collect();
        let mut im = vec![0.0; N_FFT];
        fft(&mut re, &mut im);
        re.truncate(bins);
        im.truncate(bins);
        out_re.push(re);
        out_im.push(im);
    }
    (out_re, out_im)
}

/// Mean spectral centroid in Hz (librosa `spectral_centroid`, then `np.mean`).
pub fn spectral_centroid_mean(y: &[f64], sr: u32) -> f64 {
    let (re, im) = stft_centre(y);
    if re.is_empty() {
        return 0.0;
    }
    let total: f64 = re
        .iter()
        .zip(&im)
        .map(|(fr, fi)| {
            let (mut num, mut den) = (0.0, 0.0);
            for k in 0..fr.len() {
                let mag = (fr[k] * fr[k] + fi[k] * fi[k]).sqrt();
                num += k as f64 * sr as f64 / N_FFT as f64 * mag;
                den += mag;
            }
            num / (den + TINY)
        })
        .sum();
    total / re.len() as f64
}

/// Index with scipy `mode="reflect"` (d c b a | a b c d | d c b a) for a length-`n` axis.
fn reflect(i: isize, n: usize) -> usize {
    let n = n as isize;
    let mut i = i;
    loop {
        if i < 0 {
            i = -i - 1;
        } else if i >= n {
            i = 2 * n - i - 1;
        } else {
            return i as usize;
        }
    }
}

/// Median of a window of `KERNEL` values centred on index `c` along an axis of length `n`,
/// read through `at` (scipy `median_filter(size=KERNEL, mode="reflect")`).
fn median_at(c: usize, n: usize, at: impl Fn(usize) -> f64) -> f64 {
    let half = (KERNEL / 2) as isize;
    let mut w: Vec<f64> = (-half..=half)
        .map(|d| at(reflect(c as isize + d, n)))
        .collect();
    w.sort_by(|a, b| a.partial_cmp(b).expect("finite magnitudes"));
    w[w.len() / 2]
}

/// Soft mask `X^p / (X^p + R^p)` with librosa's `split_zeros` rule (both zero: 0.5).
fn softmask(x: f64, r: f64, power: f64) -> f64 {
    let z = x.max(r);
    if z < f32::MIN_POSITIVE as f64 {
        return 0.5;
    }
    let a = (x / z).powf(power);
    let b = (r / z).powf(power);
    a / (a + b)
}

/// Inverse STFT of the centre-padded frames, trimmed to `length` (librosa `istft`,
/// `center=True`, `length=length`): irfft per frame, Hann synthesis, overlap-add, divide by the
/// summed squared window.
fn istft(re: &[Vec<f64>], im: &[Vec<f64>], length: usize) -> Vec<f64> {
    let n_frames = re.len().min((length + 2 * (N_FFT / 2)).div_ceil(HOP));
    let win = hann();
    let buf_len = N_FFT + HOP * n_frames.saturating_sub(1);
    let mut y = vec![0.0; buf_len];
    let mut ssq = vec![0.0; buf_len];
    let half = N_FFT / 2;
    for t in 0..n_frames {
        // Full Hermitian spectrum; irfft drops the imaginary part of DC and Nyquist.
        let mut fr = vec![0.0; N_FFT];
        let mut fi = vec![0.0; N_FFT];
        for k in 0..=half {
            fr[k] = re[t][k];
            fi[k] = -im[t][k]; // conjugate, so one forward FFT gives the inverse
        }
        for k in 1..half {
            fr[N_FFT - k] = re[t][k];
            fi[N_FFT - k] = im[t][k];
        }
        fi[0] = 0.0;
        fi[half] = 0.0;
        fft(&mut fr, &mut fi);
        for n in 0..N_FFT {
            let v = fr[n] / N_FFT as f64 * win[n];
            y[t * HOP + n] += v;
            ssq[t * HOP + n] += win[n] * win[n];
        }
    }
    (0..length)
        .map(|i| {
            let j = i + half;
            if j < buf_len && ssq[j] > f32::MIN_POSITIVE as f64 {
                y[j] / ssq[j]
            } else {
                0.0
            }
        })
        .collect()
}

/// Onsets per second within the grain (`len(onset_detect(y, sr)) / duration`), with the
/// librosa-default onset detector of `gk-onset`.
pub fn rhythm_density(y: &[f64], sr: u32) -> f64 {
    let dur = y.len() as f64 / sr as f64;
    if dur <= 0.0 {
        return 0.0;
    }
    let mono: Vec<f32> = y.iter().map(|&v| v as f32).collect();
    gk_onset::detect::onset_detect_times_s(&mono, sr).len() as f64 / dur
}

/// Percussive-energy fraction of one grain (`automixer.features.measure_grain` `hpss_ratio`):
/// librosa `effects.hpss(y)` with its defaults (kernel 31, power 2, margin 1), then
/// `sum(p^2) / (sum(h^2) + sum(p^2))`.
pub fn hpss_ratio(y: &[f64]) -> f64 {
    let (re, im) = stft_centre(y);
    let frames = re.len();
    if frames == 0 {
        return 0.0;
    }
    let bins = re[0].len();
    let mag: Vec<Vec<f64>> = (0..frames)
        .map(|t| {
            (0..bins)
                .map(|k| (re[t][k] * re[t][k] + im[t][k] * im[t][k]).sqrt())
                .collect()
        })
        .collect();
    // Harmonic: median over time (kernel along frames). Percussive: median over frequency.
    let harm: Vec<Vec<f64>> = (0..frames)
        .map(|t| {
            (0..bins)
                .map(|k| median_at(t, frames, |u| mag[u][k]))
                .collect()
        })
        .collect();
    let perc: Vec<Vec<f64>> = (0..frames)
        .map(|t| {
            (0..bins)
                .map(|k| median_at(k, bins, |v| mag[t][v]))
                .collect()
        })
        .collect();
    let mut h_re = vec![vec![0.0; bins]; frames];
    let mut h_im = vec![vec![0.0; bins]; frames];
    let mut p_re = vec![vec![0.0; bins]; frames];
    let mut p_im = vec![vec![0.0; bins]; frames];
    for t in 0..frames {
        for k in 0..bins {
            let mh = softmask(harm[t][k], perc[t][k], 2.0);
            let mp = softmask(perc[t][k], harm[t][k], 2.0);
            h_re[t][k] = re[t][k] * mh;
            h_im[t][k] = im[t][k] * mh;
            p_re[t][k] = re[t][k] * mp;
            p_im[t][k] = im[t][k] * mp;
        }
    }
    let len = y.len();
    let h = istft(&h_re, &h_im, len);
    let p = istft(&p_re, &p_im, len);
    let h_energy: f64 = h.iter().map(|v| v * v).sum();
    let p_energy: f64 = p.iter().map(|v| v * v).sum();
    let total = h_energy + p_energy;
    if total > 0.0 {
        p_energy / total
    } else {
        0.0
    }
}

/// Mean RMS over frames (librosa `rms`: unwindowed frames, `sqrt(mean(x^2))`).
pub fn rms_mean(y: &[f64]) -> f64 {
    let padded = centre_pad(y);
    let frames = n_frames(padded.len());
    if frames == 0 {
        return 0.0;
    }
    let total: f64 = (0..frames)
        .map(|t| {
            let off = t * HOP;
            let ss: f64 = padded[off..off + N_FFT].iter().map(|v| v * v).sum();
            (ss / N_FFT as f64).sqrt()
        })
        .sum();
    total / frames as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_centroid_is_its_frequency() {
        let sr = 22050;
        let f = 1000.0;
        let y: Vec<f64> = (0..8192)
            .map(|n| (2.0 * PI * f * n as f64 / sr as f64).sin())
            .collect();
        let c = spectral_centroid_mean(&y, sr);
        // Zero-padded edge frames pull the mean a little off the tone frequency.
        assert!((c - f).abs() < 60.0, "centroid {c}");
    }

    #[test]
    fn silence_is_zero() {
        let y = vec![0.0; 5000];
        assert_eq!(spectral_centroid_mean(&y, 44100), 0.0);
        assert_eq!(rms_mean(&y), 0.0);
    }

    #[test]
    fn rms_of_full_scale_square_is_one() {
        let y: Vec<f64> = (0..4096)
            .map(|n| if n % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        // Zero-padded edge frames lower the mean; the interior frames are exactly 1.
        let r = rms_mean(&y);
        assert!(r > 0.9 && r <= 1.0, "rms {r}");
    }

    #[test]
    fn peak_normalise_scales_to_one() {
        let y = mono_peak_normalised(&[0.25, -0.5, 0.5, -0.25], 1);
        assert_eq!(y, vec![0.5, -1.0, 1.0, -0.5]);
    }
}
