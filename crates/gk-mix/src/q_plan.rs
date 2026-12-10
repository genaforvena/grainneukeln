//! The draw plan of the quantized mixer (`m q`, Python `automixer/mixers/quantized_mixer.py::mix`), with no
//! audio: which slot each grain is placed on, where its source cut starts, and the order the random
//! draws happen in. The audio side (slicing, overlay, gain) is separate.
//!
//! Draw order is Python's: one `random.choice` per HIT slot over the onset candidates, then one per REST
//! slot (gap-fill) over the remnant candidates. When no candidate exists, Python falls back to
//! `random.randint(0, max_start)`. When the source is shorter than one grain, no draw happens and the
//! cut starts at 0. Each grain whose source is longer than one grain then draws `random()` for reverse
//! (Python `maybe_reverse`, only when `reverse_prob > 0`), right after its start draw.

use crate::pyrandom::PyRandom;
use crate::quantize::{euclidean, grid_slots};
use crate::shape::{apply_envelope_i16, band_i16, cut_grain_channels_i16, slice_source};
use gk_grains::Edit;

/// One grain of the plan: placed at `place_ms` on the output, cut from the source at `start_ms`, `len_ms` long.
/// `reverse` is the reverse draw; `shaped` is false when the source is no longer than one grain (Python
/// returns the bare slice then: no reverse, no envelope).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QGrain {
    pub place_ms: i64,
    pub start_ms: i64,
    pub len_ms: i64,
    /// Python `_create_grain`'s cut length: `len_ms`, or the snap cut (onset to next onset, clamped to
    /// 0.5x..1.5x) when the grain is snapped, which is then stretched back to `len_ms`.
    pub cut_ms: i64,
    pub fill: bool,
    pub reverse: bool,
    pub shaped: bool,
    /// Python `slot_idx`: the pattern slot the grain sits in, which picks its accent (`acc`).
    pub slot: usize,
}

/// Python `grain_len = max(1, int(round(slot_ms)))` (round half to even).
pub fn grain_len_for(slot_ms: f64) -> i64 {
    (slot_ms.round_ties_even() as i64).max(1)
}

/// Python `_remnants`: midpoints between consecutive snapped onsets that fall inside the cuttable range.
pub fn remnants(onsets: &[i64], audio_ms: i64, grain_len: i64) -> Vec<i64> {
    let max_start = (audio_ms - grain_len).max(0);
    let mut pts: Vec<i64> = onsets
        .iter()
        .copied()
        .filter(|&o| 0 <= o && o <= max_start)
        .collect();
    pts.sort_unstable();
    pts.dedup();
    pts.windows(2)
        .filter_map(|w| {
            let mid = (w[0] + w[1]).div_euclid(2);
            (mid != w[0] && mid != w[1]).then_some(mid)
        })
        .collect()
}

/// One grain's draws in Python `_create_grain` order: the source pick, then the reverse decision. Returns
/// `(start_ms, reverse, shaped)`. The reverse `random()` is drawn only when the source is longer than one
/// grain and `reverse_prob > 0` (Python `maybe_reverse` short-circuits otherwise).
pub(crate) fn pick_grain(
    rng: &mut PyRandom,
    candidates: &[i64],
    audio_ms: i64,
    grain_len: i64,
    reverse_prob: f64,
) -> (i64, bool, bool) {
    let start = pick_start(rng, candidates, audio_ms, grain_len);
    let shaped = audio_ms - grain_len > 0;
    let reverse = shaped && reverse_prob > 0.0 && rng.random() < reverse_prob;
    (start, reverse, shaped)
}

/// Python `_create_grain`'s source pick: `random.choice(candidates)`, or `random.randint(0, max_start)`
/// with no candidates, or 0 when the audio is no longer than one grain (no draw).
pub(crate) fn pick_start(
    rng: &mut PyRandom,
    candidates: &[i64],
    audio_ms: i64,
    grain_len: i64,
) -> i64 {
    let max_start = audio_ms - grain_len;
    if max_start <= 0 {
        return 0;
    }
    if candidates.is_empty() {
        rng.randint(0, max_start)
    } else {
        candidates[rng.choice_index(candidates.len())]
    }
}

/// Python `_create_grain`'s snap cut length (`snap` on, and the candidate pool non-empty): the natural
/// transient unit from `start` to the next pool onset (`onsets`, the full pool, not the candidates; `grain_len`
/// when none is later), capped at the end of the audio, then clamped to 0.5x..1.5x `grain_len` and truncated
/// as Python's `int(...)`. The grain is then pitch-preservingly stretched back to `grain_len` (not here).
/// `onsets` must be sorted ascending: the next onset is found by binary search, so a plan costs O(grains log onsets)
/// instead of O(grains x onsets).
pub fn snap_cut_len(start: i64, onsets: &[i64], audio_ms: i64, grain_len: i64) -> i64 {
    debug_assert!(
        onsets.windows(2).all(|w| w[0] <= w[1]),
        "snap_cut_len needs sorted onsets"
    );
    let next = onsets.get(onsets.partition_point(|&o| o <= start)).copied();
    let raw = next.map_or(grain_len, |o| o - start);
    let capped = raw.min(audio_ms - start).max(1) as f64;
    let g = grain_len as f64;
    capped.min(g * 1.5).max(g * 0.5).trunc() as i64
}

/// Python `automixer/effects/groove.py` `swing_offset`: off-beats (odd slots) are delayed by
/// `max(0, (swing - 50) / 50) * sub_ms`; on-beats and `swing <= 50` never move.
pub fn swing_offset(slot_index: usize, swing_pct: f64, sub_ms: f64) -> f64 {
    if slot_index.is_multiple_of(2) {
        return 0.0;
    }
    let delay_fraction = ((swing_pct - 50.0) / 50.0).max(0.0);
    delay_fraction * sub_ms
}

