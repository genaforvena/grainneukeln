//! librosa 0.11 `beat.beat_track` with its defaults (tempo from the prior-weighted onset
//! autocorrelation, dynamic-programming beat tracker with tightness 100, trim=True), and the
//! automixer `beat_grid_floor`. Pure Rust, no dependencies.
//!
//! This is a faithful port, not a "better" tracker. Noise, drone and silence keep producing
//! whatever librosa's tracker produces (a confident grid on noise); the only empty result is the
//! all-zero envelope, which librosa also returns as zero beats. The floor then replaces fewer than
//! four beats with an even 500 ms grid (`beat_grid_floor`).

use crate::HOP;

/// librosa `beat_track` `start_bpm` (log-normal prior centre).
pub const START_BPM: f64 = 120.0;
/// librosa `feature.tempo` `std_bpm` (prior spread, octaves).
pub const STD_BPM: f64 = 1.0;
/// librosa `feature.tempo` `ac_size` (seconds of autocorrelation window).
pub const AC_SIZE_S: f64 = 8.0;
/// librosa `feature.tempo` `max_tempo`.
pub const MAX_TEMPO: f64 = 320.0;
/// librosa `beat_track` `tightness` default.
pub const TIGHTNESS: f64 = 100.0;

/// librosa `beat_track` tempo in BPM on one onset envelope (`feature.tempo` defaults:
/// tempogram with a Hann window of `ac_size` seconds and linear-ramp edge padding, mean over
/// frames of the unit-max-normalised autocorrelation, then `log1p(1e6 * tg) + log prior`, argmax
/// over integer lags with no interpolation). Returns 0.0 for an all-zero envelope.
pub fn tempo_bpm(env: &[f32], sr: u32) -> f64 {
    if env.iter().all(|&v| v == 0.0) {
        return 0.0;
    }
    let sr = f64::from(sr);
    let x: Vec<f64> = env.iter().map(|&v| f64::from(v)).collect();
    let n = x.len();
    let win = (AC_SIZE_S * sr / HOP as f64).round_ties_even() as usize;
    let pad = win / 2;

    // numpy `pad(mode="linear_ramp", end_values=0)`: ramps from 0 at the outer edge to the edge value.
    let mut p: Vec<f64> = Vec::with_capacity(n + 2 * pad);
    for i in 0..pad {
        p.push(x[0] * i as f64 / pad as f64);
    }
    p.extend_from_slice(&x);
    for k in 0..pad {
        p.push(x[n - 1] * (pad - k - 1) as f64 / pad as f64);
    }

    let hann: Vec<f64> = (0..win)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / win as f64).cos())
        .collect();
    let mut tg = vec![0.0f64; win];
    let mut frame = vec![0.0f64; win];
    let mut r = vec![0.0f64; win];
    for t in 0..n {
        for i in 0..win {
            frame[i] = p[t + i] * hann[i];
        }
        for (k, rk) in r.iter_mut().enumerate() {
            *rk = frame[..win - k]
                .iter()
                .zip(&frame[k..])
                .map(|(a, b)| a * b)
                .sum();
        }
        // util.normalize(norm=inf) per frame: divide by max |r|, with tiny -> 1.
        let mx = r.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let div = if mx < f64::MIN_POSITIVE { 1.0 } else { mx };
        for (acc, rk) in tg.iter_mut().zip(&r) {
            *acc += rk / div;
        }
    }
    for v in tg.iter_mut() {
        *v /= n as f64;
    }

    // First lag whose bpm is below max_tempo; lags before it have -inf prior.
    let bpm_of = |k: usize| 60.0 * sr / (HOP as f64 * k as f64);
    let max_idx = (1..win).find(|&k| bpm_of(k) < MAX_TEMPO).unwrap_or(win);
    let mut best = 0usize;
    let mut best_v = f64::NEG_INFINITY;
    let mut nan_at: Option<usize> = None;
    for (k, &tgk) in tg.iter().enumerate() {
        let prior = if k == 0 || k < max_idx {
            f64::NEG_INFINITY
        } else {
            -0.5 * ((bpm_of(k).log2() - START_BPM.log2()) / STD_BPM).powi(2)
        };
        let v = (1e6 * tgk).ln_1p() + prior;
        if v.is_nan() && nan_at.is_none() {
            nan_at = Some(k);
        }
        if v > best_v {
            best_v = v;
            best = k;
        }
    }
    // numpy argmax returns the first NaN if there is one.
    let best = nan_at.unwrap_or(best);
    if best == 0 {
        return f64::INFINITY;
    }
    bpm_of(best)
}

