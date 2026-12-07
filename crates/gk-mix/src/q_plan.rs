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
use crate::shape::{apply_envelope_i16, cut_grain_channels_i16};

/// One grain of the plan: placed at `place_ms` on the output, cut from the source at `start_ms`, `len_ms` long.
/// `reverse` is the reverse draw; `shaped` is false when the source is no longer than one grain (Python
/// returns the bare slice then: no reverse, no envelope).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QGrain {
    pub place_ms: i64,
    pub start_ms: i64,
    pub len_ms: i64,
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

    let mut out = Vec::new();
    for pos in grid_slots(beat_period, pattern, total_ms as f64, cycle_beats) {
        let (start, reverse, shaped) = pick_grain(rng, &cand, audio_ms, grain_len, reverse_prob);
        // Python `int(round(pos + swing_offset(slot_idx, ...)))`: the slot index is round(pos / slot_ms).
        let slot_idx = (pos / slot_ms).round_ties_even() as usize;
        let offset = swing_offset(slot_idx, swing_pct, slot_ms);
        out.push(QGrain {
            place_ms: (pos + offset).round_ties_even() as i64,
            start_ms: start,
            len_ms: grain_len,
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
            let offset = swing_offset(i, swing_pct, slot_ms);
            out.push(QGrain {
                place_ms: (pos + offset).round_ties_even() as i64,
                start_ms: start,
                len_ms: grain_len,
                fill: true,
                reverse,
                shaped,
                slot: i,
            });
        }
    }
    out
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
    let audio = gk_audio::Audio {
        samples: piece.iter().map(|&x| f32::from(x) / 32768.0).collect(),
        channels: 1,
        sample_rate: rate,
    };
    let stretched = gk_stretch::change_tempo(&audio, speed)?;
    let samples: Vec<i16> = stretched
        .samples
        .iter()
        .map(|&v| (v * 32768.0).round_ties_even().clamp(-32767.0, 32767.0) as i16)
        .collect();
    let len_ms = (samples.len() as f64 * 1000.0 / f64::from(rate)).round_ties_even() as i64;
    Ok(apply_envelope_i16(&samples, rate, len_ms, env_pct))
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
    let canvas_ms = (total_ms as f64 + slot_ms + grain_len as f64).round_ties_even() as i64;
    let mut out = vec![0i16; frames_of(canvas_ms, rate)];
    let stretch = grain_speed != 1.0;
    for g in plan {
        // Python order per grain: cut, reverse, band (`c`), tempo change (`ss`), envelope (in `_create_grain`),
        // then the fill gain. A grain that is not shaped is returned uncut-by-stretch (Python `audio[:grain_len]`).
        let piece = cut_grain_channels_i16(
            source,
            rate,
            g.start_ms,
            g.len_ms,
            g.reverse,
            g.shaped && !stretch,
            env_pct,
            bands,
        )?;
        let piece = if stretch && g.shaped {
            stretch_grain_i16(&piece, rate, grain_speed, env_pct)?
        } else {
            piece
        };
        let at = frames_of(g.place_ms, rate);
        // Python `_accent` (per slot, 0 dB untouched) rides before the fill gain: two gain steps, as in Python.
        let accent_db = accents
            .filter(|a| !a.is_empty())
            .map(|a| a[g.slot % a.len()])
            .filter(|&db| db != 0.0);
        for (k, &s) in piece.iter().enumerate() {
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
            395.0, &pattern, 3200, 1.0, &onsets, true, 0.0, 0.0, &mut rng,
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
                fill: false,
                reverse: false,
                shaped: true,
                slot: 0,
            },
            QGrain {
                place_ms: 1,
                start_ms: 0,
                len_ms: 2,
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