/// The `m q` plan for one mix. `pattern` is the cyclic hit/rest pattern (use [`euclidean`] for `E(k, n)`),
/// `beat_period` the beat in ms (0 means the caller falls back to the grain length, as Python does),
/// `onsets` the snapped source onsets in ms. Requires `rng` seeded as Python's `random.seed(seed)`.
#[allow(clippy::too_many_arguments)]
pub fn plan_q(
    beat_period: f64,
    pattern: &[u8],
    total_ms: i64,
    cycle_beats: f64,
    onsets: &[i64],
    fill: bool,
    swing_pct: f64,
    reverse_prob: f64,
    snap: bool,
    tempo_change: bool,
    rng: &mut PyRandom,
) -> Vec<QGrain> {
    let n = pattern.len();
    if n == 0 || total_ms <= 0 {
        return Vec::new();
    }
    let cycle_beats = if cycle_beats <= 0.0 { 1.0 } else { cycle_beats };
    let slot_ms = beat_period * cycle_beats / n as f64;
    if slot_ms <= 0.0 {
        return Vec::new();
    }
    let grain_len = grain_len_for(slot_ms);
    let audio_ms = total_ms;
    let max_start = audio_ms - grain_len;
    let cand: Vec<i64> = onsets
        .iter()
        .copied()
        .filter(|&o| 0 <= o && o <= max_start)
        .collect();
    let rem = if fill {
        remnants(onsets, audio_ms, grain_len)
    } else {
        Vec::new()
    };
    let rem_cand: Vec<i64> = rem
        .iter()
        .copied()
        .filter(|&o| 0 <= o && o <= max_start)
        .collect();

    let mut sorted_onsets = onsets.to_vec();
    sorted_onsets.sort_unstable();
    let mut out = Vec::new();
    for pos in grid_slots(beat_period, pattern, total_ms as f64, cycle_beats) {
        let (start, reverse, shaped) = pick_grain(rng, &cand, audio_ms, grain_len, reverse_prob);
        let cut_ms = if snap && shaped && !cand.is_empty() {
            snap_cut_len(start, &sorted_onsets, audio_ms, grain_len)
        } else {
            grain_len
        };
        if (shaped && cut_ms != grain_len) || tempo_change {
            rng.consume_effects_import();
        }
        // Python `int(round(pos + swing_offset(slot_idx, ...)))`: the slot index is round(pos / slot_ms).
        let slot_idx = (pos / slot_ms).round_ties_even() as usize;
        let offset = swing_offset(slot_idx, swing_pct, slot_ms);
        out.push(QGrain {
            place_ms: (pos + offset).round_ties_even() as i64,
            start_ms: start,
            len_ms: grain_len,
            cut_ms,
            fill: false,
            reverse,
            shaped,
            slot: slot_idx,
        });
    }
    if fill {
        let num_slots = (total_ms as f64 / slot_ms).floor() as usize;
        let hits = euclidean_hits(pattern);
        for i in 0..num_slots {
            if hits[i % n] {
                continue;
            }
            let pos = i as f64 * slot_ms;
            let (start, reverse, shaped) =
                pick_grain(rng, &rem_cand, audio_ms, grain_len, reverse_prob);
            // Python `_create_grain` with the remnant pool as `onsets` and `candidates`: the snap cut uses the remnants.
            let cut_ms = if snap && shaped && !rem_cand.is_empty() {
                snap_cut_len(start, &rem, audio_ms, grain_len)
            } else {
                grain_len
            };
            if (shaped && cut_ms != grain_len) || tempo_change {
                rng.consume_effects_import();
            }
            let offset = swing_offset(i, swing_pct, slot_ms);
            out.push(QGrain {
                place_ms: (pos + offset).round_ties_even() as i64,
                start_ms: start,
                len_ms: grain_len,
                cut_ms,
                fill: true,
                reverse,
                shaped,
                slot: i,
            });
        }
    }
    out
}

/// The second source of a `m q` `c` list with `2:` bands (Python `slice_source` with `source2=True`): `channels`
/// is int16 per channel at the primary's rate and channel count, and `band_source2[k]` is true when band `k` cuts from it instead of the primary.
#[derive(Clone, Copy, Debug)]
pub struct Src2<'a> {
    /// The `src2` clip, one slice per channel (same channel count as the primary).
    pub channels: &'a [Vec<i16>],
    pub band_source2: &'a [bool],
}

