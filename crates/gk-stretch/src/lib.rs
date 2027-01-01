//! Time stretch for the grainneukeln Rust port (seam 5 of docs/rust-port.md, "time stretch").
//!
//! Reproduces `librosa.effects.time_stretch(y, rate=r)` from librosa 0.11 with its defaults:
//! STFT with n_fft 2048, hop 512, periodic Hann window, `center=True` with zero padding, the
//! phase vocoder (`librosa.phase_vocoder`), then ISTFT with `length = round(len(y) / rate)`.
//! The golden lives in `tests/reference/timestretch/` and the tolerances in
//! `tests/reference/TOLERANCES.md` ("Seam 5"). Both are oracle's; do not loosen them here.
//!
//!
//! Why the f32 accumulator matters (measured 2026-12-12 against the seam 5 golden): librosa's
//! `phase_acc` starts as float32 (`np.angle` of complex64) and `phase_acc += ...` writes back into
//! that float32 array. A numpy model of the same code with a float64 accumulator is 0.00227 off the
//! sine440 rate 0.5 golden while the float32 model is bit-exact (0.0), and this crate is 6.7e-5 off.
//! Per bin the two accumulators drift by up to 2*pi in angle (the values themselves reach ~2.8e5 rad),
//! so a "cleaner" f64 accumulator would be a different, wrong output, not a refinement.
//!
//! The remaining 6.7e-5 is the FFT arithmetic (measured 2026-12-12, sine440 rate 0.5): scipy's
//! `rfft` of a float32 frame in single precision differs from this f64 FFT rounded to complex64
//! by 6.5e-6 per bin, while the f64-then-round value matches librosa's STFT to 1.4e-14. The f32
//! phase model reproduces librosa exactly with librosa's own STFT, so the gap is only the
//! transform's rounding order, not the vocoder. It stays under the seam 5 tolerance (1e-4).
//!
//! dphase association (measured 2026-12-13 on the ethnic djembe mix, 3.29M samples, against
//! librosa 0.11 running the same int16 mix): librosa subtracts the two float32 angles first and
//! only then the float64 `phi_advance`; subtracting all three in float64 drifts the accumulator
//! and left 27 LSB at rate 0.95 (now 25), 58 at 0.5 (now 11) and 6 at 2.0. The rest is the
//! float32 FFT/istft rounding order above, still within seam 5's tolerance on the short golden.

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

/// One STFT frame of librosa `stft(y, n_fft, hop, window="hann", center=True, pad_mode="constant")`:
/// frame `t` of the zero-padded signal, rounded to complex64. Frames are computed on demand so the
/// whole-file spectrogram is never held in memory.
fn stft_frame(padded: &[f64], w: &[f64], t: usize) -> Vec<C> {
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
}

/// Finalise output sample `p` of the overlap-add: divide by the window-square sum when it is positive and
/// write it to `out` at its centred position (librosa `istft(center=True)` drops `N_FFT / 2` leading samples).
/// The accumulator slot is cleared so the ring can take a later frame.
fn finalize_sample(p: usize, acc_y: &mut [f32], acc_w: &mut [f32], out: &mut [f64]) {
    let s = p % N_FFT;
    let (yv, wv) = (acc_y[s], acc_w[s]);
    acc_y[s] = 0.0;
    acc_w[s] = 0.0;
    let start = N_FFT / 2;
    if p >= start && p - start < out.len() {
        // istft normalises the float32 output in place and returns float32.
        let v = if wv > f32::MIN_POSITIVE { yv / wv } else { yv };
        out[p - start] = f64::from(v);
    }
}

