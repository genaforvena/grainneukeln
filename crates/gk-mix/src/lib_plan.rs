//! The library mixer (`m lib`, Python `automixer/mixers/library_mixer.py::mix`): cut the
//! grains on the beat grid, measure and calibrate their four axes, cluster them, then sequence them
//! with a Markov walk over the clusters (`similarity` or `contrast`). Each grain is the source slice
//! of its grain length, enveloped (`env`, default 8 %), and the slots are concatenated.
//!
//! Draw order (numpy `default_rng(seed)`): `integers(n_clusters)` for the start cluster, then per
//! step `choice(pool)` and one `next_cluster` step. The reverse gate (`amc rv`, [`reverse_draws`])
//! draws from a stream of its own, salted by [`REVERSE_STREAM_SALT`], so the grain sequence is the
//! same with and without `rv`.

use crate::calibrate::calibrate_axis;
use crate::cluster::{cluster, next_cluster};
use crate::features::{
    hpss_ratio, mono_peak_normalised, rhythm_density, rms_mean, spectral_centroid_mean,
};
use crate::ms_to_frames;
use crate::npgen::DefaultRng;
use crate::shape::{apply_envelope, apply_envelope_i16};
use gk_audio::Audio;
use gk_grains::Edit;

/// Number of library axes, in the golden column order: centroid, rms, rhythm_density, hpss_ratio.
pub const AXES: usize = 4;

/// Salt of the `rv` reverse stream of the library mixer (see [`render_lib`]); keeps it apart from the
/// grain-sequence stream seeded by the same `seed`.
const REVERSE_STREAM_SALT: u64 = 0x5256_5245_5253_4521;

/// Raw axes of one grain (mono samples, already cut): `measure_grain` in Python's order.
pub fn measure_grain(grain: &[f32], rate: u32) -> [f64; AXES] {
    let y = mono_peak_normalised(grain, 1);
    [
        spectral_centroid_mean(&y, rate),
        rms_mean(&y),
        rhythm_density(&y, rate),
        hpss_ratio(&y),
    ]
}

/// Grain positions on the beat grid that fit the source: beats in `[0, total - grain_len]`. Fewer than
/// two beats tiles the source at `grain_len` steps (Python's honest fallback).
pub fn grain_positions(beats_ms: &[i64], total_ms: i64, grain_len_ms: i64) -> Vec<i64> {
    let mut beats: Vec<i64> = beats_ms.to_vec();
    beats.sort_unstable();
    let last = total_ms - grain_len_ms;
    let positions: Vec<i64> = beats.into_iter().filter(|&b| 0 <= b && b <= last).collect();
    if positions.len() >= 2 {
        return positions;
    }
    let step = grain_len_ms.max(1);
    let stop = (total_ms - grain_len_ms).max(1);
    (0..stop).step_by(step as usize).collect()
}

/// Calibrated axis rows (one per grain) of the grains at `positions`, each `grain_len_ms` long.
pub fn library_features(source: &Audio, positions: &[i64], grain_len_ms: i64) -> Vec<Vec<f64>> {
    let rate = source.sample_rate;
    let ch = source.channels as usize;
    let raw: Vec<[f64; AXES]> = positions
        .iter()
        .map(|&p| {
            let begin = ms_to_frames(p, rate).min(source.frames());
            let end = ms_to_frames(p + grain_len_ms, rate).min(source.frames());
            // Python `measure_grain` takes `_to_mono_float(seg)`: the channel mean, peak-normalised.
            let mono: Vec<f32> = source.samples[begin * ch..end * ch]
                .chunks(ch)
                .map(|c| c.iter().sum::<f32>() / c.len() as f32)
                .collect();
            measure_grain(&mono, rate)
        })
        .collect();
    let mut cols: Vec<Vec<f64>> = (0..AXES).map(|_| Vec::with_capacity(raw.len())).collect();
    for row in &raw {
        for (col, v) in cols.iter_mut().zip(row) {
            col.push(*v);
        }
    }
    let calibrated: Vec<Vec<f64>> = cols.iter().map(|c| calibrate_axis(c)).collect();
    (0..raw.len())
        .map(|i| calibrated.iter().map(|c| c[i]).collect())
        .collect()
}