/// One mono grain with `2:` bands (Python `_create_grain`): every band cuts `[start, start + len)` from its own
/// source (src2 with `slice_source`'s modulo wrap), the whole grain is reversed or not as one, each band is
/// band-filtered and the bands are overlaid with int16 saturation, then the envelope applies when `shaped`.
#[allow(clippy::too_many_arguments)]
fn cut_grain_src2_i16(
    primary: &[i16],
    src2: &[i16],
    band_source2: &[bool],
    rate: u32,
    start_ms: i64,
    len_ms: i64,
    reverse: bool,
    shaped: bool,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
) -> Result<Vec<i16>, &'static str> {
    let slot = crate::ms_to_frames(len_ms, rate);
    let begin = crate::ms_to_frames(start_ms, rate).min(primary.len());
    let end = crate::ms_to_frames(start_ms + len_ms, rate)
        .min(primary.len())
        .max(begin);
    let mut grain = vec![0i16; slot];
    for (k, band) in bands.iter().enumerate() {
        let mut piece = if band_source2.get(k).copied().unwrap_or(false) {
            slice_source(primary, Some(src2), rate, true, start_ms, len_ms)
        } else {
            primary[begin..end].to_vec()
        };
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

/// One grain cut per channel (Python `_create_grain` on the stereo `AudioSegment`): channel `c` is read from
/// `sources[c]`, or from `sources[ch - 1 - c]` when the grain is reversed (`audioop.reverse` swaps the channels).
/// `2:` bands read the same channel of `src2` (`slice_source`). Each channel is cut with the mono helpers.
#[allow(clippy::too_many_arguments)]
fn cut_channels_i16(
    sources: &[&[i16]],
    src2: Option<Src2>,
    rate: u32,
    start_ms: i64,
    len_ms: i64,
    reverse: bool,
    shaped: bool,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
) -> Result<Vec<Vec<i16>>, &'static str> {
    let ch = sources.len();
    let mut cuts = Vec::with_capacity(ch);
    for c in 0..ch {
        let idx = if reverse { ch - 1 - c } else { c };
        let cut = match src2 {
            Some(s2) if s2.band_source2.iter().any(|&b| b) => cut_grain_src2_i16(
                sources[idx],
                &s2.channels[idx],
                s2.band_source2,
                rate,
                start_ms,
                len_ms,
                reverse,
                shaped,
                env_pct,
                bands,
            )?,
            _ => cut_grain_channels_i16(
                sources[idx],
                rate,
                start_ms,
                len_ms,
                reverse,
                shaped,
                env_pct,
                bands,
            )?,
        };
        cuts.push(cut);
    }
    Ok(cuts)
}

/// Python `change_audioseg_tempo` then `apply_envelope` on one mono int16 slot: the phase-vocoder stretch
/// (f32 on `x / 2**15`), rounded back to int16 on `2**15 - 1`, then the envelope sized by the stretched
/// grain's length in whole milliseconds (pydub `len`, rounded), which is what `apply_envelope` slices.
pub(crate) fn stretch_grain_i16(
    piece: &[i16],
    rate: u32,
    speed: f64,
    env_pct: f64,
) -> Result<Vec<i16>, &'static str> {
    stretch_grain_channels_i16(piece, 1, rate, speed, env_pct)
}

/// [`stretch_grain_i16`] over interleaved `channels`: Python `change_audioseg_tempo` stretches each channel
/// (librosa per channel), then `apply_envelope` on the stereo segment, which is the same gain on every channel.
pub(crate) fn stretch_grain_channels_i16(
    piece: &[i16],
    channels: u16,
    rate: u32,
    speed: f64,
    env_pct: f64,
) -> Result<Vec<i16>, &'static str> {
    let audio = gk_audio::Audio {
        samples: piece.iter().map(|&x| f32::from(x) / 32768.0).collect(),
        channels,
        sample_rate: rate,
    };
    let stretched = gk_stretch::change_tempo(&audio, speed)?;
    let samples: Vec<i16> = stretched
        .samples
        .iter()
        .map(|&v| (v * 32768.0).round_ties_even().clamp(-32767.0, 32767.0) as i16)
        .collect();
    let len_ms = (samples.len() as f64 * 1000.0 / (f64::from(rate) * f64::from(channels)))
        .round_ties_even() as i64;
    Ok(envelope_interleaved_i16(
        &samples, channels, rate, len_ms, env_pct,
    ))
}

/// `apply_envelope_i16` on interleaved `channels`, one channel at a time. The gain depends only on the frame
/// index, so this equals pydub's frame-wise fade on the whole segment.
pub(crate) fn envelope_interleaved_i16(
    samples: &[i16],
    channels: u16,
    rate: u32,
    length_ms: i64,
    pct: f64,
) -> Vec<i16> {
    if channels == 1 {
        return apply_envelope_i16(samples, rate, length_ms, pct);
    }
    let ch = usize::from(channels);
    // The envelope pads or trims each channel to `length_ms` (pydub `len`), which can differ from the input frame count.
    let per_channel: Vec<Vec<i16>> = (0..ch)
        .map(|c| {
            let mono: Vec<i16> = samples.iter().skip(c).step_by(ch).copied().collect();
            apply_envelope_i16(&mono, rate, length_ms, pct)
        })
        .collect();
    let frames = per_channel.iter().map(Vec::len).min().unwrap_or(0);
    let mut out = vec![0i16; frames * ch];
    for (c, mono) in per_channel.iter().enumerate() {
        for (f, &v) in mono.iter().take(frames).enumerate() {
            out[f * ch + c] = v;
        }
    }
    out
}

/// Python `snap_to_length(grain, grain_len)` then `change_audioseg_tempo` (when `ss` is not 1) and `apply_envelope`
/// on one snapped slot, interleaved over `channels`: the grain is stretched to exactly `target_ms`, quantised as the
/// tempo change is. Stereo is stretched per channel (`gk_stretch::time_stretch`) and enveloped per channel; the gain
/// depends only on the frame index, so this equals pydub's frame-wise fade on the interleaved segment.
pub(crate) fn snap_grain_i16(
    piece: &[i16],
    channels: u16,
    rate: u32,
    target_ms: i64,
    speed: f64,
    env_pct: f64,
) -> Result<Vec<i16>, &'static str> {
    let audio = gk_audio::Audio {
        samples: piece.iter().map(|&x| f32::from(x) / 32768.0).collect(),
        channels,
        sample_rate: rate,
    };
    let snapped = gk_stretch::snap_to_length(&audio, target_ms as u32)?;
    let samples: Vec<i16> = snapped
        .samples
        .iter()
        .map(|&v| (v * 32768.0).round_ties_even().clamp(-32767.0, 32767.0) as i16)
        .collect();
    if speed != 1.0 {
        return stretch_grain_channels_i16(&samples, channels, rate, speed, env_pct);
    }
    Ok(envelope_interleaved_i16(
        &samples, channels, rate, target_ms, env_pct,
    ))
}

