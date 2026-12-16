//! Seam 3 of the grainneukeln Rust port: the beat grid and beat detection that grains snap to.
//!
//! The grid is a port of `automixer/utils.py` `beat_grid_floor`: beats are integer milliseconds;
//! the grid is the skeleton every grain starts on. `beats` runs the M1 beat tracker over decoded
//! audio. `gk-audio` and `gk-onset` are pure Rust and build for every delivery target.

pub mod beats;

/// Grid period of the floor grid in milliseconds (`beat_grid_floor` default).
pub const FLOOR_PERIOD_MS: i64 = 500;
/// Fewer beats than this are replaced by the floor grid (`beat_grid_floor` default).
pub const FLOOR_MIN_BEATS: usize = 4;

/// Port of `beat_grid_floor`: fewer than `min_beats` beats and a source of at least two grid
/// periods are replaced by an even grid `0, period, 2 * period, ...` below `int(duration_ms)`.
/// Otherwise the beats are returned untouched. Beats are integer milliseconds.
pub fn beat_grid_floor(
    beats_ms: &[i64],
    duration_ms: f64,
    grid_period_ms: i64,
    min_beats: usize,
) -> Vec<i64> {
    if beats_ms.len() >= min_beats {
        return beats_ms.to_vec();
    }
    if duration_ms < (grid_period_ms * 2) as f64 {
        return beats_ms.to_vec();
    }
    let end = duration_ms.trunc() as i64;
    (0..end).step_by(grid_period_ms as usize).collect()
}

/// The M1 grid: `beat_grid_floor` with the default 500 ms period and 4-beat minimum.
pub fn grid_ms(beats_ms: &[i64], duration_ms: f64) -> Vec<i64> {
    beat_grid_floor(beats_ms, duration_ms, FLOOR_PERIOD_MS, FLOOR_MIN_BEATS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_untouched_at_four_or_more() {
        assert_eq!(
            beat_grid_floor(&[10, 20, 30, 40], 10_000.0, 500, 4),
            vec![10, 20, 30, 40]
        );
        assert_eq!(beat_grid_floor(&[1, 2, 3, 4, 5], 10_000.0, 500, 4).len(), 5);
    }

    #[test]
    fn floor_zero_beats_gives_full_grid() {
        let g = beat_grid_floor(&[], 5_000.0, 500, 4);
        assert_eq!(
            g,
            vec![0, 500, 1000, 1500, 2000, 2500, 3000, 3500, 4000, 4500]
        );
    }

    #[test]
    fn floor_one_and_three_beats_replaced() {
        let one = beat_grid_floor(&[1234], 2_000.0, 500, 4);
        assert_eq!(one, vec![0, 500, 1000, 1500]);
        let three = beat_grid_floor(&[100, 700, 1300], 1_000.0, 500, 4);
        assert_eq!(three, vec![0, 500]);
    }

    #[test]
    fn floor_short_source_untouched() {
        // Below two grid periods (1000 ms) the beats are returned as they are, even when few.
        assert_eq!(beat_grid_floor(&[], 999.0, 500, 4), Vec::<i64>::new());
        assert_eq!(beat_grid_floor(&[7], 999.0, 500, 4), vec![7]);
        assert_eq!(beat_grid_floor(&[7], 1000.0, 500, 4), vec![0, 500]);
    }

    #[test]
    fn grid_ms_uses_m1_defaults() {
        assert_eq!(grid_ms(&[], 2_000.0), vec![0, 500, 1000, 1500]);
        assert_eq!(grid_ms(&[1, 2, 3, 4], 2_000.0), vec![1, 2, 3, 4]);
    }
}
