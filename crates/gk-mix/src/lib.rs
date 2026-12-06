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
use gk_grains::Plan;

/// Frames for `ms` at `rate` Hz, floored.
pub fn ms_to_frames(ms: i64, rate: u32) -> usize {
    if ms <= 0 {
        return 0;
    }
    ((ms as u128 * rate as u128) / 1000) as usize
}

/// Render the plan against the decoded source. Returns audio with the same channel layout and
/// sample rate as `source`, and `min(ms_to_frames(plan.output_ms), sum of per-grain frames)` frames.
pub fn render_rw_nobpf(source: &Audio, plan: &Plan) -> Audio {
    let ch = source.channels as usize;
    let rate = source.sample_rate;
    let src_frames = source.frames();
    // Python concatenates grains of `ms_to_frames(length_ms)` frames each (pydub floors per grain),
    // so the total is the sum of per-grain frames, not the frames of the summed ms. At 22050 Hz and
    // 250 ms: 14 * 5512 = 77168 (Python golden), while ms_to_frames(3500) = 77175.
    let grain_frames: usize = plan
        .grains
        .iter()
        .map(|g| ms_to_frames(g.length_ms, rate))
        .sum();
    let out_frames = ms_to_frames(plan.output_ms, rate).min(grain_frames);
    let mut samples = vec![0.0f32; out_frames * ch];

    // Each grain is a slot of `length_ms`, written at the slot position in the output.
    let mut slot_start = 0usize;
    for grain in &plan.grains {
        if slot_start >= out_frames {
            break;
        }
        let slot_frames = ms_to_frames(grain.length_ms, rate);
        let src_begin = ms_to_frames(grain.start_ms, rate).min(src_frames);
        let src_end = (src_begin + slot_frames).min(src_frames);
        let copy_frames = (src_end - src_begin).min(out_frames - slot_start);
        let src_from = src_begin * ch;
        let dst_from = slot_start * ch;
        let n = copy_frames * ch;
        samples[dst_from..dst_from + n].copy_from_slice(&source.samples[src_from..src_from + n]);
        slot_start += slot_frames;
    }

    Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    }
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
                })
                .collect(),
            output_ms,
        }
    }

    #[test]
    fn output_length_is_plan_output_ms() {
        let src = ramp(44_100, 1, 44_100); // 1000 ms
        let p = plan(&[(0, 250), (500, 250)], 500);
        let out = render_rw_nobpf(&src, &p);
        assert_eq!(out.frames(), 22_050);
        assert_eq!(out.sample_rate, 44_100);
        assert_eq!(out.channels, 1);
    }

    #[test]
    fn output_is_sum_of_per_grain_frames_as_python() {
        // 22050 Hz, 250 ms grains: pydub floors each grain to 5512 frames, so 14 grains are 77168
        // frames (Python golden at amc l 250, F1), not ms_to_frames(3500) = 77175.
        let src = ramp(100_000, 1, 22_050);
        let grains: Vec<(i64, i64)> = (0..14).map(|i| (i * 250, 250)).collect();
        let p = plan(&grains, 3500);
        let out = render_rw_nobpf(&src, &p);
        assert_eq!(out.frames(), 77_168);
    }

    #[test]
    fn grains_are_bit_exact_slices_and_silence_elsewhere() {
        let rate = 1000; // 1 frame per ms keeps the arithmetic obvious
        let src = ramp(1000, 1, rate);
        let p = plan(&[(100, 50), (400, 50)], 100);
        let out = render_rw_nobpf(&src, &p);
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
        let out = render_rw_nobpf(&src, &p);
        assert_eq!(&out.samples[0..20], &src.samples[100..120]);
        assert!(out.samples[20..50].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn target_cut_truncates_the_last_slot() {
        let rate = 1000;
        let src = ramp(1000, 1, rate);
        let p = plan(&[(0, 40), (100, 40)], 60);
        let out = render_rw_nobpf(&src, &p);
        assert_eq!(out.frames(), 60);
        assert_eq!(&out.samples[40..60], &src.samples[100..120]);
    }

    #[test]
    fn stereo_keeps_frame_interleaving() {
        let rate = 1000;
        let src = ramp(200, 2, rate);
        let p = plan(&[(10, 20)], 20);
        let out = render_rw_nobpf(&src, &p);
        assert_eq!(out.samples.len(), 40);
        assert_eq!(&out.samples[..], &src.samples[20..60]);
    }

    #[test]
    fn empty_plan_is_empty_audio() {
        let src = ramp(100, 1, 1000);
        let out = render_rw_nobpf(&src, &plan(&[], 0));
        assert!(out.samples.is_empty());
    }
}