/// Frames for `ms` at `rate` Hz, floored (pydub slicing and silence; same as `crate::ms_to_frames`).
fn frames_of(ms: i64, rate: u32) -> usize {
    crate::ms_to_frames(ms, rate)
}

/// Python `apply_gain(db)` on int16 mono, exactly as pydub's `audioop.mul`: `floor(x * 10**(db/20))`,
/// saturated to the int16 range. Checked against `audioop.mul` on all 65536 values (0 mismatches).
pub fn apply_gain_i16(x: i16, db: f64) -> i16 {
    let factor = 10f64.powf(db / 20.0);
    (f64::from(x) * factor)
        .floor()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

/// Render the `m q` plan on mono int16 source samples, the way Python builds the output: each grain is
/// the source slice `[start, start+len)` (truncated at the source end) in a silent slot of
/// `frames_of(len)` frames; fill grains are attenuated by `fill_gain_db`; slots are overlaid at
/// `frames_of(place)` with saturating int16 add (pydub `audioop.add`). The canvas is
/// `frames_of(canvas_ms)` long, with `canvas_ms = round(total + slot + grain)` as Python does.
#[allow(clippy::too_many_arguments)]
pub fn render_q_mono_i16(
    source: &[i16],
    rate: u32,
    plan: &[QGrain],
    total_ms: i64,
    slot_ms: f64,
    grain_len: i64,
    fill_gain_db: f64,
    env_pct: f64,
    band: Option<(f64, f64)>,
    accents: Option<&[f64]>,
) -> Result<Vec<i16>, &'static str> {
    render_q_mono_i16_speed(
        source,
        rate,
        plan,
        total_ms,
        slot_ms,
        grain_len,
        fill_gain_db,
        env_pct,
        &[band],
        1.0,
        accents,
    )
}

/// [`render_q_mono_i16`] with the per-grain `ss` speed (Python `sample_speed` in `_create_grain`). At speed
/// 1.0 the envelope is cut into the grain. Otherwise each shaped grain is cut (reverse, band) into its
/// slot, time-stretched by `change_audioseg_tempo`, and only then enveloped: pydub's fades run on the
/// stretched grain in whole milliseconds, so the envelope may keep fewer frames than the stretch made.
#[allow(clippy::too_many_arguments)]
pub fn render_q_mono_i16_speed(
    source: &[i16],
    rate: u32,
    plan: &[QGrain],
    total_ms: i64,
    slot_ms: f64,
    grain_len: i64,
    fill_gain_db: f64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accents: Option<&[f64]>,
) -> Result<Vec<i16>, &'static str> {
    render_q_channels_i16_speed(
        &[source],
        rate,
        plan,
        total_ms,
        slot_ms,
        grain_len,
        fill_gain_db,
        env_pct,
        bands,
        grain_speed,
        accents,
    )
}

/// [`render_q_mono_i16_speed`] for interleaved multi-channel sources, one int16 slice per channel of equal length.
/// Python's `_create_grain` draws the start and the reverse once and cuts every channel from them. A reversed
/// grain is `audioop.reverse` on the interleaved bytes (pydub `reverse`), which swaps the channels as well as
/// reversing time: output channel `c` takes the reversed cut of source channel `N-1-c`. The canvas is one flat
/// interleaved buffer and each grain lands at flat index `floor(place * N * rate / 1000)` (Python
/// `overlay_bit_identical`: `p = ms * channels * rate // 1000`), so an odd index starts a grain on the second
/// channel of a frame. Stretching (`ss`) is mono only and refuses with more than one channel.
#[allow(clippy::too_many_arguments)]
pub fn render_q_channels_i16_speed(
    sources: &[&[i16]],
    rate: u32,
    plan: &[QGrain],
    total_ms: i64,
    slot_ms: f64,
    grain_len: i64,
    fill_gain_db: f64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accents: Option<&[f64]>,
) -> Result<Vec<i16>, &'static str> {
    render_q_channels_i16_src2(
        sources,
        rate,
        plan,
        total_ms,
        slot_ms,
        grain_len,
        fill_gain_db,
        env_pct,
        bands,
        grain_speed,
        accents,
        None,
    )
}

/// The edit-list form of one q grain (the `m q` log row): what [`render_q_edits_i16_src2`] plays.
pub fn q_grain_edit(g: &QGrain) -> Edit {
    Edit {
        place_ms: g.place_ms,
        source_ms: g.start_ms,
        reversed: g.reverse,
        len_ms: g.len_ms,
        env_pct: 0,
        speed_milli: 1000,
        fill: g.fill,
        slot: g.slot,
        shaped: g.shaped,
        cut_ms: g.cut_ms,
        stream: 0,
        band: None,
    }
}

/// `render_q_channels_i16_speed` with an optional second source for the `2:` bands (`src2`), from a [`QGrain`] plan.
#[allow(clippy::too_many_arguments)]
pub fn render_q_channels_i16_src2(
    sources: &[&[i16]],
    rate: u32,
    plan: &[QGrain],
    total_ms: i64,
    slot_ms: f64,
    grain_len: i64,
    fill_gain_db: f64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accents: Option<&[f64]>,
    src2: Option<Src2>,
) -> Result<Vec<i16>, &'static str> {
    let edits: Vec<Edit> = plan.iter().map(q_grain_edit).collect();
    render_q_edits_i16_src2(
        sources,
        rate,
        &edits,
        total_ms,
        slot_ms,
        grain_len,
        fill_gain_db,
        env_pct,
        bands,
        grain_speed,
        accents,
        src2,
    )
}

