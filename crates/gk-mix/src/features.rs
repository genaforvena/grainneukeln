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

/// Mean spectral centroid in Hz (librosa `spectral_centroid`, then `np.mean`).
pub fn spectral_centroid_mean(y: &[f64], sr: u32) -> f64 {
    let padded = centre_pad(y);
    let frames = n_frames(padded.len());
    if frames == 0 {
        return 0.0;
    }
    let win = hann();
    let bins = N_FFT / 2 + 1;
    let mut total = 0.0;
    let mut re = vec![0.0; N_FFT];
    let mut im = vec![0.0; N_FFT];
    for t in 0..frames {
        let off = t * HOP;
        for n in 0..N_FFT {
            re[n] = padded[off + n] * win[n];
            im[n] = 0.0;
        }
        fft(&mut re, &mut im);
        let (mut num, mut den) = (0.0, 0.0);
        for k in 0..bins {
            let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
            let freq = k as f64 * sr as f64 / N_FFT as f64;
            num += freq * mag;
            den += mag;
        }
        total += num / (den + TINY);
    }
    total / frames as f64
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
