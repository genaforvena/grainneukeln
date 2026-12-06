//! Band-pass for the grainneukeln Rust port (M2, `automixer/effects/band_pass.py`).
//!
//! `band_pass_filer(low, high, seg)` is `low_pass_filter(high_pass_filter(seg, low), high)` in
//! pydub 0.25. Both filters are first-order recurrences run over the interleaved samples on the
//! int16 grid: the state starts at frame 0's sample, each output is truncated toward zero with
//! Python's `int()`, and the high-pass clamps to the int16 range before truncating. The arithmetic
//! order follows pydub exactly so the result is bit-identical to the Python on 16-bit input.

use gk_audio::Audio;
use std::f64::consts::PI;

const INT16_MIN: f64 = -32768.0;
const INT16_MAX: f64 = 32767.0;
const PCM_DIVISOR: f64 = 32768.0;

/// Read the interleaved f32 samples back onto the int16 grid they came from.
fn to_i16_grid(audio: &Audio) -> Vec<f64> {
    audio
        .samples
        .iter()
        .map(|&v| (v as f64 * PCM_DIVISOR).round())
        .collect()
}

fn from_i16_grid(audio: &Audio, grid: &[f64]) -> Audio {
    Audio {
        samples: grid.iter().map(|&v| (v / PCM_DIVISOR) as f32).collect(),
        channels: audio.channels,
        sample_rate: audio.sample_rate,
    }
}

fn check(audio: &Audio, cutoff: f64) -> Result<(), &'static str> {
    if audio.channels == 0 || audio.sample_rate == 0 {
        return Err("empty layout");
    }
    if !(cutoff > 0.0 && cutoff.is_finite()) {
        return Err("cutoff must be a positive finite frequency");
    }
    Ok(())
}

/// Port of pydub `high_pass_filter(seg, cutoff)`.
pub fn high_pass(audio: &Audio, cutoff: f64) -> Result<Audio, &'static str> {
    check(audio, cutoff)?;
    let ch = audio.channels as usize;
    let original = to_i16_grid(audio);
    let frames = original.len() / ch;
    let rc = 1.0 / (cutoff * 2.0 * PI);
    let dt = 1.0 / audio.sample_rate as f64;
    let alpha = rc / (rc + dt);
    let mut filtered = original.clone();
    let mut last: Vec<f64> = original[..ch].to_vec();
    for i in 1..frames {
        for (j, lj) in last.iter_mut().enumerate() {
            let offset = i * ch + j;
            *lj = alpha * (*lj + original[offset] - original[offset - ch]);
            filtered[offset] = clamp_to_int16(*lj).trunc();
        }
    }
    Ok(from_i16_grid(audio, &filtered))
}

/// Port of pydub `low_pass_filter(seg, cutoff)`.
pub fn low_pass(audio: &Audio, cutoff: f64) -> Result<Audio, &'static str> {
    check(audio, cutoff)?;
    let ch = audio.channels as usize;
    let original = to_i16_grid(audio);
    let frames = original.len() / ch;
    let rc = 1.0 / (cutoff * 2.0 * PI);
    let dt = 1.0 / audio.sample_rate as f64;
    let alpha = dt / (rc + dt);
    let mut filtered = original.clone();
    let mut last: Vec<f64> = original[..ch].to_vec();
    for i in 1..frames {
        for (j, lj) in last.iter_mut().enumerate() {
            let offset = i * ch + j;
            *lj += alpha * (original[offset] - *lj);
            filtered[offset] = lj.trunc();
        }
    }
    Ok(from_i16_grid(audio, &filtered))
}

/// Port of `band_pass_filer(low, high, audio)`: high-pass at `low`, then low-pass at `high`.
pub fn band_pass(audio: &Audio, low: f64, high: f64) -> Result<Audio, &'static str> {
    let lows = high_pass(audio, low)?;
    low_pass(&lows, high)
}

/// Python's `min(max(x, lo), hi)` on the int16 range; the caller truncates afterwards.
fn clamp_to_int16(x: f64) -> f64 {
    x.clamp(INT16_MIN, INT16_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(samples: Vec<i16>, channels: u16, sample_rate: u32) -> Audio {
        Audio {
            samples: samples.iter().map(|&v| v as f32 / 32768.0).collect(),
            channels,
            sample_rate,
        }
    }

    fn grid(a: &Audio) -> Vec<i32> {
        a.samples
            .iter()
            .map(|&v| (v as f64 * 32768.0).round() as i32)
            .collect()
    }

    #[test]
    fn low_pass_keeps_a_constant_signal_exactly() {
        let a = audio(vec![1000; 50], 1, 44100);
        assert_eq!(grid(&low_pass(&a, 3000.0).unwrap()), vec![1000; 50]);
    }

    #[test]
    fn high_pass_of_constant_decays_to_zero_after_frame_zero() {
        let a = audio(vec![1000; 5000], 1, 44100);
        let out = grid(&high_pass(&a, 200.0).unwrap());
        assert_eq!(
            out[0], 1000,
            "frame 0 keeps the input sample (pydub state init)"
        );
        assert!(out[1..].iter().all(|&v| v.abs() <= 1000));
        assert!(
            out[4999].abs() <= 1,
            "tail {} should settle to zero",
            out[4999]
        );
    }

    #[test]
    fn high_pass_output_clamped_to_int16_range() {
        // A full-scale step through a low cutoff can overshoot; the output must stay in range.
        let mut s = vec![-32768i16; 200];
        s.extend(vec![32767i16; 200]);
        let out = grid(&high_pass(&audio(s, 1, 44100), 50.0).unwrap());
        assert!(out.iter().all(|&v| (-32768..=32767).contains(&v)));
    }

    #[test]
    fn stereo_channels_filter_independently() {
        let left: Vec<i16> = (0..300).map(|i| ((i * 37) % 2000) as i16 - 1000).collect();
        let right: Vec<i16> = (0..300).map(|i| ((i * 91) % 3000) as i16 - 1500).collect();
        let mut inter = Vec::new();
        for i in 0..300 {
            inter.push(left[i]);
            inter.push(right[i]);
        }
        let st = grid(&band_pass(&audio(inter, 2, 22050), 200.0, 3000.0).unwrap());
        let ml = grid(&band_pass(&audio(left, 1, 22050), 200.0, 3000.0).unwrap());
        let mr = grid(&band_pass(&audio(right, 1, 22050), 200.0, 3000.0).unwrap());
        for i in 0..300 {
            assert_eq!(st[2 * i], ml[i], "left frame {i}");
            assert_eq!(st[2 * i + 1], mr[i], "right frame {i}");
        }
    }

    #[test]
    fn rejects_bad_cutoff_and_empty_layout() {
        let a = audio(vec![0; 10], 1, 44100);
        assert!(high_pass(&a, 0.0).is_err());
        assert!(low_pass(&a, f64::NAN).is_err());
        let empty = Audio {
            samples: vec![],
            channels: 0,
            sample_rate: 44100,
        };
        assert!(band_pass(&empty, 200.0, 3000.0).is_err());
    }
}
