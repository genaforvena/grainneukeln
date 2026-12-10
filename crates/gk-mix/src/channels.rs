//! `rw` with several channels (Python `default_mixer._create_chunk` with a `c` band list): each channel
//! cuts its own slice (from the primary, or from `src2` when tagged with the `2:` prefix), band-filters it,
//! and overlays it into one silent grain slot with int16 saturation. The envelope is applied to the overlaid
//! slot. Start positions come from `gk_grains::plan_rw_channels`, one per channel per grain.

use crate::shape::{apply_envelope_i16, band_i16, slice_source};

/// One channel of a `c` band list: its band in Hz (`None` is raw), and whether it reads `src2`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Channel {
    pub band: Option<(f64, f64)>,
    pub source2: bool,
}

/// Render the channel plan on mono int16 sources. `src2` is `None` when no second source is loaded, which
/// makes a `source2` channel read the primary, as Python does. `rows` holds one start row per grain, one start
/// per channel. The output is `rows.len() * sample_length_ms` ms, cut to `target_ms` when given.
#[allow(clippy::too_many_arguments)]
pub fn render_rw_channels(
    primary: &[i16],
    src2: Option<&[i16]>,
    rate: u32,
    channels: &[Channel],
    rows: &[Vec<i64>],
    sample_length_ms: i64,
    env_pct: f64,
    target_ms: Option<i64>,
) -> Result<Vec<i16>, &'static str> {
    let slots: Vec<Vec<(Channel, i64)>> = rows
        .iter()
        .map(|row| channels.iter().copied().zip(row.iter().copied()).collect())
        .collect();
    play_layers(
        primary,
        src2,
        rate,
        &slots,
        sample_length_ms,
        env_pct,
        target_ms,
    )
}

/// Play an edit list of layered slots: each slot is one grain, and each `(channel, start_ms)` in it is a
/// cut of `sample_length_ms` from the primary (or `src2`), band-filtered, overlaid into the slot with int16
/// saturation. The envelope is applied to the overlaid slot. Slots are concatenated and cut to `target_ms`.
#[allow(clippy::too_many_arguments)]
pub fn play_layers(
    primary: &[i16],
    src2: Option<&[i16]>,
    rate: u32,
    slots: &[Vec<(Channel, i64)>],
    sample_length_ms: i64,
    env_pct: f64,
    target_ms: Option<i64>,
) -> Result<Vec<i16>, &'static str> {
    let slot_frames = crate::ms_to_frames(sample_length_ms, rate);
    let mut out: Vec<i16> = Vec::with_capacity(slots.len() * slot_frames);
    for layers in slots {
        let mut slot = vec![0i16; slot_frames];
        for &(channel, start) in layers {
            let piece = slice_source(
                primary,
                src2,
                rate,
                channel.source2,
                start,
                sample_length_ms,
            );
            let piece = match channel.band {
                Some(band) => band_i16(&piece, rate, band)?,
                None => piece,
            };
            // pydub overlay: each sample is added with int16 saturation.
            for (dst, &v) in slot.iter_mut().zip(&piece) {
                *dst = dst.saturating_add(v);
            }
        }
        if env_pct > 0.0 {
            // The envelope may keep one frame fewer than the slot; the zero pad is the same sample.
            let mut shaped = apply_envelope_i16(&slot, rate, sample_length_ms, env_pct);
            shaped.resize(slot_frames, 0);
            out.extend_from_slice(&shaped);
        } else {
            out.extend_from_slice(&slot);
        }
    }
    if let Some(t) = target_ms.filter(|t| *t > 0) {
        out.truncate(crate::ms_to_frames(t, rate));
    }
    Ok(out)
}
