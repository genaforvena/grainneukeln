//! Time stretch for the grainneukeln Rust port (seam 5 of docs/rust-port.md, "time stretch").
//!
//! Reproduces `librosa.effects.time_stretch(y, rate=r)` from librosa 0.11 with its defaults:
//! STFT with n_fft 2048, hop 512, periodic Hann window, `center=True` with zero padding, the
//! phase vocoder (`librosa.phase_vocoder`), then ISTFT with `length = round(len(y) / rate)`.
//! The golden lives in `tests/reference/timestretch/` and the tolerances in
//! `tests/reference/TOLERANCES.md` ("Seam 5"). Both are oracle's; do not loosen them here.
//!
//! The FFT is a plain radix-2 implementation so the crate adds no dependency.

use gk_audio::Audio;
use std::f64::consts::PI;

/// librosa default `n_fft` pinned by the golden generator.
pub const N_FFT: usize = 2048;
/// librosa default `hop_length` pinned by the golden generator (n_fft / 4).
pub const HOP: usize = 512;
const BINS: usize = N_FFT / 2 + 1;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    fn angle(self) -> f64 {
        self.im.atan2(self.re)
    }
}

/// In-place iterative radix-2 FFT. `buf.len()` must be a power of two. `inverse` uses the
/// positive exponent and no scaling (the caller divides by n).
fn fft_in_place(buf: &mut [C], inverse: bool) {
    let n = buf.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let tw: Vec<C> = (0..n / 2)
        .map(|k| {
            let (s, c) = (sign * 2.0 * PI * k as f64 / n as f64).sin_cos();
            C { re: c, im: s }
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let stride = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..half {
                let w = tw[k * stride];
                let a = buf[start + k];
                let b = buf[start + k + half];
                let t = C {
                    re: w.re * b.re - w.im * b.im,
                    im: w.re * b.im + w.im * b.re,
                };
                buf[start + k] = C {
                    re: a.re + t.re,
                    im: a.im + t.im,
                };
                buf[start + k + half] = C {
                    re: a.re - t.re,
                    im: a.im - t.im,
                };
            }
        }
        len <<= 1;
    }
}

/// Periodic Hann window (scipy `get_window("hann", n, fftbins=True)`).
fn hann() -> Vec<f64> {
    (0..N_FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / N_FFT as f64).cos())
        .collect()
}

/// librosa `stft(y, n_fft, hop, window="hann", center=True, pad_mode="constant")`:
/// returns `n_frames` rows of `BINS` complex values.
fn stft(y: &[f64]) -> Vec<Vec<C>> {
    let pad = N_FFT / 2;
    let mut padded = vec![0.0f64; y.len() + 2 * pad];
    padded[pad..pad + y.len()].copy_from_slice(y);
    let n_frames = 1 + (padded.len() - N_FFT) / HOP;
    let w = hann();
    (0..n_frames)
        .map(|t| {
            let mut buf: Vec<C> = (0..N_FFT)
                .map(|i| C {
                    re: padded[t * HOP + i] * w[i],
                    im: 0.0,
                })
                .collect();
            fft_in_place(&mut buf, false);
            buf.truncate(BINS);
            // librosa returns complex64 for float32 input.
            buf.iter()
                .map(|c| C {
                    re: c.re as f32 as f64,
                    im: c.im as f32 as f64,
                })
                .collect()
        })
        .collect()
}

/// librosa `phase_vocoder(D, rate, hop_length=HOP)`.
fn phase_vocoder(d: &[Vec<C>], rate: f64) -> Vec<Vec<C>> {
    let n_frames = d.len();
    if n_frames == 0 {
        return Vec::new();
    }
    let steps = (n_frames as f64 / rate).ceil() as usize;
    // np.linspace(0, pi * hop, BINS): expected phase advance per bin.
    let phi: Vec<f64> = (0..BINS)
        .map(|k| k as f64 * (PI * HOP as f64) / (BINS - 1) as f64)
        .collect();
    let zero = C::default();
    let mut phase: Vec<f64> = d[0].iter().map(|c| c.angle() as f32 as f64).collect();
    let mut out = Vec::with_capacity(steps);
    for i in 0..steps {
        let step = i as f64 * rate;
        let idx = step.floor() as usize;
        let alpha = step - step.floor();
        let mut col = vec![C::default(); BINS];
        for k in 0..BINS {
            let c0 = d[idx][k];
            let c1 = if idx + 1 < n_frames {
                d[idx + 1][k]
            } else {
                zero
            };
            let mag = (1.0 - alpha) * c0.abs() + alpha * c1.abs();
            col[k] = C {
                re: mag * phase[k].cos(),
                im: mag * phase[k].sin(),
            };
            let mut dphase = (c1.angle() as f32 as f64) - (c0.angle() as f32 as f64) - phi[k];
            dphase -= 2.0 * PI * (dphase / (2.0 * PI)).round_ties_even();
            phase[k] = (phase[k] + phi[k] + dphase) as f32 as f64;
        }
        out.push(col);
    }
    out
}

/// One frame of librosa's `ifft(...).real` for a half spectrum: Hermitian extension, DC and
/// Nyquist imaginary parts dropped (as `numpy.fft.irfft` does).
fn irfft(frame: &[C]) -> Vec<f64> {
    let mut buf = vec![C::default(); N_FFT];
    for k in 0..BINS {
        let mut c = frame[k];
        if k == 0 || k == N_FFT / 2 {
            c.im = 0.0;
        }
        buf[k] = c;
        if k > 0 && k < N_FFT / 2 {
            buf[N_FFT - k] = C {
                re: c.re,
                im: -c.im,
            };
        }
    }
    fft_in_place(&mut buf, true);
    buf.iter().map(|c| c.re / N_FFT as f64).collect()
}

