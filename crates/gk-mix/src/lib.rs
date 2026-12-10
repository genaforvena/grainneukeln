//! Output mix of the `rw_nobpf` render (seam 5).
//!
//! Python `_create_chunk` builds one grain slot as `silent(sample_length)` with the source slice
//! `[start, start + sample_length)` overlaid at position 0 (the slice is truncated at the source
//! end, so the rest of the slot stays silent). The slots are then concatenated in plan order and
//! the result is cut to `target_ms` (Python `mixed[:target_ms]`).
//!
//! Millisecond to frame conversion is `ms * sample_rate / 1000` in integer arithmetic (floor).
//! This is a choice pinned by the tests below; the oracle's M1 golden decides whether it matches
//! pydub's slicing bit for bit.

use gk_audio::Audio;
use gk_grains::{Grain, Plan};

pub mod calibrate;
pub mod channels;
pub mod cluster;
pub mod features;
pub mod lib_plan;
pub mod npgen;
pub mod pattern;
pub mod poly_plan;
pub use gk_grains::pyrandom;
pub mod q_plan;
pub mod quantize;
pub mod shape;

/// Python `band_pass_filer(low, high, chunk)` on one grain's source slice (`c <low> <high>` on the
/// amc line). The filter runs on the slice before it is overlaid into its slot (default_mixer.py),
/// so it starts from the slice's own first frame. `None` is the unfiltered channel.
fn band_filter(piece: Audio, band: Option<(f64, f64)>) -> Result<Audio, &'static str> {
    match band {
        // An empty slice has no frame to start the recurrence from; there is nothing to filter.
        Some((low, high)) if !piece.samples.is_empty() => gk_filter::band_pass(&piece, low, high),
        _ => Ok(piece),
    }
}

/// Frame index of a source cut end `start_ms + cut_ms` as pydub's slice takes it: the float end is
/// floored in float (`int(frame_count(ms=end))`). A whole-ms cut keeps the integer path bit-exact.
pub fn cut_end_frames(start_ms: i64, cut_ms: f64, rate: u32) -> usize {
    if cut_ms.fract() == 0.0 {
        return ms_to_frames(start_ms + cut_ms as i64, rate);
    }
    let end_ms = start_ms as f64 + cut_ms;
    if end_ms <= 0.0 {
        return 0;
    }
    (end_ms / 1000.0 * f64::from(rate)) as usize
}

/// Frames for `ms` at `rate` Hz, floored.
pub fn ms_to_frames(ms: i64, rate: u32) -> usize {
    if ms <= 0 {
        return 0;
    }
    ((ms as u128 * rate as u128) / 1000) as usize
}

/// Length in ms one grain of `length_ms` takes after the per-grain stretch by `speed`, as Python
/// measures the chunk: the slot's frames become `round(frames / speed)` (librosa's output length) and
/// the length is pydub's `round(1000 * frames / rate)`. Unity keeps `length_ms`.
pub fn stretched_grain_ms(length_ms: i64, rate: u32, speed: f64) -> i64 {
    if speed == 1.0 {
        return length_ms;
    }
    let frames = ms_to_frames(length_ms, rate) as f64;
    let out_frames = (frames / speed).round_ties_even();
    (1000.0 * out_frames / f64::from(rate)).round_ties_even() as i64
}

/// Render the plan against the decoded source. Returns audio with the same channel layout and
/// sample rate as `source`.
///
/// `grain_speed` is the per-grain `ss` (Python `_create_chunk`: `change_audioseg_tempo` on each
/// grain chunk after the channel overlay and before the envelope). At 1.0 this is the unity path:
/// `min(ms_to_frames(plan.output_ms), sum of per-grain frames)` frames, slots copied bit-exact. Any
/// other speed stretches each slot (pitch kept) and the slots are concatenated at their stretched
/// lengths, then cut to `ms_to_frames(target_ms)` when the plan has a target (Python `mixed[:target_ms]`).
pub fn render_rw_nobpf(
    source: &Audio,
    plan: &Plan,
    grain_speed: f64,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    if grain_speed == 1.0 {
        render_unity(source, plan, band)
    } else {
        render_stretched(source, plan, grain_speed, band)
    }
}

