//! Library mixer building blocks restored for the `gk lib` tool (docs/language.md): measured grain
//! axes, rank calibration, k-means clustering, the numpy-compatible generator and the Markov grain
//! sequence, plus the slot renderer that plays the edit list.

pub mod calibrate;
pub mod cluster;
pub mod features;
pub mod lib_plan;
pub mod npgen;
pub use gk_grains::pyrandom;
pub mod shape;

/// Frames for `ms` at `rate` Hz, floored.
pub fn ms_to_frames(ms: i64, rate: u32) -> usize {
    if ms <= 0 {
        return 0;
    }
    ((ms as u128 * rate as u128) / 1000) as usize
}
