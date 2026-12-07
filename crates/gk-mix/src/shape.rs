//! Grain shape of the `rw` mixer: reverse (`amc rv`) and the attack/release envelope (`amc env`).
//!
//! Port of `automixer/effects/grain_shape.py` (`maybe_reverse`, `apply_envelope`) as used by
//! `default_mixer._create_chunk`, for one channel. Python's order per grain: slice the source
//! `[start, start + cut)`, reverse, band-filter, stretch to the slot (snap) or lay it at the start
//! of a silent slot (no snap), then the envelope on the whole slot. The envelope is pydub's
//! `fade_in(t).fade_out(t)` with `t = int(len * pct / 100)` clamped to `len // 2`.
//!
//! pydub's fade gains: a linear ramp of amplitude from `db_to_float(-120)` (1e-6) to 1 on the fade-in
//! and back on the fade-out. Tapers over 100 ms step once per millisecond, shorter ones once per
//! frame, and the frame and millisecond positions are pydub's `ms * (rate / 1000.0)` floored.

use crate::{band_filter, ms_to_frames};
use gk_audio::Audio;
use gk_grains::Plan;

/// `db_to_float(-120)`: the fade's silent end.
const SILENT_GAIN: f64 = 1e-6;
/// Tapers longer than this use one gain step per millisecond (pydub `fade`).
const COARSE_FADE_MS: i64 = 100;

/// pydub's `_parse_position` for a millisecond position: `int(ms * (rate / 1000.0))`.
fn frame_of_ms(ms: i64, rate: u32) -> usize {
    (ms as f64 * (f64::from(rate) / 1000.0)) as usize
}

/// Per-frame gains of pydub's `fade_in(duration)` on a segment (from -120 dB to 0 dB).
fn fade_in_gains(gain: &mut [f64], rate: u32, duration: i64) {
    if duration > COARSE_FADE_MS {
        let step = (1.0 - SILENT_GAIN) / duration as f64;
        for i in 0..duration {
            let volume = SILENT_GAIN + step * i as f64;
            gain[frame_of_ms(i, rate)..frame_of_ms(i + 1, rate)].fill(volume);
        }
    } else {
        let fade_frames = duration as f64 * (f64::from(rate) / 1000.0);
        let step = (1.0 - SILENT_GAIN) / fade_frames;
        for (i, g) in gain[..fade_frames as usize].iter_mut().enumerate() {
            *g = SILENT_GAIN + step * i as f64;
        }
    }
}

/// Per-frame gains of pydub's `fade_out(duration)` on a segment of `len_ms` (0 dB to -120 dB). Returns
/// the frame count pydub's output keeps. A taper of at most 100 ms keeps `int(start_frame) + int(fade_frames)`
/// frames: pydub's per-frame branch emits only `int(fade_frames)` faded frames and has no tail, so the
/// last frame of a 120 ms grain is dropped (this is why the rw env golden has 28 frames fewer than 28
/// grains of 2646). The coarse branch keeps every frame.
fn fade_out_gains(gain: &mut [f64], rate: u32, len_ms: i64, duration: i64) -> usize {
    let start = len_ms - duration;
    if duration > COARSE_FADE_MS {
        let step = (SILENT_GAIN - 1.0) / duration as f64;
        for i in 0..duration {
            let volume = 1.0 + step * i as f64;
            gain[frame_of_ms(start + i, rate)..frame_of_ms(start + i + 1, rate)].fill(volume);
        }
        gain.len()
    } else {
        let start_frame = start as f64 * (f64::from(rate) / 1000.0);
        let end_frame = len_ms as f64 * (f64::from(rate) / 1000.0);
        let fade_frames = end_frame - start_frame;
        let step = (SILENT_GAIN - 1.0) / fade_frames;
        let first = start_frame as usize;
        let n = fade_frames as usize;
        for (i, g) in gain[first..first + n].iter_mut().enumerate() {
            *g = 1.0 + step * i as f64;
        }
        first + n
    }
}