/// librosa `__beat_local_score`: Gaussian-smoothed normalised onsets, with the window
/// `exp(-0.5 * (d * 32 / fpb)^2)` for offsets `d` in `[-fpb, fpb]`. The index range is taken
/// literally from librosa, including its exclusive upper bound.
fn local_score(x: &[f64], fpb: i64) -> Vec<f64> {
    let n = x.len() as i64;
    let k_len = 2 * fpb + 1;
    let fpb_f = fpb as f64;
    let window: Vec<f64> = (0..k_len)
        .map(|k| {
            let d = (k - fpb) as f64;
            (-0.5 * (d * 32.0 / fpb_f).powi(2)).exp()
        })
        .collect();
    (0..n)
        .map(|i| {
            let lo = (0i64).max(i + fpb - n + 1);
            let hi = (i + fpb).min(k_len);
            let mut s = 0.0;
            for k in lo..hi {
                s += window[k as usize] * x[(i + fpb - k) as usize];
            }
            s
        })
        .collect()
}

/// librosa `__beat_track_dp`: returns (backlink, cumscore).
fn dp(local: &[f64], fpb: i64, tightness: f64) -> (Vec<i64>, Vec<f64>) {
    let n = local.len();
    let max = local.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let score_thresh = 0.01 * max;
    let fpb_f = fpb as f64;
    let log_fpb = fpb_f.ln();
    let mut backlink = vec![-1i64; n];
    let mut cum = vec![0.0f64; n];
    let mut first_beat = true;
    let half = fpb_f / 2.0;
    let half = half.round_ties_even() as i64;
    for i in 0..n {
        let mut best = f64::NEG_INFINITY;
        let mut loc_best: i64 = -1;
        let ii = i as i64;
        let start = ii - half;
        let stop = ii - 2 * fpb - 1; // exclusive
        let mut loc = start;
        while loc > stop {
            if loc < 0 {
                break;
            }
            let d = (ii - loc) as f64;
            if d > 0.0 {
                let score = cum[loc as usize] - tightness * (d.ln() - log_fpb).powi(2);
                if score > best {
                    best = score;
                    loc_best = loc;
                }
            }
            loc -= 1;
        }
        cum[i] = if loc_best >= 0 {
            local[i] + best
        } else {
            local[i]
        };
        if first_beat && local[i] < score_thresh {
            backlink[i] = -1;
        } else {
            backlink[i] = loc_best;
            first_beat = false;
        }
    }
    (backlink, cum)
}

/// librosa `util.localmax`: `x[n] > x[n-1] and x[n] >= x[n+1]`, edge-padded.
fn is_localmax(x: &[f64], i: usize) -> bool {
    let left = x[i.saturating_sub(1)];
    let right = x[(i + 1).min(x.len() - 1)];
    x[i] > left && x[i] >= right
}

/// librosa `__last_beat`: last local maximum at or above half the median of the local maxima.
fn last_beat(cum: &[f64]) -> usize {
    let n = cum.len();
    let mut maxima: Vec<f64> = (0..n)
        .filter(|&i| is_localmax(cum, i))
        .map(|i| cum[i])
        .collect();
    if maxima.is_empty() {
        return n - 1;
    }
    maxima.sort_by(|a, b| a.total_cmp(b));
    let m = maxima.len();
    let median = if m % 2 == 1 {
        maxima[m / 2]
    } else {
        0.5 * (maxima[m / 2 - 1] + maxima[m / 2])
    };
    let threshold = 0.5 * median;
    (0..n)
        .rev()
        .find(|&i| is_localmax(cum, i) && cum[i] >= threshold)
        .unwrap_or(n - 1)
}