/// The q renderer: plays the edit list (`gk_grains::Edit`, one row per grain) with the render arguments.
#[allow(clippy::too_many_arguments)]
pub fn render_q_edits_i16_src2(
    sources: &[&[i16]],
    rate: u32,
    plan: &[Edit],
    total_ms: i64,
    slot_ms: f64,
    grain_len: i64,
    fill_gain_db: f64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accents: Option<&[f64]>,
    src2: Option<Src2>,
) -> Result<Vec<i16>, &'static str> {
    let ch = sources.len();
    if ch == 0 {
        return Err("no source channel");
    }
    let band_from_src2 = src2.is_some_and(|s| s.band_source2.iter().any(|&b| b));
    if let Some(s) = src2.filter(|_| band_from_src2) {
        if s.channels.len() != ch {
            return Err("amc src2 channel count differs from the primary");
        }
    }
    let canvas_ms = (total_ms as f64 + slot_ms + grain_len as f64).round_ties_even() as i64;
    let mut out = vec![0i16; frames_of(canvas_ms, rate) * ch];
    for g in plan {
        let flat = q_grain_piece_i16(
            sources,
            src2,
            rate,
            g,
            grain_len,
            grain_speed,
            env_pct,
            bands,
        )?;
        let at = (g.place_ms.max(0) as u128 * ch as u128 * rate as u128 / 1000) as usize;
        // Python `_accent` (per slot, 0 dB untouched) rides before the fill gain: two gain steps, as in Python.
        let accent_db = accents
            .filter(|a| !a.is_empty())
            .map(|a| a[g.slot % a.len()])
            .filter(|&db| db != 0.0);
        for (k, &s) in flat.iter().enumerate() {
            let s = match accent_db {
                Some(db) => apply_gain_i16(s, db),
                None => s,
            };
            let v = if g.fill {
                apply_gain_i16(s, fill_gain_db)
            } else {
                s
            };
            if at + k < out.len() {
                out[at + k] = out[at + k].saturating_add(v);
            }
        }
    }
    Ok(out)
}

/// One grain's flat interleaved piece before placement: the cut, reverse, band, snap or tempo change, in Python's
/// order (see the comments below). The caller places it and applies the accent and fill gain.
#[allow(clippy::too_many_arguments)]
fn q_grain_piece_i16(
    sources: &[&[i16]],
    src2: Option<Src2>,
    rate: u32,
    g: &Edit,
    grain_len: i64,
    grain_speed: f64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
) -> Result<Vec<i16>, &'static str> {
    let ch = sources.len();
    let band_from_src2 = src2.is_some_and(|s| s.band_source2.iter().any(|&b| b));
    let stretch = grain_speed != 1.0;
    let mut flat: Vec<i16> = Vec::new();
    // Python order per grain: cut, reverse, band (`c`), tempo change (`ss`), envelope (in `_create_grain`),
    // then the fill gain. A grain that is not shaped is returned uncut-by-stretch (Python `audio[:grain_len]`).
    // A snapped grain (cut length off `grain_len`) is cut unshaped, snapped back to `grain_len`, then tempo-changed
    // and enveloped (Python `_create_grain`: snap_to_length, change_audioseg_tempo, apply_envelope).
    let snapped = g.shaped && g.cut_ms != grain_len;
    if snapped && ch > 1 {
        // Python `_create_grain` with snap on a stereo segment: the unshaped cut of every channel (same start,
        // same cut length, reversed as one), snapped back to `grain_len` on the interleaved segment, then enveloped.
        let cuts = cut_channels_i16(
            sources,
            src2,
            rate,
            g.source_ms,
            g.cut_ms,
            g.reversed,
            false,
            env_pct,
            bands,
        )?;
        let frames = cuts.iter().map(Vec::len).min().unwrap_or(0);
        let mut interleaved = Vec::with_capacity(frames * ch);
        for k in 0..frames {
            for cut in &cuts {
                interleaved.push(cut[k]);
            }
        }
        flat = snap_grain_i16(
            &interleaved,
            ch as u16,
            rate,
            grain_len,
            grain_speed,
            env_pct,
        )?;
    } else if ch == 1 {
        let mono_shaped = g.shaped && !stretch && !snapped;
        let piece = match src2 {
            Some(s2) if band_from_src2 => cut_grain_src2_i16(
                sources[0],
                &s2.channels[0],
                s2.band_source2,
                rate,
                g.source_ms,
                g.cut_ms,
                g.reversed,
                mono_shaped,
                env_pct,
                bands,
            )?,
            _ => cut_grain_channels_i16(
                sources[0],
                rate,
                g.source_ms,
                g.cut_ms,
                g.reversed,
                mono_shaped,
                env_pct,
                bands,
            )?,
        };
        flat = if snapped {
            snap_grain_i16(&piece, 1, rate, grain_len, grain_speed, env_pct)?
        } else if stretch && g.shaped {
            stretch_grain_i16(&piece, rate, grain_speed, env_pct)?
        } else {
            piece
        };
    } else {
        // Python order for `ss`: cut unshaped, band, tempo change per channel, then envelope on the segment.
        let stretch_shaped = stretch && g.shaped;
        let cuts = cut_channels_i16(
            sources,
            src2,
            rate,
            g.source_ms,
            g.len_ms,
            g.reversed,
            g.shaped && !stretch_shaped,
            env_pct,
            bands,
        )?;
        let frames = cuts.iter().map(Vec::len).min().unwrap_or(0);
        flat.reserve(frames * ch);
        for k in 0..frames {
            for cut in &cuts {
                flat.push(cut[k]);
            }
        }
        if stretch_shaped {
            flat = stretch_grain_channels_i16(&flat, ch as u16, rate, grain_speed, env_pct)?;
        }
    }
    Ok(flat)
}