/// The grain sequence (indices into the grain list), `steps` long. Clustering is k-means seeded with `seed`
/// (Python `apply_seed` sets numpy's global RNG to `config.seed`, which scipy's `kmeans2` draws from); the walk
/// draws from `default_rng(seed)`.
pub fn lib_sequence(
    norm: &[Vec<f64>],
    k: usize,
    contrast: bool,
    seed: u64,
    steps: usize,
) -> Vec<usize> {
    let (labels, centroids) = cluster(norm, k, seed as u32);
    let n_clusters = centroids.len();
    let n_grains = norm.len();
    let members: Vec<Vec<usize>> = (0..n_clusters)
        .map(|c| (0..n_grains).filter(|&i| labels[i] == c).collect())
        .collect();
    let mut rng = DefaultRng::new(seed);
    let mut cur = rng.integers(n_clusters as u32) as usize;
    let mut seq = Vec::with_capacity(steps);
    for _ in 0..steps {
        let pool: Vec<usize> = if members[cur].is_empty() {
            (0..n_grains).collect()
        } else {
            members[cur].clone()
        };
        seq.push(pool[rng.choice_index(pool.len() as u32) as usize]);
        cur = next_cluster(cur, &centroids, contrast, &mut rng);
    }
    seq
}

/// Render the sequenced grains. Each slot is the source slice of `grain_len_ms` (zero-padded to its
/// length), overlaid once per band (Python `_render_grain`: every channel reads the same position, is
/// band-passed unless `None`, and is overlaid), then enveloped by `env_pct`. The slots are concatenated in
/// sequence order. `[None]` is the plain grain.
///
/// `reverses` (`amc rv`, from [`reverse_draws`]): one flag per slot, in draw order; a reversed cut is
/// flipped before the band-pass, as Python `maybe_reverse` does in `_render_grain`. The caller draws
/// them once so the grain log and this render read the same list. Empty (or short) means forward.
///
/// The reverse draws of a render, one per slot of its sequence, in draw order: a stream of its own
/// (`seed` salted, so the grain sequence is untouched), for the caller to log and hand to [`render_lib`].
/// Empty when `reverse_prob == 0` (no draw happens then).
pub fn reverse_draws(slots: usize, reverse_prob: f64, seed: u64) -> Vec<bool> {
    if reverse_prob <= 0.0 {
        return Vec::new();
    }
    let mut rng = DefaultRng::new(seed ^ REVERSE_STREAM_SALT);
    (0..slots).map(|_| rng.next_f64() < reverse_prob).collect()
}

/// The edit list of a `m lib` render: slot `i` plays the grain `seq[i]` (cut at `positions[seq[i]]`)
/// at `i * grain_len_ms`, reversed when `reverses[i]` says so. Empty `reverses` means all forward.
pub fn lib_edits(
    positions: &[i64],
    grain_len_ms: i64,
    seq: &[usize],
    reverses: &[bool],
) -> Vec<Edit> {
    seq.iter()
        .enumerate()
        .map(|(i, &g)| Edit {
            place_ms: i as i64 * grain_len_ms,
            source_ms: positions[g],
            reversed: reverses.get(i).copied().unwrap_or(false),
            len_ms: grain_len_ms,
            env_pct: 0,
            speed_milli: 1000,
            fill: false,
            slot: 0,
            shaped: false,
            cut_ms: 0,
            stream: 0,
            band: None,
        })
        .collect()
}

