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
use crate::q_plan::{pick_grain, stretch_grain_channels_i16, stretch_grain_i16};
use crate::shape::cut_grain_channels_i16;
use gk_grains::Edit;

/// One grain of a polyrhythm stream: stream index, placement on that stream's grid, source cut start, length,
/// and its reverse draw and shape flag (see [`crate::q_plan::QGrain`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolyGrain {
    pub stream: usize,
    pub place_ms: i64,
    pub start_ms: i64,
    pub len_ms: i64,
    pub reverse: bool,
    pub shaped: bool,
    /// The stream's own band (Python `s["channels"] = [ChannelConfig(low, high)]`); `None` reads `bands`.
    pub band: Option<(f64, f64)>,
}

/// One stream of a polyrhythm mix: `ratio` grains per beat and an optional grain length (Python `pr`
/// `ratio[@length]`). `length_ms` of `None` (or 0, as Python's `or` treats it) means the stream's own step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolyStream {
    pub ratio: i64,
    pub length_ms: Option<f64>,
    /// `ratio[@length]:low-high` (Python `parse_stream_spec`): the stream's one band in Hz. `None` is full band,
    /// which reads the mix's `c` channel list.
    pub band: Option<(f64, f64)>,
}

/// Python's default streams (`PolyphonicAutoMixer.mix` with `streams=None`): 4 against 3, full band.
pub fn default_streams() -> Vec<PolyStream> {
    vec![
        PolyStream {
            ratio: 4,
            length_ms: None,
            band: None,
        },
        PolyStream {
            ratio: 3,
            length_ms: None,
            band: None,
        },
    ]
}

/// The subdivisions per beat where every stream realigns: the least common multiple of the ratios
/// (Python `reduce(_lcm, ratios)`). `None` when it overflows i64.
pub fn cycle_of(streams: &[PolyStream]) -> Option<i64> {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    streams.iter().try_fold(1i64, |acc, s| {
        let r = s.ratio.max(1);
        (acc / gcd(acc, r)).checked_mul(r)
    })
}

/// Plan every stream of a polyrhythm mix, streams in order. `beat_period` is the beat in ms; `onsets`
/// are the shared source onsets (snapped by the caller to `beat / cycle_of(streams)`).
pub fn plan_poly(
    beat_period: f64,
    streams: &[PolyStream],
    total_ms: i64,
    onsets: &[i64],
    reverse_prob: f64,
    tempo_change: bool,
    rng: &mut PyRandom,
) -> Vec<PolyGrain> {
    let mut out = Vec::new();
    if total_ms <= 0 {
        return out;
    }
    for (stream, s) in streams.iter().enumerate() {
        let ratio = s.ratio.max(1) as f64;
        let step_ms = beat_period / ratio;
        let len_src = match s.length_ms {
            Some(l) if l != 0.0 => l,
            _ => step_ms,
        };
        let grain_len = (len_src.round_ties_even() as i64).max(1);
        let max_start = total_ms - grain_len;
        let cand: Vec<i64> = onsets
            .iter()
            .copied()
            .filter(|&o| 0 <= o && o <= max_start)
            .collect();
        let mut pos = 0.0_f64;
        while pos < total_ms as f64 {
            let (start_ms, reverse, shaped) =
                pick_grain(rng, &cand, total_ms, grain_len, reverse_prob);
            // Python `_create_grain` tempo-changes every grain when `ss` is set; the first `librosa.effects`
            // import of the process draws its word right after that grain's start and reverse draws.
            if tempo_change {
                rng.consume_effects_import();
            }
            out.push(PolyGrain {
                stream,
                place_ms: pos.round_ties_even() as i64,
                start_ms,
                len_ms: grain_len,
                reverse,
                shaped,
                band: s.band,
            });
            pos += step_ms;
        }
    }
    out
}