/// Port of `apply_envelope(seg, pct)` on one slot of `length_ms`. `samples` holds interleaved frames
/// of `channels`. `pct <= 0` and a zero taper are no-ops; the same frame gain applies to every
/// channel, as pydub's per-frame `audioop.mul` does. The slot is shortened to the frames pydub keeps.
pub fn apply_envelope(
    samples: &mut Vec<f32>,
    channels: usize,
    rate: u32,
    length_ms: i64,
    pct: f64,
) {
    if pct <= 0.0 || length_ms <= 0 || channels == 0 {
        return;
    }
    let taper = ((length_ms as f64 * (pct / 100.0)) as i64).clamp(0, length_ms / 2);
    if taper <= 0 {
        return;
    }
    let frames = samples.len() / channels;
    let mut gain = vec![1.0f64; frames];
    // pydub applies fade_in then fade_out to its output; the two taper regions do not overlap
    // (taper <= len / 2), so writing each region's gains into one vector is the same.
    fade_in_gains(&mut gain, rate, taper);
    let kept = fade_out_gains(&mut gain, rate, length_ms, taper).min(frames);
    samples.truncate(kept * channels);
    for (f, g) in gain.iter().take(kept).enumerate() {
        for c in 0..channels {
            samples[f * channels + c] *= *g as f32;
        }
    }
}

/// The envelope of one mono int16 grain (Python `apply_envelope` on the int16 segment): the same fade
/// gains as [`apply_envelope`], each sample `floor(x * gain)` saturated to int16 (`audioop.mul`). Returns
/// the frames pydub keeps. `pct <= 0` and a zero taper return the grain unchanged.
pub fn apply_envelope_i16(samples: &[i16], rate: u32, length_ms: i64, pct: f64) -> Vec<i16> {
    if pct <= 0.0 || length_ms <= 0 {
        return samples.to_vec();
    }
    let taper = ((length_ms as f64 * (pct / 100.0)) as i64).clamp(0, length_ms / 2);
    if taper <= 0 {
        return samples.to_vec();
    }
    // `length_ms` is pydub's `len`, rounded, so it can end past or before the last frame (a tempo-changed
    // grain). pydub's slices then pad with silence or drop the extra frames; do the same before the gains.
    let mut samples = samples.to_vec();
    samples.resize(ms_to_frames(length_ms, rate), 0);
    let mut gain = vec![1.0f64; samples.len()];
    fade_in_gains(&mut gain, rate, taper);
    let kept = fade_out_gains(&mut gain, rate, length_ms, taper).min(samples.len());
    samples[..kept]
        .iter()
        .zip(&gain)
        .map(|(&x, &g)| (f64::from(x) * g).floor().clamp(-32768.0, 32767.0) as i16)
        .collect()
}

/// Python `band_pass_filer` on a mono int16 chunk (`high_pass` then `low_pass`, both in Hz). The filter output
/// sits on the int16 grid. An empty chunk stays empty.
pub fn band_i16(piece: &[i16], rate: u32, band: (f64, f64)) -> Result<Vec<i16>, &'static str> {
    if piece.is_empty() {
        return Ok(Vec::new());
    }
    let audio = Audio {
        samples: piece.iter().map(|&v| f32::from(v) / 32768.0).collect(),
        channels: 1,
        sample_rate: rate,
    };
    let filtered = gk_filter::band_pass(&audio, band.0, band.1)?;
    Ok(filtered
        .samples
        .iter()
        .map(|&v| (f64::from(v) * 32768.0).round().clamp(-32768.0, 32767.0) as i16)
        .collect())
}

/// One grain of an int16 mono plan (the audio side of Python `_create_grain` after the cut): the source
/// slice `[start, start + len)` truncated at the source end, reversed when `reverse`, laid at the start of
/// a silent slot of `len` frames, then the envelope when `shaped`. `shaped` is false when the source is no
/// longer than one grain: Python returns `audio[:grain_len]` there, with neither reverse nor envelope.
#[allow(clippy::too_many_arguments)]
pub fn cut_grain_i16(
    source: &[i16],
    rate: u32,
    start_ms: i64,
    len_ms: i64,
    reverse: bool,
    shaped: bool,
    env_pct: f64,
    band: Option<(f64, f64)>,
) -> Result<Vec<i16>, &'static str> {
    cut_grain_channels_i16(
        source,
        rate,
        start_ms,
        len_ms,
        reverse,
        shaped,
        env_pct,
        &[band],
    )
}