/// Plays an edit list (see [`lib_edits`]): one slot per edit, cut from `source_ms`, reversed if flagged.
#[allow(clippy::too_many_arguments)]
pub fn render_lib(
    source: &Audio,
    edits: &[Edit],
    grain_len_ms: i64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
) -> Result<Audio, &'static str> {
    let rate = source.sample_rate;
    let ch = source.channels as usize;
    let slot_frames = ms_to_frames(grain_len_ms, rate);
    let mut samples: Vec<f32> = Vec::with_capacity(edits.len() * slot_frames * ch);
    for edit in edits {
        let begin = ms_to_frames(edit.source_ms, rate).min(source.frames());
        let end = ms_to_frames(edit.source_ms + grain_len_ms, rate).min(source.frames());
        let mut slot = vec![0.0f32; slot_frames * ch];
        // floor(a+b)-floor(a) can exceed the slot's floor(b) by one frame when grain_len_ms is not a whole
        // number of frames (250 ms at 22050 Hz): clamp to the slot instead of panicking.
        let n = ((end - begin) * ch).min(slot.len());
        let reversed = edit.reversed;
        for band in bands {
            let cut_src = &source.samples[begin * ch..begin * ch + n];
            let cut_rev: Vec<f32>;
            let cut: &[f32] = if reversed {
                cut_rev = cut_src.chunks_exact(ch).rev().flatten().copied().collect();
                &cut_rev
            } else {
                cut_src
            };
            let piece = match band {
                Some((low, high)) if !cut.is_empty() => {
                    let piece = Audio {
                        samples: cut.to_vec(),
                        channels: source.channels,
                        sample_rate: rate,
                    };
                    gk_filter::band_pass(&piece, *low, *high)?.samples
                }
                _ => cut.to_vec(),
            };
            for (dst, v) in slot[..n].iter_mut().zip(piece) {
                *dst += v;
            }
        }
        if grain_speed == 1.0 {
            apply_envelope(&mut slot, ch, rate, grain_len_ms, env_pct);
            samples.extend_from_slice(&slot);
        } else {
            // `ss`: the summed int16 slot (interleaved) is tempo-changed, then enveloped over its new length.
            let piece: Vec<i16> = slot
                .iter()
                .map(|&v| (v * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16)
                .collect();
            let piece =
                stretch_grain_channels_i16(&piece, source.channels, rate, grain_speed, env_pct)?;
            samples.extend(piece.iter().map(|&v| f32::from(v) / 32768.0));
        }
    }
    Ok(Audio {
        samples,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Legacy `ss` grain speed: `change_audioseg_tempo` on the interleaved int16 slot per channel,
/// then the envelope sized by the stretched length in whole milliseconds (pydub `len`, round half-even).
fn stretch_grain_channels_i16(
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

/// The envelope on interleaved int16, one channel at a time; the gain depends only on the frame
/// index, so this equals pydub's frame-wise fade on the whole segment.
fn envelope_interleaved_i16(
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

#[cfg(test)]
mod band_tests {
    use super::*;

    #[test]
    fn channel_list_overlays_each_band_into_one_slot_before_the_envelope() {
        // `c` on `m lib`: [None, band] is the sum of the two single-band slots (env 0 keeps the envelope off).
        let rate = 1000;
        let src = Audio {
            samples: (0..64)
                .map(|i| ((i * 37) % 200) as f32 / 100.0 - 1.0)
                .collect(),
            channels: 1,
            sample_rate: rate,
        };
        let positions = [0i64, 8];
        let seq = [0usize, 1];
        let band = (100.0, 300.0);
        let render = |bands: &[Option<(f64, f64)>]| {
            render_lib(
                &src,
                &lib_edits(&positions, 6, &seq, &[]),
                6,
                0.0,
                bands,
                1.0,
            )
            .unwrap()
            .samples
        };
        let a = render(&[None]);
        let b = render(&[Some(band)]);
        let both = render(&[None, Some(band)]);
        assert_eq!(both.len(), a.len());
        for ((x, y), z) in a.iter().zip(&b).zip(&both) {
            assert!((x + y - z).abs() < 1e-6);
        }
    }

    #[test]
    fn grain_speed_stretches_every_slot_before_it_is_appended() {
        let rate = 8000;
        let src = Audio {
            samples: (0..8000)
                .map(|i| ((i * 37) % 200) as f32 / 200.0 - 0.5)
                .collect(),
            channels: 1,
            sample_rate: rate,
        };
        let render = |speed| {
            let edits = lib_edits(&[0, 500], 250, &[0, 1], &[]);
            render_lib(&src, &edits, 250, 8.0, &[None], speed)
                .unwrap()
                .samples
                .len()
        };
        assert_eq!(render(1.0), 4000);
        // 2000 frames at half speed are about 4000; the envelope keeps all but the last frame or so.
        assert!((7990..=8000).contains(&render(0.5)), "{}", render(0.5));
    }
}

#[cfg(test)]
mod stereo_tests {
    use super::*;

    #[test]
    fn stereo_features_are_the_features_of_the_channel_mean() {
        // Python `measure_grain` reads `_to_mono_float(seg)`: a stereo grain is measured as its channel
        // mean. Two identical channels must therefore measure exactly like the mono signal.
        let mono: Vec<f32> = (0..22050)
            .map(|i| ((i as f32) * 0.031).sin() * 0.4 + ((i as f32) * 0.17).sin() * 0.1)
            .collect();
        let stereo = Audio {
            samples: mono.iter().flat_map(|&v| [v, v]).collect(),
            channels: 2,
            sample_rate: 22050,
        };
        let plain = Audio {
            samples: mono,
            channels: 1,
            sample_rate: 22050,
        };
        let positions = [0, 300, 600];
        assert_eq!(
            library_features(&stereo, &positions, 250),
            library_features(&plain, &positions, 250)
        );
    }
}

#[cfg(test)]
mod sequence_tests {
    use super::*;

    #[test]
    fn lib_sequence_is_python_sequence_for_seed_7() {
        // Oracle golden (lib sim, lk 3, real_rhythm, seed 7; Python `LibraryAutoMixer.mix` `sequence`, first 61
        // steps). Python clusters with the seed as the numpy global seed, so labels are 1 0 2 1 1 1 1 0 2 1 1 1.
        let norm: Vec<Vec<f64>> = [
            [0.909, 0.182, 0.5, 1.0],
            [0.045, 0.045, 0.5, 0.045],
            [0.182, 0.545, 0.5, 0.182],
            [0.818, 0.909, 0.5, 0.364],
            [0.364, 0.727, 0.5, 0.636],
            [0.636, 0.364, 0.5, 0.818],
            [1.0, 0.273, 0.5, 0.909],
            [0.045, 0.045, 0.5, 0.045],
            [0.273, 1.0, 0.5, 0.273],
            [0.545, 0.455, 0.5, 0.455],
            [0.727, 0.636, 0.5, 0.545],
            [0.455, 0.818, 0.5, 0.727],
        ]
        .iter()
        .map(|r| r.to_vec())
        .collect();
        let golden = [
            8, 8, 10, 4, 7, 3, 10, 4, 4, 5, 6, 8, 8, 2, 3, 0, 1, 7, 2, 2, 8, 11, 0, 11, 3, 7, 7, 7,
            7, 9, 9, 1, 7, 9, 4, 7, 1, 1, 7, 2, 8, 8, 9, 4, 3, 1, 7, 1, 2, 8, 2, 8, 8, 6, 2, 2, 2,
            8, 8, 2, 1,
        ];
        assert_eq!(
            lib_sequence(&norm, 3, false, 7, golden.len()),
            golden.to_vec()
        );
    }
}

#[cfg(test)]
mod reverse_tests {
    use super::*;

    #[test]
    fn no_draw_at_zero_probability() {
        assert!(reverse_draws(100, 0.0, 7).is_empty());
    }

    #[test]
    fn draws_match_numpy_pcg64_with_the_salted_seed() {
        // numpy `default_rng(0 ^ 0x5256524552534521).random(16) < 0.5`, computed by the oracle with
        // numpy `Generator(PCG64)` (the stream `DefaultRng` reproduces). One flag per slot, in draw
        // order; a golden here pins the salt and the stream, not just the rate.
        let expected = [
            false, false, false, true, false, true, false, false, true, false, false, false, true,
            true, true, false,
        ];
        assert_eq!(reverse_draws(expected.len(), 0.5, 0), expected.to_vec());
    }

    #[test]
    fn rate_is_within_four_standard_errors_and_the_off_switch_reverses_none() {
        // The matrix bound (parity row 110): over 20000 draws at p, the reversed fraction lies within
        // 4 standard errors of p. Deterministic per seed, so the bound is checked, not sampled.
        for p in [0.25, 0.5, 0.75] {
            let n = 20000;
            let rate = reverse_draws(n, p, 3).iter().filter(|&&r| r).count() as f64 / n as f64;
            let bound = 4.0 * (p * (1.0 - p) / n as f64).sqrt();
            assert!(
                (rate - p).abs() <= bound,
                "p {p}: rate {rate} bound {bound}"
            );
        }
        assert!(reverse_draws(100, 0.0, 3).iter().all(|&r| !r));
    }

    #[test]
    fn reverse_flags_do_not_move_a_grain_on_the_grid() {
        let positions = [0i64, 120, 240, 360];
        let seq = [0usize, 2, 1, 3, 0];
        let reverses = reverse_draws(seq.len(), 0.5, 1);
        let forward = lib_edits(&positions, 120, &seq, &[]);
        let reversed = lib_edits(&positions, 120, &seq, &reverses);
        let grid = |e: &Edit| (e.place_ms, e.source_ms);
        assert_eq!(
            forward.iter().map(grid).collect::<Vec<_>>(),
            reversed.iter().map(grid).collect::<Vec<_>>()
        );
        assert!(reversed
            .iter()
            .zip(&forward)
            .any(|(r, f)| r.reversed && !f.reversed));
        assert!(forward.iter().all(|e| !e.reversed));
    }
}