/// librosa `phase_vocoder(D, rate, hop_length=HOP)` then `istft(center=True, length)`, streamed. Each
/// output frame reads only the two analysis frames around its source position, and the overlap-add keeps
/// a ring of `N_FFT` accumulators. Every sample is summed in frame order and every operation matches the
/// whole-spectrogram form, so the output is bit-identical to it.
fn stretch_stream(x: &[f64], rate: f64, length: usize) -> Vec<f64> {
    let pad = N_FFT / 2;
    let mut padded = vec![0.0f64; x.len() + 2 * pad];
    padded[pad..pad + x.len()].copy_from_slice(x);
    let n_frames = 1 + (padded.len() - N_FFT) / HOP;
    let w = hann();
    let steps = (n_frames as f64 / rate).ceil() as usize;
    // np.linspace(0, pi * hop, BINS): expected phase advance per bin.
    let phi: Vec<f64> = (0..BINS)
        .map(|k| k as f64 * (PI * HOP as f64) / (BINS - 1) as f64)
        .collect();
    let zero = C::default();
    // The analysis frames `lo` (index `lo_idx`) and `hi` (`lo_idx + 1`, absent past the last frame).
    let mut lo_idx = 0usize;
    let mut lo = stft_frame(&padded, &w, 0);
    let mut hi = if n_frames > 1 {
        Some(stft_frame(&padded, &w, 1))
    } else {
        None
    };
    // The phase accumulator is float32 in librosa (complex64 arithmetic): the accumulated phase is
    // rounded to f32 after every frame, and that rounding is part of the reference output.
    let mut phase: Vec<f32> = lo.iter().map(|c| c.angle() as f32).collect();
    // istft builds its output as float32 (complex64 input) and rounds every overlap-add.
    let mut acc_y = vec![0.0f32; N_FFT];
    let mut acc_w = vec![0.0f32; N_FFT];
    let mut out = vec![0.0f64; length];
    let exp_len = N_FFT + HOP * (steps - 1);
    let mut next_final = 0usize;
    for i in 0..steps {
        let step = i as f64 * rate;
        let idx = step.floor() as usize;
        let alpha = step - step.floor();
        while lo_idx < idx {
            lo_idx += 1;
            lo = match hi.take() {
                Some(frame) => frame,
                // Rate/length pairs whose float ceiling adds one time step that lands on the
                // frame one past the spectrogram's end (e.g. 21 frames at rate 1.4: 21/1.4
                // rounds up so the last step floors to frame 21). librosa pads the spectrogram
                // with a zero frame, so the vocoder reads silence there; never panic.
                None => vec![zero; BINS],
            };
            hi = if lo_idx + 1 < n_frames {
                Some(stft_frame(&padded, &w, lo_idx + 1))
            } else {
                None
            };
        }
        let mut col = vec![C::default(); BINS];
        for k in 0..BINS {
            let c0 = lo[k];
            let c1 = match &hi {
                Some(h) => h[k],
                None => zero,
            };
            let mag = (1.0 - alpha) * c0.abs() + alpha * c1.abs();
            // util.phasor: the unit phasor is complex64 (cos/sin of a float32 angle rounded to
            // float32), then scaled by mag with the result cast back to complex64.
            // Wrap the accumulated phase into [-pi, pi] before the phasor: cos/sin of a large
            // argument (~1e5 rad after many frames) go through libm argument reduction, whose
            // last ULP differs between platforms (measured 2026-12-16: the macos-latest CI pin
            // for `euclid 3 8 | snap` flipped a few samples vs Linux). The wrapped angle is the
            // same angle; librosa does not wrap, but at this magnitude both are the same phasor
            // to f32 rounding on every platform we measured.
            let wrapped = (f64::from(phase[k]) + PI).rem_euclid(2.0 * PI) - PI;
            let (co, si) = ((wrapped as f32).cos(), (wrapped as f32).sin());
            col[k] = C {
                re: (f64::from(co) * mag) as f32 as f64,
                im: (f64::from(si) * mag) as f32 as f64,
            };
            // dphase is float64, but librosa computes it as np.angle(columns[1]) -
            // np.angle(columns[0]) first: both angles are float32 (np.angle of complex64) and
            // the subtraction happens in float32 before the float64 phi_advance is subtracted.
            // Doing the subtraction in f64 instead drifts the accumulator on long inputs.
            let (a1, a0) = (c1.angle() as f32, c0.angle() as f32);
            let mut dphase = f64::from(a1 - a0) - phi[k];
            dphase -= 2.0 * PI * (dphase / (2.0 * PI)).round_ties_even();
            phase[k] = (f64::from(phase[k]) + phi[k] + dphase) as f32;
        }
        // istft overlap-add of this frame at `i * HOP`.
        let frame = irfft(&col);
        for k in 0..N_FFT {
            let s = (i * HOP + k) % N_FFT;
            acc_y[s] = (f64::from(acc_y[s]) + w[k] * frame[k]) as f32;
            acc_w[s] = (f64::from(acc_w[s]) + w[k] * w[k]) as f32;
        }
        // Samples before (i + 1) * HOP can receive no later frame.
        while next_final < (i + 1) * HOP {
            finalize_sample(next_final, &mut acc_y, &mut acc_w, &mut out);
            next_final += 1;
        }
    }
    while next_final < exp_len {
        finalize_sample(next_final, &mut acc_y, &mut acc_w, &mut out);
        next_final += 1;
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

/// Stretch one channel. `rate > 1` shortens, `rate < 1` lengthens. Output length is
/// `round(len / rate)` (round half to even, as Python's `round`).
pub fn time_stretch_channel(y: &[f32], rate: f64) -> Result<Vec<f32>, &'static str> {
    if !(rate.is_finite() && rate > 0.0) {
        return Err("time-stretch rate must be finite and > 0");
    }
    let x: Vec<f64> = y.iter().map(|&v| v as f64).collect();
    let out_len = (x.len() as f64 / rate).round_ties_even() as usize;
    Ok(stretch_stream(&x, rate, out_len)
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

/// Python's int16 round trip in `change_audioseg_tempo` scales by 2**15 - 1, not 2**15: a clipped
/// +1.0 times 32768 wraps to -32768 and clicks. Input is read as `/ 2**15` (the Audio convention).
const PCM_SCALE: f32 = 32767.0;
const PCM_DIVISOR: f32 = 32768.0;

/// Clip to [-1, 1], round half to even to the int16 grid (numpy `np.round`), and return the value
/// on the `/ 2**15` read-back grid.
fn quantise_pcm(v: f32) -> f32 {
    let q = (v.clamp(-1.0, 1.0) * PCM_SCALE).round_ties_even() as i16;
    q as f32 / PCM_DIVISOR
}

/// Port of `change_audioseg_tempo`: time-stretch by `speed` (`> 1` shortens, same semantics as
/// `time_stretch`), then quantise every sample to 16-bit PCM as the Python pydub segment does.
/// Input is taken as-is; the Python input is already on the int16 grid, so this is a no-op there.
pub fn change_tempo(audio: &Audio, speed: f64) -> Result<Audio, &'static str> {
    let stretched = time_stretch(audio, speed)?;
    let samples = stretched.samples.iter().map(|&v| quantise_pcm(v)).collect();
    Ok(Audio {
        samples,
        ..stretched
    })
}

/// Port of `snap_to_length(seg, target_ms)`: pitch-preserving stretch so the segment lands on
/// `target_ms`, then trim or zero-pad to the target length. The Python derives the stretch rate
/// from millisecond lengths (`rate = len_ms / target_ms`, pydub `len`), so this does too: the rate
/// is `round(1000 * frames / sample_rate) / target_ms`, not a frame ratio (the two differ on
/// stereo 22.05k, where 130 ms is 2866.5 frames).
///
/// The trim/pad is pydub's, not a frame rounding: the stretched segment is compared in whole
/// milliseconds (`len` rounds half to even). When it is longer it is sliced to `target_ms`,
/// i.e. `int(target_ms * sample_rate / 1000)` frames (truncated); when it is shorter it is
/// appended with a silent segment of the remaining milliseconds,
/// `int(sample_rate * (target_ms - len) / 1000)` frames. When the stretched segment already
/// rounds to `target_ms` it is returned as-is, even if its frame count differs from the target.
/// An 800-frame 36 ms grain at 41 ms therefore stays at 911 frames (Python), not 904.
/// Returns the input untouched when it is already on length or the target is degenerate.
pub fn snap_to_length(audio: &Audio, target_ms: u32) -> Result<Audio, &'static str> {
    let sr = audio.sample_rate as f64;
    let cur = audio.frames();
    // pydub `len` is a whole number of ms (round half to even).
    let cur_ms = (1000.0 * cur as f64 / sr).round_ties_even();
    let target = target_ms as f64;
    if cur_ms == 0.0 || target == 0.0 || cur_ms == target {
        return Ok(audio.clone());
    }
    let rate = cur_ms / target;
    let stretched = change_tempo(audio, rate)?;
    let ch = audio.channels as usize;
    let stretched_ms = (1000.0 * stretched.frames() as f64 / sr).round_ties_even();
    let mut samples = stretched.samples;
    if stretched_ms > target {
        // pydub `stretched[:target_ms]`: `int(target_ms * frame_rate / 1000)` frames.
        let end = (target * sr / 1000.0) as usize;
        samples.truncate(end * ch);
    } else if stretched_ms < target {
        // pydub appends `AudioSegment.silent(duration = target_ms - len)`.
        let pad = ((target - stretched_ms) * sr / 1000.0) as usize;
        samples.resize(samples.len() + pad * ch, 0.0);
    }
    Ok(Audio {
        samples,
        channels: audio.channels,
        sample_rate: audio.sample_rate,
    })
}

#[cfg(test)]
mod tempo_tests {
    use super::*;

    fn sine(frames: usize, channels: u16, hz: f64) -> Audio {
        let sr = 22050.0;
        let mut samples = Vec::with_capacity(frames * channels as usize);
        for f in 0..frames {
            for _ in 0..channels {
                samples.push((0.5 * (2.0 * PI * hz * f as f64 / sr).sin()) as f32);
            }
        }
        Audio {
            samples,
            channels,
            sample_rate: 22050,
        }
    }

    #[test]
    fn quantise_clips_without_wrapping_at_full_scale() {
        // +1.0 must stay positive (32767), not wrap to -32768.
        assert_eq!(quantise_pcm(1.0), 32767.0 / 32768.0);
        assert_eq!(quantise_pcm(2.5), 32767.0 / 32768.0);
        assert_eq!(quantise_pcm(-1.0), -32767.0 / 32768.0);
        assert_eq!(quantise_pcm(0.0), 0.0);
    }

    #[test]
    fn change_tempo_output_sits_on_int16_grid_and_matches_stretch_length() {
        let a = sine(6000, 1, 440.0);
        let out = change_tempo(&a, 1.5).unwrap();
        let raw = time_stretch(&a, 1.5).unwrap();
        assert_eq!(out.samples.len(), raw.samples.len());
        for v in &out.samples {
            let grid = (v * PCM_DIVISOR).round();
            assert_eq!(*v, grid / PCM_DIVISOR, "sample {v} off the int16 grid");
            assert!(v.abs() <= 1.0);
        }
    }

    #[test]
    fn snap_lands_on_the_python_frame_counts_mono_and_stereo() {
        // Measured against pyref's snap_to_length at 22050 Hz (pydub trim/pad, not a frame round).
        let mono = sine(4000, 1, 220.0);
        for (ms, want) in [(150u32, 3315usize), (190, 4199), (220, 4862), (97, 2144)] {
            let out = snap_to_length(&mono, ms).unwrap();
            assert_eq!(out.frames(), want, "mono target {ms} ms");
        }
        let stereo = sine(4000, 2, 220.0);
        // 4000 frames is 181 ms, not exactly the target, so the stereo case still runs the branch.
        for (ms, want) in [(120u32, 2652usize), (200, 4420)] {
            let out = snap_to_length(&stereo, ms).unwrap();
            assert_eq!(out.frames(), want, "stereo target {ms} ms");
            assert_eq!(out.samples.len(), want * 2);
            assert_eq!(out.channels, 2);
        }
    }

    #[test]
    fn snap_keeps_the_stretched_length_when_it_rounds_to_target_ms() {
        // 22050 Hz: 800 frames is 36 ms, target 41 ms. Python stretches at rate 36/41 and keeps the
        // result because pydub `len` rounds it to 41 ms; it is 911 frames, not round(41 * 22.05).
        let a = sine(800, 1, 220.0);
        let out = snap_to_length(&a, 41).unwrap();
        assert_eq!(out.frames(), 911);
        assert_ne!(out.frames(), (41.0_f64 * 22.05).round_ties_even() as usize);
    }

    #[test]
    fn snap_trims_to_the_floor_of_target_ms() {
        // Measured in Python: 800 frames at 66 ms stretches to 67 ms (1467 frames), so pydub
        // slices to int(66 * 22.05) = 1455 frames (floor), not round(66 * 22.05) = 1455.
        let a = sine(800, 1, 220.0);
        let out = snap_to_length(&a, 66).unwrap();
        assert_eq!(out.frames(), 1455);
    }

    #[test]
    fn snap_pads_with_a_silent_segment() {
        // Measured in Python: 100 frames at 6 ms stretches to 5 ms (120 frames), so it appends
        // int(22050 * 1 / 1000) = 22 silent frames.
        let a = sine(100, 1, 220.0);
        let out = snap_to_length(&a, 6).unwrap();
        assert_eq!(out.frames(), 142);
        assert!(out.samples[120..].iter().all(|s| *s == 0.0));
    }

    #[test]
    fn snap_returns_input_untouched_when_on_length_or_degenerate() {
        let a = sine(1000, 1, 300.0);
        // 1000 frames at 22050 Hz is 45.35 ms: a 45 ms target is already on length.
        assert_eq!(snap_to_length(&a, 45).unwrap(), a);
        assert_eq!(snap_to_length(&a, 0).unwrap(), a);
        let empty = Audio {
            samples: vec![],
            channels: 1,
            sample_rate: 22050,
        };
        assert_eq!(snap_to_length(&empty, 500).unwrap(), empty);
    }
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
    fn last_step_past_the_last_frame_reads_silence() {
        // 10240 samples -> n_frames = 1 + 10240 / 512 = 21; 21 / 1.4 rounds up to 16 time
        // steps and step 15 * 1.4 = 21, one past the last real frame. The vocoder must treat
        // that frame as silence instead of panicking ("phase vocoder reads analysis frames in
        // order"); this was `grid 1 | pat habanera | pick onset | speed 1.40`.
        let x: Vec<f32> = (0..10240).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let y = time_stretch_channel(&x, 1.4).expect("stretch");
        assert_eq!(y.len(), 7314);
        assert!(y.iter().all(|v| v.is_finite()));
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

    #[test]
    fn boundary_rate_1_4_matches_golden() {
        // 21 frames at rate 1.4: the last vocoder step reads frame 21, one past the spectrogram;
        // librosa pads it with silence. Pins the de0487b past-end read against the Python golden.
        check_case(
            "input_boundary10240_44100.wav",
            "stretch_boundary10240_rate1.4.wav",
            1.4,
        );
    }
}