/// Render the poly plan on mono int16 source samples. Python overlays each grain onto its stream's canvas
/// at `frames_of(place)` with saturating int16 add (`overlay_bit_identical`), then folds the stream canvases
/// onto the master canvas at 0 with the same add. The canvas is `frames_of(total_ms)` long.
#[allow(clippy::too_many_arguments)]
pub fn render_poly_mono_i16(
    source: &[i16],
    rate: u32,
    plan: &[PolyGrain],
    n_streams: usize,
    total_ms: i64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
) -> Result<Vec<i16>, &'static str> {
    render_poly_channels_i16(
        &[source],
        rate,
        plan,
        n_streams,
        total_ms,
        env_pct,
        bands,
        grain_speed,
    )
}

/// The edit-list form of a poly plan (the `m poly` log row): each grain keeps its stream and its band.
pub fn poly_edits(plan: &[PolyGrain]) -> Vec<Edit> {
    plan.iter()
        .map(|g| Edit {
            place_ms: g.place_ms,
            source_ms: g.start_ms,
            reversed: g.reverse,
            len_ms: g.len_ms,
            env_pct: 0,
            speed_milli: 1000,
            fill: false,
            slot: 0,
            shaped: g.shaped,
            cut_ms: 0,
            stream: g.stream,
            band: g.band,
        })
        .collect()
}

/// `render_poly_channels_i16` for the poly plan: converts it to the edit list and plays the list.
#[allow(clippy::too_many_arguments)]
pub fn render_poly_channels_i16(
    sources: &[&[i16]],
    rate: u32,
    plan: &[PolyGrain],
    n_streams: usize,
    total_ms: i64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
) -> Result<Vec<i16>, &'static str> {
    render_poly_edits_i16(
        sources,
        rate,
        &poly_edits(plan),
        n_streams,
        total_ms,
        env_pct,
        bands,
        grain_speed,
    )
}

