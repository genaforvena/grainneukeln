//! Onset detection: librosa 0.11 `onset_detect` (defaults, `backtrack=False`, `units='time'`) and its
//! `util.peak_pick`, ported line for line from the installed `librosa/util/utils.py` (`__peak_pick`)
//! and `librosa/onset.py` (`onset_detect`). Used by the quantized (`m q`) and poly mixers to find the
//! source transients they cut grains at (Python `automixer/iterators/onsets.py`).
//!
//! Inputs are the onset envelope from [`crate::onset_envelope`] (librosa `onset_strength` defaults).
//! Accumulation is in f64, where numpy would use the input dtype. That can flip a threshold comparison
//! that lands exactly on the boundary; the oracle's onset golden is the judge of that.

/// librosa `hop_length` used by `onset_detect` (the same hop as `onset_strength`).
pub const HOP: usize = 512;

/// The `peak_pick` window and threshold, in frames (already integer-valued; librosa casts with ceil).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeakParams {
    pub pre_max: usize,
    pub post_max: usize,
    pub pre_avg: usize,
    pub post_avg: usize,
    pub delta: f64,
    pub wait: usize,
}

impl PeakParams {
    /// The parameters `onset_detect` sets when the caller passes none, at sample rate `sr` (Hz):
    /// `pre_max = 0.03*sr//hop`, `post_max = 0*sr//hop + 1`, `pre_avg = 0.10*sr//hop`,
    /// `post_avg = 0.10*sr//hop + 1`, `wait = 0.03*sr//hop`, `delta = 0.07`.
    pub fn librosa_default(sr: u32) -> Self {
        let sr = f64::from(sr);
        let hop = HOP as f64;
        let floordiv = |a: f64| (a / hop).floor() as usize;
        Self {
            pre_max: floordiv(0.03 * sr),
            post_max: floordiv(0.0 * sr) + 1,
            pre_avg: floordiv(0.10 * sr),
            post_avg: floordiv(0.10 * sr) + 1,
            delta: 0.07,
            wait: floordiv(0.03 * sr),
        }
    }
}

fn mean(xs: &[f32]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.iter().map(|&v| f64::from(v)).sum::<f64>() / xs.len() as f64
}

fn max(xs: &[f32]) -> f32 {
    xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
}

/// librosa `util.peak_pick(x, ..., sparse=True)`: the frame indices of the peaks in `x`.
///
/// A frame is a peak when it is the maximum of `x[n-pre_max ..= n+post_max-1]` and at least `delta`
/// above the mean of `x[n-pre_avg ..= n+post_avg-1]`. After a peak, the next `wait` frames are skipped.
/// The first frame uses the same rule with `x[..post_max]` and `x[..post_avg]`, clipped at the start.
pub fn peak_pick(x: &[f32], p: PeakParams) -> Vec<usize> {
    let len = x.len();
    let mut peaks = Vec::new();
    if len == 0 {
        return peaks;
    }
    let first = x[0] as f64 >= f64::from(max(&x[..p.post_max.min(len)]))
        && f64::from(x[0]) >= mean(&x[..p.post_avg.min(len)]) + p.delta;
    let mut n = if first {
        peaks.push(0);
        p.wait + 1
    } else {
        1
    };
    while n < len {
        let lo = n.saturating_sub(p.pre_max);
        let hi = (n + p.post_max).min(len);
        if x[n] != max(&x[lo..hi]) {
            n += 1;
            continue;
        }
        let alo = n.saturating_sub(p.pre_avg);
        let ahi = (n + p.post_avg).min(len);
        if f64::from(x[n]) < mean(&x[alo..ahi]) + p.delta {
            n += 1;
            continue;
        }
        peaks.push(n);
        n += p.wait + 1;
    }
    peaks
}

/// librosa `onset_detect(y=..., sr=sr, units='time')` on a mono signal: onset times in seconds.
///
/// The onset envelope is shifted to a minimum of 0 and scaled to a maximum of 1 (librosa `normalize=True`).
/// An all-zero or non-finite envelope has no onsets. Times are `frame * HOP / sr` (librosa
/// `frames_to_samples` then `samples_to_time`).
pub fn onset_detect_times_s(mono: &[f32], sr: u32) -> Vec<f64> {
    onset_detect_times_scaled(mono, sr, None)
}

/// `onset_detect_times_s` on `mono / scale` (each sample divided by `scale`), without a scaled copy.
fn onset_detect_times_scaled(mono: &[f32], sr: u32, scale: Option<f32>) -> Vec<f64> {
    let mut env = crate::onset_envelope_scaled(mono, sr, false, scale);
    if env.is_empty() || env.iter().any(|v| !v.is_finite()) || env.iter().all(|&v| v == 0.0) {
        return Vec::new();
    }
    let lo = env.iter().copied().fold(f32::INFINITY, f32::min);
    for v in env.iter_mut() {
        *v -= lo;
    }
    let hi = max(&env);
    for v in env.iter_mut() {
        *v /= hi;
    }
    peak_pick(&env, PeakParams::librosa_default(sr))
        .into_iter()
        .map(|f| (f * HOP) as f64 / f64::from(sr))
        .collect()
}