/// Snap render (Python `_create_chunk` with `snap`): each grain is the source slice of its `cut_ms`
/// (truncated at the source end), band-filtered, then stretched by `snap_to_length` to exactly the
/// slot `length_ms` (pitch kept). An empty slice (start at the source end) is a silent slot. The
/// grains are concatenated in plan order and cut to `output_ms`.
pub fn render_rw_snap(
    source: &Audio,
    plan: &Plan,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let edits: Vec<SnapEdit> = plan.grains.iter().map(SnapEdit::from_grain).collect();
    play_snap(source, &edits, plan.output_ms, band)
}

/// One grain of an edit list: the source cut `[start_ms, start_ms + cut_exact_ms)`, the slot
/// `length_ms` it is laid into, and whether the cut is reversed first. This is the data the players
/// need and nothing else. A reversed edit is reversed before the band filter, in every player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapEdit {
    pub start_ms: i64,
    pub cut_exact_ms: f64,
    pub length_ms: i64,
    pub reversed: bool,
}

impl SnapEdit {
    pub(crate) fn from_grain(g: &Grain) -> Self {
        SnapEdit {
            start_ms: g.start_ms,
            cut_exact_ms: g.cut_exact_ms,
            length_ms: g.length_ms,
            reversed: g.reversed,
        }
    }
}