/// Python `_create_grain` for a `c` band list on one source: every channel cuts the SAME start, is reversed with
/// the grain's one decision, band-filtered when it names a band, and is overlaid (saturating add) into one slot;
/// the envelope runs once on the sum. A single `None` band is the plain grain of `cut_grain_i16`.
#[allow(clippy::too_many_arguments)]
pub fn cut_grain_channels_i16(
    source: &[i16],
    rate: u32,
    start_ms: i64,
    len_ms: i64,
    reverse: bool,
    shaped: bool,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
) -> Result<Vec<i16>, &'static str> {
    let slot = ms_to_frames(len_ms, rate);
    // pydub cuts `audio[start:start+len]` as floor(start) .. floor(start + len), which can be one frame
    // longer than the slot. Python reverses that whole chunk and overlays it on the slot, keeping the
    // slot's first frames, so the reverse (and the band, which runs on the chunk) must cover the full chunk.
    let begin = ms_to_frames(start_ms, rate).min(source.len());
    let end = ms_to_frames(start_ms + len_ms, rate)
        .min(source.len())
        .max(begin);
    let mut grain = vec![0i16; slot];
    for band in bands {
        let mut piece = source[begin..end].to_vec();
        if reverse {
            piece.reverse();
        }
        if let Some(band) = band {
            piece = band_i16(&piece, rate, *band)?;
        }
        piece.truncate(slot);
        piece.resize(slot, 0);
        for (dst, &v) in grain.iter_mut().zip(&piece) {
            *dst = dst.saturating_add(v);
        }
    }
    Ok(if shaped {
        apply_envelope_i16(&grain, rate, len_ms, env_pct)
    } else {
        grain
    })
}

/// Reverse the frames of an interleaved slice in place.
fn reverse_frames(samples: &mut [f32], channels: usize) {
    let frames = samples.len() / channels;
    for f in 0..frames / 2 {
        let (a, b) = (f * channels, (frames - 1 - f) * channels);
        for c in 0..channels {
            samples.swap(a + c, b + c);
        }
    }
}