/// Python `automixer/iterators/onsets.py::onset_positions(audio, snap_ms)` on a mono signal: onset
/// positions in whole ms, sorted and unique. The signal is peak-normalised first (`samples / max|x|`,
/// as Python does) and onsets are snapped to the nearest multiple of `snap_ms` when `snap_ms > 0`.
/// Python's `round` is round-half-even, so `round_ties_even` is used. Empty when nothing latches.
pub fn onset_positions_ms(mono: &[f32], sr: u32, snap_ms: f64) -> Vec<i64> {
    let peak = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let scale = (peak > 0.0).then_some(peak);
    let mut out: Vec<i64> = onset_detect_times_scaled(mono, sr, scale)
        .into_iter()
        .map(|t| t * 1000.0)
        .filter(|&m| m >= 0.0)
        .map(|m| {
            if snap_ms > 0.0 {
                ((m / snap_ms).round_ties_even() * snap_ms).round_ties_even() as i64
            } else {
                m.round_ties_even() as i64
            }
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_snap_with_half_even_rounding() {
        // round_ties_even: 2.5 -> 2 and 3.5 -> 4, as Python's round() does.
        assert_eq!((2.5f64).round_ties_even(), 2.0);
        assert_eq!((3.5f64).round_ties_even(), 4.0);
        let sr = 22050u32;
        let mut y = vec![0.0f32; sr as usize * 3];
        for k in 0..6 {
            let at = (k as usize) * sr as usize / 2 + 100;
            for j in 0..40 {
                y[at + j] = if j % 2 == 0 { 0.9 } else { -0.9 };
            }
        }
        // Expected from librosa 0.11 in the project venv: round(t*1000) sorted-unique, and with snap 125.
        let raw = onset_positions_ms(&y, sr, 0.0);
        assert_eq!(raw, vec![511, 1022, 1509, 2020, 2508]);
        let snapped = onset_positions_ms(&y, sr, 125.0);
        assert_eq!(snapped, vec![500, 1000, 1500, 2000, 2500]);
        assert!(onset_positions_ms(&vec![0.0; 100], sr, 0.0).is_empty());
    }

    #[test]
    fn default_params_at_22050_match_librosa() {
        // pre_max 1, post_max 1, pre_avg 4, post_avg 5, wait 1 (librosa 0.11, sr 22050, hop 512).
        let p = PeakParams::librosa_default(22050);
        assert_eq!(
            p,
            PeakParams {
                pre_max: 1,
                post_max: 1,
                pre_avg: 4,
                post_avg: 5,
                delta: 0.07,
                wait: 1
            }
        );
    }

    #[test]
    fn peak_pick_matches_librosa_on_fixed_envelope() {
        // Expected output from `librosa.util.peak_pick(x, pre_max=1, post_max=1, pre_avg=4, post_avg=5,
        // delta=0.07, wait=1, sparse=True)` run in the project venv: [3, 10, 20].
        let mut x = vec![0.0f32; 30];
        x[3] = 1.0;
        x[10] = 0.8;
        x[11] = 0.9;
        x[20] = 1.0;
        let p = PeakParams {
            pre_max: 1,
            post_max: 1,
            pre_avg: 4,
            post_avg: 5,
            delta: 0.07,
            wait: 1,
        };
        assert_eq!(peak_pick(&x, p), vec![3, 10, 20]);
    }

    #[test]
    fn flat_envelope_has_no_peaks() {
        let p = PeakParams::librosa_default(22050);
        assert!(peak_pick(&[0.5; 50], p).is_empty());
    }

    #[test]
    fn silence_has_no_onsets() {
        assert!(onset_detect_times_s(&[0.0; 22050], 22050).is_empty());
        assert!(onset_detect_times_s(&[], 22050).is_empty());
    }

    #[test]
    fn click_train_matches_librosa_onset_detect() {
        // Clicks every 0.5 s at 22050 Hz, first at 100 samples. Expected times are
        // `librosa.onset.onset_detect(y=y, sr=22050, units='time')` run in the project venv (librosa
        // 0.11.0). The first click gives no onset: it sits in librosa's leading zero-padded frames.
        let sr = 22050u32;
        let mut y = vec![0.0f32; sr as usize * 3];
        for k in 0..6 {
            let at = (k as usize) * sr as usize / 2 + 100;
            for j in 0..40 {
                y[at + j] = if j % 2 == 0 { 0.9 } else { -0.9 } * (1.0 - j as f32 / 40.0);
            }
        }
        let expect = [0.510839, 1.021678, 1.509297, 2.020136, 2.507755];
        let times = onset_detect_times_s(&y, sr);
        assert_eq!(times.len(), expect.len(), "times: {times:?}");
        for (t, e) in times.iter().zip(expect) {
            assert!((t - e).abs() < 1e-5, "onset {t} vs librosa {e}");
        }
    }
}