/// Play a snap edit list: the grains in order, each cut and snapped into its slot, concatenated and
/// cut to `output_ms`. `render_rw_snap` is this over the plan's grains.
pub fn play_snap(
    source: &Audio,
    edits: &[SnapEdit],
    output_ms: i64,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    let mut samples: Vec<f32> = Vec::new();
    for edit in edits {
        let slot_frames = ms_to_frames(edit.length_ms, rate);
        let src_begin = ms_to_frames(edit.start_ms, rate).min(src_frames);
        // pydub slices [start_ms, start_ms + cut_ms): the end is floor((start + cut) ms), not
        // start frame + floor(cut ms), so the two can differ by one frame.
        let src_end = cut_end_frames(edit.start_ms, edit.cut_exact_ms, rate).min(src_frames);
        let n = (src_end - src_begin) * ch;
        if n == 0 {
            samples.resize(samples.len() + slot_frames * ch, 0.0);
            continue;
        }
        let mut piece = source.samples[src_begin * ch..src_begin * ch + n].to_vec();
        if edit.reversed {
            crate::shape::reverse_frames(&mut piece, ch);
        }
        let piece = Audio {
            samples: piece,
            channels: source.channels,
            sample_rate: rate,
        };
        let filtered = band_filter(piece, band)?;
        let stretched = gk_stretch::snap_to_length(&filtered, edit.length_ms as u32)?;
        // Python lays every grain into a silent base of `sample_length` ms. `snap_to_length` returns
        // its input untouched when it already rounds to the target in ms, so the frame count can be
        // one short of the slot. Pad or trim to the slot so each grain is exactly `slot_frames`.
        let mut slot = stretched.samples;
        slot.resize(slot_frames * ch, 0.0);
        samples.extend_from_slice(&slot);
    }
    samples.truncate(ms_to_frames(output_ms, rate) * ch);
    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Play an edit list with the grain shape (`amc ss`, env, rv): each slot is the source cut
/// `[start, start + cut)` (pydub's frame floors), reversed when flagged, band-filtered, then laid into
/// its slot: snapped to exactly the slot by `snap_to_length` when `snap` and the cut length differs,
/// else padded or cut to the slot. The envelope (`env_pct`, percent of the slot) is applied to each
/// slot. With `grain_speed != 1` each slot is tempo-changed first and the envelope is a percentage of
/// the STRETCHED length (Python `_create_chunk` order: reverse, band, snap, tempo, envelope). The
/// concatenated slots are cut to `cut_ms` when given.
pub fn play_shaped(
    source: &Audio,
    edits: &[SnapEdit],
    snap: bool,
    env_pct: f64,
    band: Option<(f64, f64)>,
    grain_speed: f64,
    cut_ms: Option<i64>,
) -> Result<Audio, &'static str> {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    let mut samples: Vec<f32> = Vec::new();
    for edit in edits {
        let slot_frames = ms_to_frames(edit.length_ms, rate);
        let src_begin = ms_to_frames(edit.start_ms, rate).min(src_frames);
        let src_end = cut_end_frames(edit.start_ms, edit.cut_exact_ms, rate).min(src_frames);
        let mut piece = Audio {
            samples: source.samples[src_begin * ch..src_end.max(src_begin) * ch].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        let mut slot = vec![0.0f32; slot_frames * ch];
        if !piece.samples.is_empty() {
            if edit.reversed {
                crate::shape::reverse_frames(&mut piece.samples, ch);
            }
            let filtered = band_filter(piece, band)?;
            let laid = if snap && filtered.frames() != slot_frames {
                gk_stretch::snap_to_length(&filtered, edit.length_ms as u32)?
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
            let len_ms = stretched_grain_ms(edit.length_ms, rate, grain_speed);
            if env_pct > 0.0 {
                // pydub's `len` is rounded, so its fade slices pad or drop a few frames.
                slot.resize(ms_to_frames(len_ms, rate) * ch, 0.0);
                crate::shape::apply_envelope(&mut slot, ch, rate, len_ms, env_pct);
            }
            samples.extend_from_slice(&slot);
            continue;
        }
        crate::shape::apply_envelope(&mut slot, ch, rate, edit.length_ms, env_pct);
        // A short fade keeps one frame fewer than the slot (see `fade_out_gains`), and Python
        // concatenates the shortened grain, so no padding here.
        samples.extend_from_slice(&slot);
    }
    if let Some(t) = cut_ms {
        samples.truncate(ms_to_frames(t, rate) * ch);
    }
    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Per-grain stretch: each slot is the source slice zero-padded to `length_ms` (the Python chunk
/// before its tempo change), stretched by `change_tempo`, and the stretched frames are appended.
fn render_stretched(
    source: &Audio,
    plan: &Plan,
    speed: f64,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let edits: Vec<SnapEdit> = plan.grains.iter().map(SnapEdit::from_grain).collect();
    play_stretch(source, &edits, speed, plan.target_ms, band)
}

/// Play an edit list with a per-grain tempo change: each slot is the source cut zero-padded to
/// `length_ms`, the band filter sees only the cut (Python filters the chunk, then overlays it into
/// the silent slot), `change_tempo` stretches the slot by `speed`, and the stretched frames are
/// appended. Target: cut as `mixed[:target_ms]`; no target: the whole stretched mix.
///
/// The cut of a stretch edit is the slot-length slice from `start_ms` (`length_ms` frames, capped at
/// the source end); `cut_exact_ms` is not read here, because the stretch path has always taken the
/// integer frame span and a float end would move frames.
pub fn play_stretch(
    source: &Audio,
    edits: &[SnapEdit],
    speed: f64,
    target_ms: Option<i64>,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    let mut samples: Vec<f32> = Vec::new();
    for edit in edits {
        let slot_frames = ms_to_frames(edit.length_ms, rate);
        let src_begin = ms_to_frames(edit.start_ms, rate).min(src_frames);
        let src_end = (src_begin + slot_frames).min(src_frames);
        let mut slot = vec![0.0f32; slot_frames * ch];
        let n = (src_end - src_begin) * ch;
        let piece = Audio {
            samples: source.samples[src_begin * ch..src_begin * ch + n].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        slot[..n].copy_from_slice(&band_filter(piece, band)?.samples);
        let slot = Audio {
            samples: slot,
            channels: source.channels,
            sample_rate: rate,
        };
        samples.extend_from_slice(&gk_stretch::change_tempo(&slot, speed)?.samples);
    }
    if let Some(t) = target_ms {
        samples.truncate(ms_to_frames(t, rate) * ch);
    }
    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

fn render_unity(
    source: &Audio,
    plan: &Plan,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let edits: Vec<SnapEdit> = plan.grains.iter().map(SnapEdit::from_grain).collect();
    play_unity(source, &edits, plan.output_ms, band)
}

/// Play an edit list at unity speed: each grain's cut is copied into its slot at the slot position
/// (capped at the slot length, never stretched), the rest of the slot is silent, and the result is
/// cut to `output_ms`. Python concatenates grains of `ms_to_frames(length_ms)` frames each (pydub
/// floors per grain), so the slots are summed per grain, not per ms.
pub fn play_unity(
    source: &Audio,
    edits: &[SnapEdit],
    output_ms: i64,
    band: Option<(f64, f64)>,
) -> Result<Audio, &'static str> {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    // At 22050 Hz and 250 ms: 14 * 5512 = 77168 (Python golden), while ms_to_frames(3500) = 77175.
    let grain_frames: usize = edits.iter().map(|e| ms_to_frames(e.length_ms, rate)).sum();
    let out_frames = ms_to_frames(output_ms, rate).min(grain_frames);
    let mut samples = vec![0.0f32; out_frames * ch];

    // Each grain is a slot of `length_ms`, written at the slot position in the output.
    let mut slot_start = 0usize;
    for edit in edits {
        if slot_start >= out_frames {
            break;
        }
        let slot_frames = ms_to_frames(edit.length_ms, rate);
        let src_begin = ms_to_frames(edit.start_ms, rate).min(src_frames);
        // pydub slices [start, start + sample_length): the float end, capped at the slot.
        let src_end = cut_end_frames(edit.start_ms, edit.cut_exact_ms, rate)
            .min(src_begin + slot_frames)
            .min(src_frames)
            .max(src_begin);
        let copy_frames = (src_end - src_begin).min(out_frames - slot_start);
        let src_from = src_begin * ch;
        let dst_from = slot_start * ch;
        let n = copy_frames * ch;
        // The band filter is causal, so filtering the copied prefix gives the same frames as
        // filtering the whole slice and cutting it to the output length.
        let piece = Audio {
            samples: source.samples[src_from..src_from + n].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        samples[dst_from..dst_from + n].copy_from_slice(&band_filter(piece, band)?.samples);
        slot_start += slot_frames;
    }

    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize, channels: u16, rate: u32) -> Audio {
        let samples = (0..frames * channels as usize)
            .map(|i| (i as f32 + 1.0) / 10_000.0)
            .collect();
        Audio {
            samples,
            channels,
            sample_rate: rate,
        }
    }

    fn plan(grains: &[(i64, i64)], output_ms: i64) -> Plan {
        Plan {
            grains: grains
                .iter()
                .enumerate()
                .map(|(i, &(start_ms, length_ms))| gk_grains::Grain {
                    window: i,
                    start_ms,
                    length_ms,
                    cut_ms: length_ms,
                    cut_exact_ms: length_ms as f64,
                    reversed: false,
                    out_ms: length_ms,
                })
                .collect(),
            output_ms,
            target_ms: None,
        }
    }

    #[test]
    fn snap_render_has_one_exact_slot_per_grain() {
        // Each snapped grain is stretched to its slot: 3 grains of 120 ms -> 360 ms of frames.
        let src = ramp(44_100, 1, 44_100); // 1000 ms
        let grains = vec![
            gk_grains::Grain {
                window: 0,
                start_ms: 100,
                length_ms: 120,
                cut_ms: 80,
                cut_exact_ms: 80.0,
                reversed: false,
                out_ms: 120,
            },
            gk_grains::Grain {
                window: 0,
                start_ms: 500,
                length_ms: 120,
                cut_ms: 150,
                cut_exact_ms: 150.0,
                reversed: false,
                out_ms: 120,
            },
            gk_grains::Grain {
                window: 1,
                start_ms: 990,
                length_ms: 120,
                cut_ms: 120,
                cut_exact_ms: 120.0,
                reversed: false,
                out_ms: 120,
            },
        ];
        let plan = Plan {
            grains,
            output_ms: 360,
            target_ms: None,
        };
        let out = render_rw_snap(&src, &plan, None).unwrap();
        assert_eq!(out.frames(), ms_to_frames(360, 44_100));
        assert_eq!(out.channels, 1);
    }

    #[test]
    fn output_length_is_plan_output_ms() {
        let src = ramp(44_100, 1, 44_100); // 1000 ms
        let p = plan(&[(0, 250), (500, 250)], 500);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(out.frames(), 22_050);
        assert_eq!(out.sample_rate, 44_100);
        assert_eq!(out.channels, 1);
    }

    #[test]
    fn band_filter_is_applied_to_each_slice_before_the_overlay() {
        // Python: slice the source, band_pass_filer on the chunk, overlay it into the silent slot.
        // The filter starts at the slice's own first frame, not at the zero padding of the slot.
        let src = ramp(30_000, 1, 22_050);
        let p = plan(&[(100, 120)], 120);
        let out = render_rw_nobpf(&src, &p, 1.0, Some((200.0, 3000.0))).unwrap();
        let start = ms_to_frames(100, 22_050);
        let len = ms_to_frames(120, 22_050);
        let slice = Audio {
            samples: src.samples[start..start + len].to_vec(),
            channels: 1,
            sample_rate: 22_050,
        };
        let expect = gk_filter::band_pass(&slice, 200.0, 3000.0).unwrap();
        assert_eq!(out.samples, expect.samples);
    }

    #[test]
    fn output_is_sum_of_per_grain_frames_as_python() {
        // 22050 Hz, 250 ms grains: pydub floors each grain to 5512 frames, so 14 grains are 77168
        // frames (Python golden at amc l 250, F1), not ms_to_frames(3500) = 77175.
        let src = ramp(100_000, 1, 22_050);
        let grains: Vec<(i64, i64)> = (0..14).map(|i| (i * 250, 250)).collect();
        let p = plan(&grains, 3500);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(out.frames(), 77_168);
    }

    #[test]
    fn grain_speed_stretches_each_slot_and_is_cut_to_output() {
        // 14 grains of 250 ms at 22050 Hz, stretched by 2: about half of the unity 77168 frames.
        let src = ramp(100_000, 1, 22_050);
        let grains: Vec<(i64, i64)> = (0..14).map(|i| (i * 250, 250)).collect();
        let fast = render_rw_nobpf(&src, &plan(&grains, 3500), 2.0, None).unwrap();
        let half = 77_168 / 2;
        assert!(
            (fast.frames() as i64 - half as i64).abs() < 200,
            "frames {} not near {half}",
            fast.frames()
        );
        assert_eq!(fast.channels, 1);
        assert_eq!(fast.sample_rate, 22_050);
        // With a target, the stretched mix is cut to ms_to_frames(target_ms).
        let mut targeted = plan(&grains, 100);
        targeted.target_ms = Some(100);
        let cut = render_rw_nobpf(&src, &targeted, 2.0, None).unwrap();
        assert_eq!(cut.frames(), ms_to_frames(100, 22_050));
    }

    #[test]
    fn grains_are_bit_exact_slices_and_silence_elsewhere() {
        let rate = 1000; // 1 frame per ms keeps the arithmetic obvious
        let src = ramp(1000, 1, rate);
        let p = plan(&[(100, 50), (400, 50)], 100);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(out.frames(), 100);
        // Slot 0 is source [100, 150); slot 1 is source [400, 450) written at 50.
        assert_eq!(&out.samples[0..50], &src.samples[100..150]);
        assert_eq!(&out.samples[50..100], &src.samples[400..450]);
    }

    #[test]
    fn grain_past_source_end_is_truncated_and_padded_with_silence() {
        let rate = 1000;
        let src = ramp(120, 1, rate); // 120 ms of source
        let p = plan(&[(100, 50)], 50);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(&out.samples[0..20], &src.samples[100..120]);
        assert!(out.samples[20..50].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn target_cut_truncates_the_last_slot() {
        let rate = 1000;
        let src = ramp(1000, 1, rate);
        let p = plan(&[(0, 40), (100, 40)], 60);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(out.frames(), 60);
        assert_eq!(&out.samples[40..60], &src.samples[100..120]);
    }

    #[test]
    fn stereo_keeps_frame_interleaving() {
        let rate = 1000;
        let src = ramp(200, 2, rate);
        let p = plan(&[(10, 20)], 20);
        let out = render_rw_nobpf(&src, &p, 1.0, None).unwrap();
        assert_eq!(out.samples.len(), 40);
        assert_eq!(&out.samples[..], &src.samples[20..60]);
    }

    #[test]
    fn empty_plan_is_empty_audio() {
        let src = ramp(100, 1, 1000);
        let out = render_rw_nobpf(&src, &plan(&[], 0), 1.0, None).unwrap();
        assert!(out.samples.is_empty());
    }
}