/// librosa `__trim_beats` with `trim=True`: clears beats at the leading and trailing edges where
/// the local score is at or below half the RMS of the smoothed beat scores.
fn trim(local: &[f64], beats: &mut [bool], trim: bool) {
    let n = local.len();
    let idx: Vec<usize> = (0..n).filter(|&i| beats[i]).collect();
    let w = [0.0, 0.5, 1.0, 0.5, 0.0]; // np.hanning(5)
    let nb = idx.len();
    let full_len = nb + w.len() - 1;
    let mut conv = vec![0.0f64; full_len];
    for (j, &b) in idx.iter().enumerate() {
        for (k, wk) in w.iter().enumerate() {
            conv[j + k] += local[b] * wk;
        }
    }
    let threshold = if trim {
        let slice_end = (n + 2).min(full_len);
        let smooth = &conv[2.min(slice_end)..slice_end];
        let ms = smooth.iter().map(|v| v * v).sum::<f64>() / smooth.len() as f64;
        0.5 * ms.sqrt()
    } else {
        0.0
    };
    let mut i = 0;
    while i < n && local[i] <= threshold {
        beats[i] = false;
        i += 1;
    }
    let mut i = n as i64 - 1;
    while i >= 0 && local[i as usize] <= threshold {
        beats[i as usize] = false;
        i -= 1;
    }
}