/// Multi-channel poly renderer, the body of [`render_poly_channels_i16`]: the old per-grain plan is an edit list.
/// [`render_poly_mono_i16`] for interleaved multi-channel sources, one int16 slice per channel of equal length.
/// Python `_create_grain` draws the start and the reverse once and cuts every channel from them; a reversed
/// grain is `audioop.reverse` on the interleaved bytes, so output channel `c` takes the reversed cut of source
/// channel `N-1-c` (as in `q_plan::render_q_channels_i16_speed`). Each stream canvas and the master canvas is one
/// flat interleaved buffer; a grain lands at flat index `floor(place * N * rate / 1000)` (Python
/// `overlay_bit_identical`). Stretching (`ss`) is mono only and refuses with more than one channel.
/// The poly renderer: plays the edit list (`gk_grains::Edit`, one row per grain, stream and band on the row).
#[allow(clippy::too_many_arguments)]
pub fn render_poly_edits_i16(
    sources: &[&[i16]],
    rate: u32,
    plan: &[Edit],
    n_streams: usize,
    total_ms: i64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
) -> Result<Vec<i16>, &'static str> {
    let ch = sources.len();
    if ch == 0 {
        return Err("no source channel");
    }
    let stretch_allowed = grain_speed != 1.0;
    let frames = crate::ms_to_frames(total_ms, rate) * ch;
    let mut streams = vec![vec![0i16; frames]; n_streams];
    for g in plan {
        // Python `_create_grain` order: channel cut, tempo change (`ss`), envelope. A source no longer than
        // one grain (`shaped` false) skips both.
        let stretch = stretch_allowed && g.shaped;
        // A banded stream reads only its own band (Python `_create_grain` with the stream's channel list).
        let own: [Option<(f64, f64)>; 1];
        let grain_bands: &[Option<(f64, f64)>] = match g.band {
            Some(b) => {
                own = [Some(b)];
                &own
            }
            None => bands,
        };
        let mut flat: Vec<i16> = Vec::new();
        if ch == 1 {
            let piece = cut_grain_channels_i16(
                sources[0],
                rate,
                g.source_ms,
                g.len_ms,
                g.reversed,
                g.shaped && !stretch,
                env_pct,
                grain_bands,
            )?;
            flat = if stretch {
                stretch_grain_i16(&piece, rate, grain_speed, env_pct)?
            } else {
                piece
            };
        } else {
            let mut cuts = Vec::with_capacity(ch);
            for c in 0..ch {
                let src = if g.reversed {
                    sources[ch - 1 - c]
                } else {
                    sources[c]
                };
                cuts.push(cut_grain_channels_i16(
                    src,
                    rate,
                    g.source_ms,
                    g.len_ms,
                    g.reversed,
                    g.shaped && !stretch,
                    env_pct,
                    grain_bands,
                )?);
            }
            let len = cuts.iter().map(Vec::len).min().unwrap_or(0);
            flat.reserve(len * ch);
            for k in 0..len {
                for cut in &cuts {
                    flat.push(cut[k]);
                }
            }
            // Python `_create_grain` on the stereo segment: the interleaved grain gets the tempo change, then the
            // envelope (the same order as `q_plan`'s stereo `ss` branch).
            if stretch {
                flat = stretch_grain_channels_i16(&flat, ch as u16, rate, grain_speed, env_pct)?;
            }
        }
        let at = (g.place_ms.max(0) as u128 * ch as u128 * rate as u128 / 1000) as usize;
        let canvas = &mut streams[g.stream];
        for (k, &v) in flat.iter().enumerate() {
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
    Ok(out)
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
        let plan = plan_poly(
            395.0,
            &default_streams(),
            3200,
            &ONSETS,
            0.0,
            false,
            &mut rng,
        );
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
        let plan = plan_poly(
            395.0,
            &default_streams(),
            3200,
            &ONSETS,
            0.0,
            false,
            &mut rng,
        );
        let starts: Vec<i64> = plan.iter().map(|g| g.start_ms).collect();
        assert_eq!(starts, PY_STARTS.to_vec());
    }

    #[test]
    fn placement_is_stream_grid_with_python_rounding() {
        let mut rng = PyRandom::seed(0);
        let plan = plan_poly(
            395.0,
            &default_streams(),
            3200,
            &ONSETS,
            0.0,
            false,
            &mut rng,
        );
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

    #[test]
    fn cycle_is_lcm_of_ratios() {
        assert_eq!(cycle_of(&default_streams()), Some(12));
        let s = |r| PolyStream {
            ratio: r,
            length_ms: None,
            band: None,
        };
        assert_eq!(cycle_of(&[s(4), s(6)]), Some(12));
        assert_eq!(cycle_of(&[s(3), s(2)]), Some(6));
        assert_eq!(cycle_of(&[s(5)]), Some(5));
        assert_eq!(cycle_of(&[s(i64::MAX), s(i64::MAX - 1)]), None);
    }

    #[test]
    fn a_banded_stream_reads_only_its_band() {
        // Python: a `pr` stream with `:low-high` gets `channels = [ChannelConfig(low, high)]`, so its grains are
        // band-passed by that band alone. The same single band as the mix's `c` list must render the same plan.
        let src: Vec<i16> = (0..3200).map(|i| ((i * 37) % 2000 - 1000) as i16).collect();
        let banded = [PolyStream {
            ratio: 4,
            length_ms: None,
            band: Some((200.0, 3000.0)),
        }];
        let full = [PolyStream {
            ratio: 4,
            length_ms: None,
            band: None,
        }];
        let mut rng = PyRandom::seed(7);
        let plan_b = plan_poly(395.0, &banded, 3200, &ONSETS, 0.0, false, &mut rng);
        let mut rng = PyRandom::seed(7);
        let plan_f = plan_poly(395.0, &full, 3200, &ONSETS, 0.0, false, &mut rng);
        assert_eq!(plan_b.len(), plan_f.len());
        let out_b =
            render_poly_channels_i16(&[&src], 1000, &plan_b, 1, 3200, 0.0, &[None], 1.0).unwrap();
        let out_c = render_poly_channels_i16(
            &[&src],
            1000,
            &plan_f,
            1,
            3200,
            0.0,
            &[Some((200.0, 3000.0))],
            1.0,
        )
        .unwrap();
        assert_eq!(out_b, out_c);
        let out_full =
            render_poly_channels_i16(&[&src], 1000, &plan_f, 1, 3200, 0.0, &[None], 1.0).unwrap();
        assert_ne!(out_b, out_full, "the band must change the grains");
    }

    #[test]
    fn stream_length_overrides_the_step_and_zero_means_step() {
        let mut rng = PyRandom::seed(0);
        let streams = [
            PolyStream {
                ratio: 4,
                length_ms: Some(50.4),
                band: None,
            },
            PolyStream {
                ratio: 3,
                length_ms: Some(0.0),
                band: None,
            },
        ];
        let plan = plan_poly(395.0, &streams, 3200, &ONSETS, 0.0, false, &mut rng);
        assert!(plan
            .iter()
            .filter(|g| g.stream == 0)
            .all(|g| g.len_ms == 50));
        assert!(plan
            .iter()
            .filter(|g| g.stream == 1)
            .all(|g| g.len_ms == 132));
        let s0: Vec<i64> = plan
            .iter()
            .filter(|g| g.stream == 0)
            .map(|g| g.place_ms)
            .collect();
        assert_eq!(&s0[..3], &[0, 99, 198]);
    }
}

#[cfg(test)]
mod stereo_tests {
    use super::*;

    fn grain(stream: usize, place_ms: i64, start_ms: i64, reverse: bool) -> PolyGrain {
        PolyGrain {
            stream,
            place_ms,
            start_ms,
            len_ms: 2,
            reverse,
            shaped: false,
            band: None,
        }
    }

    /// Rate 1000: one frame per ms. Left is 1..=8, right is 10, 20, ... 80.
    fn stereo_1khz() -> (Vec<i16>, Vec<i16>) {
        ((1..=8).collect(), (1..=8).map(|v| v * 10).collect())
    }

    #[test]
    fn forward_grain_interleaves_left_then_right() {
        let (l, r) = stereo_1khz();
        let out = render_poly_channels_i16(
            &[&l, &r],
            1000,
            &[grain(0, 0, 0, false)],
            1,
            4,
            0.0,
            &[None],
            1.0,
        )
        .unwrap();
        assert_eq!(&out[..4], &[1, 10, 2, 20]);
    }

    /// Python `reverse()` is `audioop.reverse` on the interleaved bytes: time reverses and the channels swap.
    #[test]
    fn reversed_grain_swaps_channels_and_reverses_time() {
        let (l, r) = stereo_1khz();
        let out = render_poly_channels_i16(
            &[&l, &r],
            1000,
            &[grain(0, 0, 0, true)],
            1,
            4,
            0.0,
            &[None],
            1.0,
        )
        .unwrap();
        assert_eq!(&out[..4], &[20, 2, 10, 1]);
    }

    /// Two streams sum on the master canvas with saturation, as in the mono path.
    #[test]
    fn streams_fold_onto_the_master_canvas() {
        let (l, r) = stereo_1khz();
        let plan = [grain(0, 0, 0, false), grain(1, 0, 0, false)];
        let out =
            render_poly_channels_i16(&[&l, &r], 1000, &plan, 2, 4, 0.0, &[None], 1.0).unwrap();
        assert_eq!(&out[..4], &[2, 20, 4, 40]);
    }

    /// `ss` on stereo tempo-changes the interleaved shaped grain (as `q_plan` does) instead of refusing it.
    #[test]
    fn stretch_with_two_channels_renders_interleaved() {
        let (l, r) = stereo_1khz();
        let plan = [PolyGrain {
            stream: 0,
            place_ms: 0,
            start_ms: 0,
            len_ms: 8,
            reverse: false,
            shaped: true,
            band: None,
        }];
        let out =
            render_poly_channels_i16(&[&l, &r], 1000, &plan, 1, 8, 0.0, &[None], 1.5).unwrap();
        assert_eq!(out.len(), 16);
        assert!(out.iter().any(|&v| v != 0));
    }
}
