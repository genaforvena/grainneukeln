//! The draw plan of the polyrhythm mixer (`m poly`, Python `automixer/mixers/poly_mixer.py::mix`), with no
//! audio: which stream each grain belongs to, where it lands on the stream's grid, and where its source
//! cut starts. The audio side (slicing, overlay, fold of the streams) is separate.
//!
//! Python runs the streams one after another. Stream `i` fires every `beat / ratio_i` ms, from 0 while
//! `pos < total`, and each fire draws one start: `random.choice` over the onset candidates
//! (`0 <= o <= total - grain_len`), or `random.randint(0, max_start)` when there are none, or no draw at
//! all when the source is shorter than one grain. Reverse is off (`reverse_prob = 0`), so nothing else is
//! drawn.

use crate::pyrandom::PyRandom;
use crate::q_plan::pick_start;

/// One grain of a polyrhythm stream: stream index, placement on that stream's grid, source cut start, length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolyGrain {
    pub stream: usize,
    pub place_ms: i64,
    pub start_ms: i64,
    pub len_ms: i64,
}

/// Plan every stream of a polyrhythm mix, streams in order. `ratios[i]` is stream i's grains per beat;
/// `beat_period` is the beat in ms; `onsets` are the shared source onsets (snapped by the caller).
pub fn plan_poly(
    beat_period: f64,
    ratios: &[i64],
    total_ms: i64,
    onsets: &[i64],
    rng: &mut PyRandom,
) -> Vec<PolyGrain> {
    let mut out = Vec::new();
    if total_ms <= 0 {
        return out;
    }
    for (stream, &ratio) in ratios.iter().enumerate() {
        let ratio = ratio.max(1) as f64;
        let step_ms = beat_period / ratio;
        let grain_len = (step_ms.round_ties_even() as i64).max(1);
        let max_start = total_ms - grain_len;
        let cand: Vec<i64> = onsets
            .iter()
            .copied()
            .filter(|&o| 0 <= o && o <= max_start)
            .collect();
        let mut pos = 0.0_f64;
        while pos < total_ms as f64 {
            let start_ms = pick_start(rng, &cand, total_ms, grain_len);
            out.push(PolyGrain {
                stream,
                place_ms: pos.round_ties_even() as i64,
                start_ms,
                len_ms: grain_len,
            });
            pos += step_ms;
        }
    }
    out
}

/// Render the poly plan on mono int16 source samples. Python overlays each grain onto its stream's canvas
/// at `frames_of(place)` with saturating int16 add (`overlay_bit_identical`), then folds the stream canvases
/// onto the master canvas at 0 with the same add. The canvas is `frames_of(total_ms)` long.
pub fn render_poly_mono_i16(
    source: &[i16],
    rate: u32,
    plan: &[PolyGrain],
    n_streams: usize,
    total_ms: i64,
) -> Vec<i16> {
    let frames = crate::ms_to_frames(total_ms, rate);
    let mut streams = vec![vec![0i16; frames]; n_streams];
    for g in plan {
        let slot = crate::ms_to_frames(g.len_ms, rate);
        let src_begin = crate::ms_to_frames(g.start_ms, rate).min(source.len());
        let src_end = (src_begin + slot).min(source.len());
        let at = crate::ms_to_frames(g.place_ms, rate);
        let canvas = &mut streams[g.stream];
        for (k, &v) in source[src_begin..src_end].iter().enumerate() {
            if at + k < canvas.len() {
                canvas[at + k] = canvas[at + k].saturating_add(v);
            }
        }
    }
    let mut out = vec![0i16; frames];
    for canvas in &streams {
        for (o, &v) in out.iter_mut().zip(canvas) {
            *o = o.saturating_add(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python probe (scratch, not the golden): F1, seed 0, sample_length 120, default 3-against-4 poly.
    // beat 395 ms (grain 99 = 395/4 rounded, grain 132 = 395/3 rounded), total 3200 ms, 7 onsets shared by
    // both streams. The head of the render matches tests/reference/poly_golden.json exactly at beat 395.
    const ONSETS: [i64; 7] = [428, 823, 1218, 1613, 2008, 2403, 2798];
    // The 58 start draws in Python order (stream 4 first, then stream 3), from random.choice.
    const PY_STARTS: [i64; 58] = [
        2798, 1613, 2798, 1613, 428, 1218, 2008, 1613, 1613, 2798, 2798, 1218, 1613, 1218, 2008,
        823, 2008, 823, 1218, 823, 2798, 428, 2008, 2798, 1218, 2008, 2403, 2798, 2008, 823, 1218,
        428, 2403, 428, 2798, 2403, 1218, 1613, 2008, 428, 1218, 1613, 1218, 2008, 2403, 823, 2008,
        1613, 1613, 2798, 2008, 1218, 428, 2798, 2008, 428, 428, 2403,
    ];

    #[test]
    fn three_against_four_counts_and_lengths_match_python() {
        let mut rng = PyRandom::seed(0);
        let plan = plan_poly(395.0, &[4, 3], 3200, &ONSETS, &mut rng);
        let s0: Vec<&PolyGrain> = plan.iter().filter(|g| g.stream == 0).collect();
        let s1: Vec<&PolyGrain> = plan.iter().filter(|g| g.stream == 1).collect();
        assert_eq!(s0.len(), 33);
        assert_eq!(s1.len(), 25);
        assert!(s0.iter().all(|g| g.len_ms == 99));
        assert!(s1.iter().all(|g| g.len_ms == 132));
        assert_eq!(plan.len(), 58);
    }

    #[test]
    fn three_against_four_starts_match_python_draw_order() {
        let mut rng = PyRandom::seed(0);
        let plan = plan_poly(395.0, &[4, 3], 3200, &ONSETS, &mut rng);
        let starts: Vec<i64> = plan.iter().map(|g| g.start_ms).collect();
        assert_eq!(starts, PY_STARTS.to_vec());
    }

    #[test]
    fn placement_is_stream_grid_with_python_rounding() {
        let mut rng = PyRandom::seed(0);
        let plan = plan_poly(395.0, &[4, 3], 3200, &ONSETS, &mut rng);
        let s0: Vec<i64> = plan
            .iter()
            .filter(|g| g.stream == 0)
            .map(|g| g.place_ms)
            .collect();
        assert_eq!(&s0[..4], &[0, 99, 198, 296]);
        assert_eq!(*s0.last().unwrap(), 3160);
        let s1: Vec<i64> = plan
            .iter()
            .filter(|g| g.stream == 1)
            .map(|g| g.place_ms)
            .collect();
        assert_eq!(&s1[..3], &[0, 132, 263]);
        assert_eq!(*s1.last().unwrap(), 3160);
    }
}