fn euclidean_hits(pattern: &[u8]) -> Vec<bool> {
    pattern.iter().map(|&p| p != 0).collect()
}

/// Convenience for the euclidean case `E(k, n)`: the pattern [`plan_q`] takes.
pub fn euclid_pattern(k: i64, n: i64) -> Vec<u8> {
    euclidean(k, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python `QuantizedAutoMixer` on F1 (3200 ms, 22050 Hz), `euclid_k=3, euclid_n=8, fill=True`, `seed=0`.
    /// Onsets snapped to the 49.375 ms slot: [395, 790, 1185, 1580, 2024, 2419, 2814] (from
    /// `automixer.iterators.onsets.onset_positions`). Grain log: the 64 `slice_source` calls in draw order,
    /// recorded by a porter-local probe of the venv (scratch, not a golden). Oracle's
    /// `q_e3_8_fill_golden.json` has an empty grain log; this check is to be re-pointed at it.
    const PY_GRAINS_NOFILL_HITS: [i64; 24] = [
        2814, 1580, 2814, 1580, 395, 1185, 2024, 1580, 1580, 2814, 2814, 1185, 1580, 1185, 2024,
        790, 2024, 790, 1185, 790, 2814, 395, 2024, 2814,
    ];
    const PY_GRAINS_FILL: [i64; 64] = [
        2814, 1580, 2814, 1580, 395, 1185, 2024, 1580, 1580, 2814, 2814, 1185, 1580, 1185, 2024,
        790, 2024, 790, 1185, 790, 2814, 395, 2024, 2814, 1382, 2221, 2616, 2221, 987, 1382, 592,
        2616, 592, 2616, 1382, 1802, 2221, 592, 1382, 1802, 1382, 2221, 2616, 987, 2221, 1802,
        1802, 2221, 1382, 592, 2221, 592, 592, 2616, 1802, 2616, 2616, 2616, 592, 2221, 1802, 1382,
        987, 2616,
    ];

    #[test]
    fn snapped_plan_cuts_off_grid_and_renders_the_canvas() {
        // `m q` snap on the F1-like layout: every shaped hit or remnant with a pool gets a cut in 0.5x..1.5x the
        // grain, some are off the slot length, and the render (cut, snap back to the slot, envelope) fills the canvas.
        let onsets = [395, 790, 1185, 1580, 2024, 2419, 2814];
        let mut rng = PyRandom::seed(0);
        let plan = plan_q(
            395.0,
            &euclid_pattern(3, 8),
            3200,
            1.0,
            &onsets,
            true,
            0.0,
            0.0,
            true,
            false,
            &mut rng,
        );
        let grain = grain_len_for(395.0 / 8.0);
        assert!(plan.iter().all(|g| {
            let g_f = grain as f64;
            g.cut_ms as f64 >= g_f * 0.5 && g.cut_ms as f64 <= g_f * 1.5
        }));
        assert!(
            plan.iter().any(|g| g.cut_ms != g.len_ms),
            "snap must cut some grains off the slot length"
        );
        let source: Vec<i16> = (0..(3200 * 22050 / 1000))
            .map(|i| ((i as f64 * 0.05).sin() * 9000.0) as i16)
            .collect();
        let out = render_q_mono_i16_speed(
            &source,
            22050,
            &plan,
            3200,
            395.0 / 8.0,
            grain,
            -6.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .expect("snapped plan renders");
        assert!(!out.is_empty());
    }

    /// The linear scan this replaced; kept as the reference for the sorted search.
    fn snap_cut_len_linear(start: i64, onsets: &[i64], audio_ms: i64, grain_len: i64) -> i64 {
        let next = onsets.iter().copied().filter(|&o| o > start).min();
        let raw = next.map_or(grain_len, |o| o - start);
        let capped = raw.min(audio_ms - start).max(1) as f64;
        let g = grain_len as f64;
        capped.min(g * 1.5).max(g * 0.5).trunc() as i64
    }

    #[test]
    fn snap_cut_len_sorted_search_matches_the_linear_scan_on_random_pools() {
        let mut rng = PyRandom::seed(7);
        for _ in 0..2000 {
            let n = rng.randint(0, 40) as usize;
            let mut onsets: Vec<i64> = (0..n).map(|_| rng.randint(-5, 2000)).collect();
            onsets.sort_unstable();
            let audio = rng.randint(1, 2000);
            let grain = rng.randint(1, 300);
            let start = rng.randint(0, audio.max(1));
            assert_eq!(
                snap_cut_len(start, &onsets, audio, grain),
                snap_cut_len_linear(start, &onsets, audio, grain),
                "start {start} onsets {onsets:?} audio {audio} grain {grain}"
            );
        }
    }

    #[test]
    fn snap_cut_len_is_the_transient_unit_clamped_to_half_to_one_and_a_half_grains() {
        // Next onset 100 ms after the start, grain 60 ms: 100 is clamped down to 1.5 x 60 = 90.
        assert_eq!(snap_cut_len(0, &[0, 100], 1000, 60), 90);
        // Next onset 40 ms after the start: 40 is above the 30 ms floor, kept.
        assert_eq!(snap_cut_len(0, &[0, 40], 1000, 60), 40);
        // Next onset 10 ms after the start: clamped up to half a grain.
        assert_eq!(snap_cut_len(0, &[0, 10], 1000, 60), 30);
        // No later onset: the unit is one grain.
        assert_eq!(snap_cut_len(500, &[0, 100], 1000, 60), 60);
        // The audio ends 20 ms after the start (the cap wins, then the floor lifts it to 30).
        assert_eq!(snap_cut_len(980, &[0, 100], 1000, 60), 30);
        // Fractional floor truncates: grain 61, floor 30.5 -> 30.
        assert_eq!(snap_cut_len(0, &[0, 1], 1000, 61), 30);
    }

    #[test]
    fn grain_len_rounds_half_even() {
        assert_eq!(grain_len_for(49.375), 49);
        assert_eq!(grain_len_for(2.5), 2);
        assert_eq!(grain_len_for(0.2), 1);
    }

    #[test]
    fn remnants_are_midpoints_inside_the_cuttable_range() {
        // onsets 0, 100, 300 with audio 400 and grain 50: max_start 350, so all three are candidates.
        assert_eq!(remnants(&[0, 100, 300], 400, 50), vec![50, 200]);
        // the last onset past max_start is dropped before the midpoints are taken.
        assert_eq!(remnants(&[0, 100, 390], 400, 50), vec![50]);
    }

    #[test]
    fn fill_plan_matches_python_grain_log_on_f1() {
        let onsets = [395i64, 790, 1185, 1580, 2024, 2419, 2814];
        let pattern = euclid_pattern(3, 8);
        let mut rng = PyRandom::seed(0);
        let plan = plan_q(
            395.0, &pattern, 3200, 1.0, &onsets, true, 0.0, 0.0, false, false, &mut rng,
        );
        assert_eq!(plan.len(), 64);
        let starts: Vec<i64> = plan.iter().map(|g| g.start_ms).collect();
        assert_eq!(starts, PY_GRAINS_FILL.to_vec());
        assert!(plan.iter().all(|g| g.len_ms == 49));
        let hits = plan.iter().filter(|g| !g.fill).count();
        assert_eq!(hits, 24);
    }

    #[test]
    fn nofill_plan_draws_only_hits() {
        let onsets = [395i64, 790, 1185, 1580, 2024, 2419, 2814];
        let mut rng = PyRandom::seed(0);
        let plan = plan_q(
            395.0,
            &euclid_pattern(3, 8),
            3200,
            1.0,
            &onsets,
            false,
            0.0,
            0.0,
            false,
            false,
            &mut rng,
        );
        assert_eq!(plan.len(), 24);
        assert!(plan.iter().all(|g| !g.fill));
        // tests/reference/q_e3_8_nofill_golden.json records the 24 slice_source calls of the nofill
        // run (regenerated by oracle in ec1c6bf after the recorder double-wrapped). They equal the
        // first 24 hit draws of the fill run, in order.
        let starts: Vec<i64> = plan.iter().map(|g| g.start_ms).collect();
        assert_eq!(starts, PY_GRAINS_NOFILL_HITS.to_vec());
        assert_eq!(starts, PY_GRAINS_FILL[..24].to_vec());
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;

    #[test]
    fn gain_is_floor_like_audioop_mul() {
        // audioop.mul(x, 2, 10**(-6/20)) floors: -32768 -> -16423, -32767 -> -16423, -32766 -> -16422.
        assert_eq!(apply_gain_i16(-32768, -6.0), -16423);
        assert_eq!(apply_gain_i16(-32767, -6.0), -16423);
        assert_eq!(apply_gain_i16(-32766, -6.0), -16422);
        assert_eq!(apply_gain_i16(i16::MAX, 0.0), i16::MAX);
    }

    #[test]
    fn overlay_saturates_and_places_on_frames() {
        // 1 kHz rate: 1 frame per ms. Source is constant 30000; two grains of 2 ms at 0 and 1 ms overlap at 1.
        let src = vec![30000i16; 10];
        let plan = [
            QGrain {
                place_ms: 0,
                start_ms: 0,
                len_ms: 2,
                cut_ms: 2,
                fill: false,
                reverse: false,
                shaped: true,
                slot: 0,
            },
            QGrain {
                place_ms: 1,
                start_ms: 0,
                len_ms: 2,
                cut_ms: 2,
                fill: false,
                reverse: false,
                shaped: true,
                slot: 0,
            },
        ];
        let out = render_q_mono_i16(&src, 1000, &plan, 4, 2.0, 2, -6.0, 0.0, None, None).unwrap();
        assert_eq!(out[0], 30000);
        assert_eq!(out[1], i16::MAX); // 30000 + 30000 saturates
        assert_eq!(out[2], 30000);
        // canvas: round(4 + 2 + 2) = 8 ms -> 8 frames
        assert_eq!(out.len(), 8);
    }

    #[test]
    fn channel_list_sums_each_band_into_one_grain_on_q() {
        // `c` on `m q`: the grain keeps one start and reverse, each channel is cut and overlaid before the
        // envelope. With unshaped grains, [None, band] renders the saturating sum of the two single-band renders.
        let src: Vec<i16> = (0..64).map(|i| ((i * 97) % 6000) as i16 - 3000).collect();
        let plan = [QGrain {
            place_ms: 0,
            start_ms: 3,
            len_ms: 20,
            cut_ms: 20,
            fill: false,
            reverse: true,
            shaped: false,
            slot: 0,
        }];
        let band = (200.0, 3000.0);
        let render = |bands: &[Option<(f64, f64)>]| {
            render_q_mono_i16_speed(&src, 1000, &plan, 20, 20.0, 20, -6.0, 0.0, bands, 1.0, None)
                .unwrap()
        };
        let a = render(&[None]);
        let b = render(&[Some(band)]);
        let both = render(&[None, Some(band)]);
        let expected: Vec<i16> = a
            .iter()
            .zip(&b)
            .map(|(x, y)| x.saturating_add(*y))
            .collect();
        assert_eq!(both, expected);
    }

    #[test]
    fn fill_grains_are_attenuated() {
        let src = vec![10000i16; 4];
        let plan = [QGrain {
            place_ms: 0,
            start_ms: 0,
            len_ms: 2,
            cut_ms: 2,
            fill: true,
            reverse: false,
            shaped: true,
            slot: 0,
        }];
        let out = render_q_mono_i16(&src, 1000, &plan, 4, 2.0, 2, -6.0, 0.0, None, None).unwrap();
        assert_eq!(out[0], apply_gain_i16(10000, -6.0));
    }

    #[test]
    fn accent_follows_the_slot_and_rides_before_the_fill_gain() {
        // Python `_accent`: the hit in slot 1 takes -6 dB, the 0 dB slot 0 is untouched, and a fill grain
        // in slot 1 takes its accent first and the fill gain second (two gain steps).
        let src = vec![10000i16; 4];
        let hit = QGrain {
            place_ms: 0,
            start_ms: 0,
            len_ms: 2,
            cut_ms: 2,
            fill: false,
            reverse: false,
            shaped: true,
            slot: 0,
        };
        let accented_hit = QGrain {
            place_ms: 2,
            slot: 1,
            ..hit
        };
        let fill = QGrain {
            place_ms: 0,
            start_ms: 0,
            len_ms: 2,
            cut_ms: 2,
            fill: true,
            reverse: false,
            shaped: true,
            slot: 1,
        };
        let accents = [0.0, -6.0];
        let out = render_q_mono_i16(
            &src,
            1000,
            &[hit],
            4,
            2.0,
            2,
            -6.0,
            0.0,
            None,
            Some(&accents),
        )
        .unwrap();
        assert_eq!(out[0], 10000);
        let out = render_q_mono_i16(
            &src,
            1000,
            &[accented_hit],
            4,
            2.0,
            2,
            -6.0,
            0.0,
            None,
            Some(&accents),
        )
        .unwrap();
        assert_eq!(out[2], apply_gain_i16(10000, -6.0));
        let out = render_q_mono_i16(
            &src,
            1000,
            &[fill],
            4,
            2.0,
            2,
            -6.0,
            0.0,
            None,
            Some(&accents),
        )
        .unwrap();
        assert_eq!(out[0], apply_gain_i16(apply_gain_i16(10000, -6.0), -6.0));
        let out = render_q_mono_i16(&src, 1000, &[fill], 4, 2.0, 2, -6.0, 0.0, None, None).unwrap();
        assert_eq!(out[0], apply_gain_i16(10000, -6.0));
    }
}

#[cfg(test)]
mod stereo_tests {
    use super::*;

    fn grain(place_ms: i64, start_ms: i64, reverse: bool) -> QGrain {
        QGrain {
            place_ms,
            start_ms,
            len_ms: 2,
            cut_ms: 2,
            fill: false,
            reverse,
            shaped: false,
            slot: 0,
        }
    }

    /// Rate 1000: one frame per ms, so a 2 ms grain is 2 frames. Left is 1, 2, ...; right is 10, 20, ...
    fn stereo_1khz() -> (Vec<i16>, Vec<i16>) {
        ((1..=8).collect(), (1..=8).map(|v| v * 10).collect())
    }

    #[test]
    fn forward_grain_interleaves_left_then_right() {
        let (l, r) = stereo_1khz();
        let out = render_q_channels_i16_speed(
            &[&l, &r],
            1000,
            &[grain(0, 0, false)],
            2,
            2.0,
            2,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .unwrap();
        assert_eq!(&out[..4], &[1, 10, 2, 20]);
    }

    /// Python `reverse()` is `audioop.reverse` on the interleaved bytes: time reverses and the channels swap.
    #[test]
    fn reversed_grain_swaps_channels_and_reverses_time() {
        let (l, r) = stereo_1khz();
        let out = render_q_channels_i16_speed(
            &[&l, &r],
            1000,
            &[grain(0, 0, true)],
            2,
            2.0,
            2,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .unwrap();
        assert_eq!(&out[..4], &[20, 2, 10, 1]);
    }

    /// Python places a grain at `p = ms * channels * rate // 1000` on the interleaved canvas. At 22050 Hz a 250 ms
    /// grain lands on index 11025, the second channel of frame 5512.
    #[test]
    fn odd_flat_index_starts_on_the_second_channel() {
        let l: Vec<i16> = (0..6615).map(|k| (k % 1000) as i16 + 1).collect();
        let r: Vec<i16> = l.iter().map(|v| -v).collect();
        let out = render_q_channels_i16_speed(
            &[&l, &r],
            22050,
            &[grain(250, 0, false)],
            250,
            2.0,
            2,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .unwrap();
        assert_eq!(out[11024], 0, "frame 5512 channel 0 is untouched");
        assert_eq!(
            out[11025], l[0],
            "first left sample lands on frame 5512 channel 1"
        );
        assert_eq!(out[11026], r[0]);
    }

    #[test]
    fn mono_matches_the_single_channel_renderer() {
        let (l, _) = stereo_1khz();
        let a = render_q_mono_i16_speed(
            &l,
            1000,
            &[grain(0, 0, true)],
            2,
            2.0,
            2,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .unwrap();
        let b = render_q_channels_i16_speed(
            &[&l],
            1000,
            &[grain(0, 0, true)],
            2,
            2.0,
            2,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
        )
        .unwrap();
        assert_eq!(a, b);
    }
}