/// librosa `beat_track` on an onset envelope: returns (tempo BPM, beat frame indices).
/// The envelope should be the median-aggregated one (`beat_onset_envelope`), as librosa's
/// `beat_track(y=...)` computes it. All-zero envelopes give (0.0, no beats).
pub fn beat_track(env: &[f32], sr: u32, tightness: f64, do_trim: bool) -> (f64, Vec<usize>) {
    if env.iter().all(|&v| v == 0.0) || env.len() < 2 {
        return (0.0, Vec::new());
    }
    let bpm = tempo_bpm(env, sr);
    let frame_rate = f64::from(sr) / HOP as f64;
    let fpb = (frame_rate * 60.0 / bpm).round_ties_even() as i64;
    if fpb < 1 {
        return (bpm, Vec::new());
    }
    // librosa `__normalize_onsets`: divide by the sample std (ddof=1).
    let x: Vec<f64> = env.iter().map(|&v| f64::from(v)).collect();
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    let std = (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    let norm: Vec<f64> = x.iter().map(|v| v / (std + f64::MIN_POSITIVE)).collect();

    let local = local_score(&norm, fpb);
    let (backlink, cum) = dp(&local, fpb, tightness);
    let mut beats = vec![false; local.len()];
    let mut node = last_beat(&cum) as i64;
    while node >= 0 {
        beats[node as usize] = true;
        node = backlink[node as usize];
    }
    trim(&local, &mut beats, do_trim);
    let frames = (0..beats.len()).filter(|&i| beats[i]).collect();
    (bpm, frames)
}

/// Beat times in seconds (librosa `frames_to_time`: frame * hop / sr).
pub fn beat_times_s(frames: &[usize], sr: u32) -> Vec<f64> {
    frames
        .iter()
        .map(|&f| (f * HOP) as f64 / f64::from(sr))
        .collect()
}

/// Port of `automixer/utils.py` `beat_grid_floor` (defaults: grid 500 ms, min_beats 4).
/// Fewer than `min_beats` beats and a source of at least two grid periods are replaced by an
/// even grid `0, period, 2 * period, ...` below `int(duration_ms)`. Otherwise the beats are
/// returned untouched. Times are integer milliseconds.
pub fn beat_grid_floor(
    beats_ms: &[i64],
    duration_ms: f64,
    grid_period_ms: i64,
    min_beats: usize,
) -> Vec<i64> {
    if beats_ms.len() >= min_beats {
        return beats_ms.to_vec();
    }
    if duration_ms < (grid_period_ms * 2) as f64 {
        return beats_ms.to_vec();
    }
    let end = duration_ms.trunc() as i64;
    (0..end).step_by(grid_period_ms as usize).collect()
}

/// librosa `onset_strength(aggregate=np.median)`, as `beat_track(y=...)` uses it. Same frames and
/// dB values as `onset_envelope`; only the band aggregate differs (median over 128 bands).
pub fn beat_onset_envelope(mono: &[f32], sample_rate: u32) -> Vec<f32> {
    crate::onset_envelope_with(mono, sample_rate, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_untouched_at_four_or_more() {
        assert_eq!(
            beat_grid_floor(&[10, 20, 30, 40], 10_000.0, 500, 4),
            vec![10, 20, 30, 40]
        );
        assert_eq!(beat_grid_floor(&[1, 2, 3, 4, 5], 10_000.0, 500, 4).len(), 5);
    }

    #[test]
    fn floor_zero_beats_gives_full_grid() {
        let g = beat_grid_floor(&[], 5_000.0, 500, 4);
        assert_eq!(
            g,
            vec![0, 500, 1000, 1500, 2000, 2500, 3000, 3500, 4000, 4500]
        );
    }

    #[test]
    fn floor_one_and_three_beats_replaced() {
        let one = beat_grid_floor(&[1234], 2_000.0, 500, 4);
        assert_eq!(one, vec![0, 500, 1000, 1500]);
        let three = beat_grid_floor(&[100, 700, 1300], 1_000.0, 500, 4);
        assert_eq!(three, vec![0, 500]);
    }

    #[test]
    fn floor_short_source_untouched() {
        // Below two grid periods (1000 ms) the beats are returned as they are, even when few.
        assert_eq!(beat_grid_floor(&[], 999.0, 500, 4), Vec::<i64>::new());
        assert_eq!(beat_grid_floor(&[7], 999.0, 500, 4), vec![7]);
        assert_eq!(beat_grid_floor(&[7], 1000.0, 500, 4), vec![0, 500]);
    }

    #[test]
    fn silence_has_no_beats_and_floors_to_grid() {
        let env = vec![0.0f32; 300];
        let (bpm, frames) = beat_track(&env, 22050, TIGHTNESS, true);
        assert_eq!(bpm, 0.0);
        assert!(frames.is_empty());
        let g = beat_grid_floor(&[], 6_000.0, 500, 4);
        assert_eq!(g.len(), 12);
    }

    /// Golden from librosa 0.11 `beat_track(y=...)` on the seam-2 clip (`seam2_golden.json`).
    fn golden() -> (f64, Vec<f64>) {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_golden.json"
        );
        let text = std::fs::read_to_string(path).expect("golden json");
        let tempo_key = text.find("\"tempo_bpm\"").expect("tempo key");
        let colon = tempo_key + text[tempo_key..].find(':').expect("colon");
        let end = colon + text[colon..].find(',').expect("comma");
        let tempo: f64 = text[colon + 1..end].trim().parse().expect("tempo");
        let key = text.find("\"beat_times_s\"").expect("beat key");
        let open = key + text[key..].find('[').expect("open");
        let close = open + text[open..].find(']').expect("close");
        let times = text[open + 1..close]
            .split(',')
            .map(|v| v.trim().parse::<f64>().expect("float"))
            .collect();
        (tempo, times)
    }

    #[test]
    fn beat_track_matches_librosa_golden_on_click_120() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_click_120bpm_22050.wav"
        );
        let audio = gk_audio::read_wav(path).expect("wav");
        let mono = crate::mono(&audio.samples, audio.channels);
        let env = beat_onset_envelope(&mono, audio.sample_rate);
        let (bpm, frames) = beat_track(&env, audio.sample_rate, TIGHTNESS, true);
        let (gold_tempo, gold_times) = golden();
        let rel = (bpm - gold_tempo).abs() / gold_tempo;
        assert!(rel <= 0.01, "tempo {bpm} vs librosa {gold_tempo} ({rel})");
        let times = beat_times_s(&frames, audio.sample_rate);
        assert_eq!(times.len(), gold_times.len(), "beat count {times:?}");
        // F-measure at 70 ms.
        let mut hit = 0usize;
        for g in &gold_times {
            if times.iter().any(|t| (t - g).abs() <= 0.07) {
                hit += 1;
            }
        }
        let recall = hit as f64 / gold_times.len() as f64;
        let precision = hit as f64 / times.len() as f64;
        let f = 2.0 * precision * recall / (precision + recall);
        assert!(f >= 0.95, "F-measure {f}");
    }
}