/// librosa `istft(S, hop, window="hann", center=True, length=length)`.
fn istft(frames: &[Vec<C>], length: usize) -> Vec<f64> {
    let n_frames = frames.len();
    if n_frames == 0 {
        return vec![0.0; length];
    }
    let w = hann();
    let exp_len = N_FFT + HOP * (n_frames - 1);
    let mut y = vec![0.0f64; exp_len];
    let mut wsq = vec![0.0f64; exp_len];
    for (t, f) in frames.iter().enumerate() {
        let x = irfft(f);
        for i in 0..N_FFT {
            y[t * HOP + i] += w[i] * x[i];
            wsq[t * HOP + i] += w[i] * w[i];
        }
    }
    for i in 0..exp_len {
        if wsq[i] > f64::MIN_POSITIVE {
            y[i] /= wsq[i];
        }
    }
    // center=True: drop n_fft/2 leading samples, then fix_length (zero pad or trim).
    let start = N_FFT / 2;
    (0..length)
        .map(|j| y.get(start + j).copied().unwrap_or(0.0))
        .collect()
}

/// Stretch one channel. `rate > 1` shortens, `rate < 1` lengthens. Output length is
/// `round(len / rate)` (round half to even, as Python's `round`).
pub fn time_stretch_channel(y: &[f32], rate: f64) -> Result<Vec<f32>, &'static str> {
    if !(rate.is_finite() && rate > 0.0) {
        return Err("time-stretch rate must be finite and > 0");
    }
    let x: Vec<f64> = y.iter().map(|&v| v as f64).collect();
    let out_len = (x.len() as f64 / rate).round_ties_even() as usize;
    let spec = stft(&x);
    let stretched = phase_vocoder(&spec, rate);
    Ok(istft(&stretched, out_len)
        .into_iter()
        .map(|v| v as f32)
        .collect())
}

/// Stretch interleaved audio. Each channel is stretched independently (the Python
/// `change_audioseg_tempo` does the same, one librosa call per channel).
pub fn time_stretch(audio: &Audio, rate: f64) -> Result<Audio, &'static str> {
    let ch = audio.channels as usize;
    if ch == 0 {
        return Err("no channels");
    }
    let frames = audio.frames();
    let mut per_channel = Vec::with_capacity(ch);
    for c in 0..ch {
        let mono: Vec<f32> = (0..frames).map(|f| audio.samples[f * ch + c]).collect();
        per_channel.push(time_stretch_channel(&mono, rate)?);
    }
    let out_frames = per_channel[0].len();
    let mut samples = vec![0.0f32; out_frames * ch];
    for (c, mono) in per_channel.iter().enumerate() {
        for (f, v) in mono.iter().enumerate() {
            samples[f * ch + c] = *v;
        }
    }
    Ok(Audio {
        samples,
        channels: audio.channels,
        sample_rate: audio.sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> String {
        format!(
            "{}/../../tests/reference/timestretch/{name}",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    fn check_case(input: &str, expected: &str, rate: f64) {
        let src = gk_audio::read_wav(golden(input)).expect("golden input");
        let want = gk_audio::read_wav(golden(expected)).expect("golden stretch");
        assert_eq!(src.channels, 1);
        assert_eq!(want.channels, 1);
        let got = time_stretch_channel(&src.samples, rate).expect("stretch");
        assert_eq!(got.len(), want.samples.len(), "{expected}: length");
        let max_diff = got
            .iter()
            .zip(&want.samples)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_diff <= 1e-4,
            "{expected}: max_abs_diff {max_diff} > 1e-4"
        );
    }

    #[test]
    fn fft_matches_naive_dft() {
        let n = 16;
        let x: Vec<C> = (0..n)
            .map(|i| C {
                re: (i as f64 * 0.7).sin(),
                im: (i as f64 * 0.3).cos(),
            })
            .collect();
        let mut buf = x.clone();
        fft_in_place(&mut buf, false);
        for (k, got) in buf.iter().enumerate() {
            let (mut re, mut im) = (0.0, 0.0);
            for (t, c) in x.iter().enumerate() {
                let ang = -2.0 * PI * (k * t) as f64 / n as f64;
                re += c.re * ang.cos() - c.im * ang.sin();
                im += c.re * ang.sin() + c.im * ang.cos();
            }
            assert!((got.re - re).abs() < 1e-9 && (got.im - im).abs() < 1e-9);
        }
    }

    #[test]
    fn rate_one_reconstructs_input() {
        let x: Vec<f32> = (0..5000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let y = time_stretch_channel(&x, 1.0).unwrap();
        assert_eq!(y.len(), x.len());
        let max_diff = x
            .iter()
            .zip(&y)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff < 1e-3, "identity max diff {max_diff}");
    }

    #[test]
    fn rejects_bad_rate() {
        assert!(time_stretch_channel(&[0.0; 10], 0.0).is_err());
        assert!(time_stretch_channel(&[0.0; 10], f64::NAN).is_err());
    }

    #[test]
    fn sine_rate_half_matches_golden() {
        check_case(
            "input_sine440_1s_44100.wav",
            "stretch_sine440_1s_rate0.5.wav",
            0.5,
        );
    }

    #[test]
    fn sine_rate_two_matches_golden() {
        check_case(
            "input_sine440_1s_44100.wav",
            "stretch_sine440_1s_rate2.wav",
            2.0,
        );
    }

    #[test]
    fn grain_rate_half_matches_golden() {
        check_case(
            "input_grain120ms_44100.wav",
            "stretch_grain120ms_rate0.5.wav",
            0.5,
        );
    }

    #[test]
    fn grain_rate_two_matches_golden() {
        check_case(
            "input_grain120ms_44100.wav",
            "stretch_grain120ms_rate2.wav",
            2.0,
        );
    }
}