/// `rw` render with the grain shape: each grain is the source slice `[start, start + cut)` (pydub's
/// frame floors), reversed when the plan says so, band-filtered, then laid into its slot: stretched
/// to exactly the slot by `snap_to_length` when `snap`, else padded or cut to the slot. The envelope
/// (`env_pct`, percent of the slot) is applied to each slot. Grains are concatenated in plan order
/// and cut to `output_ms`.
///
/// With `grain_speed != 1` (`amc ss`) each finished slot is tempo-changed first and the envelope is a
/// percentage of the STRETCHED length (Python `_create_chunk` order: reverse, band, snap, tempo,
/// envelope). The stretched slots are concatenated and cut to the plan's target only.
pub fn render_rw_shaped(
    source: &Audio,
    plan: &Plan,
    snap: bool,
    env_pct: f64,
    band: Option<(f64, f64)>,
    grain_speed: f64,
) -> Result<Audio, &'static str> {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    let mut samples: Vec<f32> = Vec::new();
    for grain in &plan.grains {
        let slot_frames = ms_to_frames(grain.length_ms, rate);
        let src_begin = ms_to_frames(grain.start_ms, rate).min(src_frames);
        let src_end =
            crate::cut_end_frames(grain.start_ms, grain.cut_exact_ms, rate).min(src_frames);
        let mut piece = Audio {
            samples: source.samples[src_begin * ch..src_end.max(src_begin) * ch].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        let mut slot = vec![0.0f32; slot_frames * ch];
        if !piece.samples.is_empty() {
            if grain.reversed {
                reverse_frames(&mut piece.samples, ch);
            }
            let filtered = band_filter(piece, band)?;
            let laid = if snap && filtered.frames() != slot_frames {
                gk_stretch::snap_to_length(&filtered, grain.length_ms as u32)?
            } else {
                filtered
            };
            let n = laid.frames().min(slot_frames) * ch;
            slot[..n].copy_from_slice(&laid.samples[..n]);
        }
        if grain_speed != 1.0 {
            let chunk = Audio {
                samples: slot,
                channels: source.channels,
                sample_rate: rate,
            };
            let mut slot = gk_stretch::change_tempo(&chunk, grain_speed)?.samples;
            let len_ms = crate::stretched_grain_ms(grain.length_ms, rate, grain_speed);
            if env_pct > 0.0 {
                // pydub's `len` is rounded, so its fade slices pad or drop a few frames.
                slot.resize(ms_to_frames(len_ms, rate) * ch, 0.0);
                apply_envelope(&mut slot, ch, rate, len_ms, env_pct);
            }
            samples.extend_from_slice(&slot);
            continue;
        }
        apply_envelope(&mut slot, ch, rate, grain.length_ms, env_pct);
        // A short fade keeps one frame fewer than the slot (see `fade_out_gains`), and Python
        // concatenates the shortened grain, so no padding here.
        samples.extend_from_slice(&slot);
    }
    let cut_ms = if grain_speed == 1.0 {
        Some(plan.output_ms)
    } else {
        plan.target_ms
    };
    if let Some(t) = cut_ms {
        samples.truncate(ms_to_frames(t, rate) * ch);
    }
    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Python `automixer/utils.py` `slice_source` on a mono int16 source. A channel with `source2` and a loaded
/// second source takes `src2` and WRAPS: the start is taken modulo the source length in ms, and a slice that
/// runs past the end continues from the top (every call returns `len_ms` of audio). Every other channel takes
/// the primary source and TRUNCATES at its end, as the legacy pydub slice did. `src2` is `None` when no second
/// source is loaded, which makes a `source2` channel fall back to the primary path, as Python does.
/// Times are whole ms; frames follow `ms_to_frames`, the same floor used by `cut_grain_i16`.
pub fn slice_source(
    primary: &[i16],
    src2: Option<&[i16]>,
    rate: u32,
    source2: bool,
    start_ms: i64,
    len_ms: i64,
) -> Vec<i16> {
    if len_ms <= 0 {
        return Vec::new();
    }
    match src2 {
        Some(src) if source2 => {
            // pydub len(seg) in ms is floor(frames * 1000 / rate).
            let n_ms = (src.len() as u128 * 1000 / rate as u128) as i64;
            if n_ms <= 0 {
                return vec![0; ms_to_frames(len_ms, rate)];
            }
            let start = start_ms.rem_euclid(n_ms);
            let end = start + len_ms;
            let slice = |a: i64, b: i64| -> &[i16] {
                let fa = ms_to_frames(a, rate).min(src.len());
                let fb = ms_to_frames(b, rate).min(src.len()).max(fa);
                &src[fa..fb]
            };
            if end <= n_ms {
                slice(start, end).to_vec()
            } else {
                let mut out = slice(start, n_ms).to_vec();
                out.extend_from_slice(slice(0, end - n_ms));
                out
            }
        }
        _ => {
            let begin = ms_to_frames(start_ms, rate).min(primary.len());
            let end = ms_to_frames(start_ms + len_ms, rate)
                .min(primary.len())
                .max(begin);
            primary[begin..end].to_vec()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_grain_takes_pydub_chunk_not_the_first_slot_frames() {
        // 49 ms at 22050 Hz: the slot is 1080 frames, but pydub's chunk audio[2814:2863] is
        // floor(62048.7)..floor(63129.15) = 1081 frames. Python reverses the chunk, then keeps the slot's
        // first 1080 frames: out[0] is source frame 63128, out[1079] is source frame 62049.
        let src: Vec<i16> = (0..64000).map(|i| (i % 30000) as i16).collect();
        let out = cut_grain_i16(&src, 22050, 2814, 49, true, false, 0.0, None).unwrap();
        assert_eq!(out.len(), 1080);
        assert_eq!(out[0], 3128);
        assert_eq!(out[1079], 2049);
        // Forward keeps the first slot frames of the same chunk.
        let fwd = cut_grain_i16(&src, 22050, 2814, 49, false, false, 0.0, None).unwrap();
        assert_eq!(fwd[0], 2048);
        assert_eq!(fwd[1079], 3127);
    }

    #[test]
    fn reverse_flips_frames_per_channel() {
        let mut s = vec![1.0f32, 10.0, 2.0, 20.0, 3.0, 30.0];
        reverse_frames(&mut s, 2);
        assert_eq!(s, vec![3.0, 30.0, 2.0, 20.0, 1.0, 10.0]);
    }

    #[test]
    fn envelope_tapers_both_edges_and_keeps_the_middle() {
        // 120 ms at 22050 Hz = 2646 frames; 8% = int(9.6) = 9 ms taper, 198 frames of ramp.
        let mut s = vec![1.0f32; 2646];
        apply_envelope(&mut s, 1, 22050, 120, 8.0);
        // pydub keeps int(start_frame) + int(fade_frames) = 2447 + 198 frames.
        assert!(s[0] < 0.001, "first frame near silent: {}", s[0]);
        assert_eq!(s.len(), 2645);
        assert_eq!(s[198], 1.0);
        // The last kept frame is still 1 - 197 / 198.45 ~ 0.0074 of full scale (pydub stops there).
        assert!(s[2644] < 0.01, "last frame near silent: {}", s[2644]);
        // The ramp rises: frame 100 is in the middle of the attack.
        assert!(s[50] < s[100] && s[100] < 1.0);
    }

    #[test]
    fn envelope_is_a_noop_at_zero() {
        let mut s = vec![0.5f32; 100];
        apply_envelope(&mut s, 1, 22050, 120, 0.0);
        assert_eq!(s.len(), 100);
        assert!(s.iter().all(|x| *x == 0.5));
    }

    #[test]
    fn channel_list_sums_each_band_into_one_grain_before_the_envelope() {
        // Unshaped: the grain with [None, band] is the saturating sum of the two single-channel grains (Python
        // overlays each channel chunk onto one silent grain). A single None band equals the plain cut.
        let src: Vec<i16> = (0..4410).map(|i| ((i * 37) % 2000) as i16 - 1000).collect();
        let band = (200.0, 3000.0);
        let plain = cut_grain_i16(&src, 44100, 10, 50, true, false, 0.0, None).unwrap();
        let only_none =
            cut_grain_channels_i16(&src, 44100, 10, 50, true, false, 0.0, &[None]).unwrap();
        assert_eq!(plain, only_none);
        let a = cut_grain_i16(&src, 44100, 10, 50, true, false, 0.0, None).unwrap();
        let b = cut_grain_i16(&src, 44100, 10, 50, true, false, 0.0, Some(band)).unwrap();
        let both =
            cut_grain_channels_i16(&src, 44100, 10, 50, true, false, 0.0, &[None, Some(band)])
                .unwrap();
        let expected: Vec<i16> = a
            .iter()
            .zip(&b)
            .map(|(x, y)| x.saturating_add(*y))
            .collect();
        assert_eq!(both, expected);
        assert_eq!(both.len(), plain.len());
    }

    /// `l 1100 ss 0.6 m q` panicked: the stretched grain's rounded length ends past its last frame.
    #[test]
    fn envelope_pads_or_drops_to_the_rounded_length() {
        // 2352 frames at 22050 Hz round to 107 ms = 2359 frames; the fine fade keeps int + int of them.
        let short = apply_envelope_i16(&[1000i16; 2352], 22050, 107, 8.0);
        assert_eq!(short.len(), 2358);
        assert_eq!(short[1000], 1000);
        // 2360 frames at 22050 Hz round to 107 ms: the coarse fade (taper > 100 ms) drops the extra frame.
        let long = apply_envelope_i16(&[1000i16; 22061], 22050, 1000, 20.0);
        assert_eq!(long.len(), 22050);
    }

    #[test]
    fn slice_source_primary_truncates_at_end() {
        // 1000 ms at 1000 Hz: frame i holds value i. A 200 ms grain from 950 ms keeps only 50 frames.
        let primary: Vec<i16> = (0..1000).map(|i| i as i16).collect();
        let got = slice_source(&primary, None, 1000, false, 950, 200);
        assert_eq!(got.len(), 50);
        assert_eq!(got[0], 950);
        assert_eq!(got[49], 999);
    }

    #[test]
    fn slice_source_source2_wraps_from_the_top() {
        // src2: 100 ms at 1000 Hz (frames 0..100). Start 90 ms, length 30 ms: 10 frames from the end,
        // then 20 frames from the top, always 30 frames long.
        let primary: Vec<i16> = vec![-1; 1000];
        let src2: Vec<i16> = (0..100).map(|i| i as i16).collect();
        let got = slice_source(&primary, Some(&src2), 1000, true, 90, 30);
        assert_eq!(got.len(), 30);
        assert_eq!(got[0], 90);
        assert_eq!(got[9], 99);
        assert_eq!(got[10], 0);
        assert_eq!(got[29], 19);
    }

    #[test]
    fn slice_source_start_wraps_modulo_source_length() {
        // A start past the end of src2 is taken modulo its 100 ms length: 230 ms is 30 ms.
        let primary: Vec<i16> = vec![-1; 1000];
        let src2: Vec<i16> = (0..100).map(|i| i as i16).collect();
        let got = slice_source(&primary, Some(&src2), 1000, true, 230, 10);
        assert_eq!(got, (30..40).map(|i| i as i16).collect::<Vec<_>>());
    }

    #[test]
    fn slice_source2_without_loaded_source_falls_back_to_primary() {
        let primary: Vec<i16> = (0..1000).map(|i| i as i16).collect();
        let got = slice_source(&primary, None, 1000, true, 950, 200);
        assert_eq!(got.len(), 50);
    }
}
