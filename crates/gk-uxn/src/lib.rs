//! The Uxn param stream's tick numbers (Python `automixer/uxn_stream.py` `tick_numbers`).
//!
//! The ROM packs four axes into the tick's low byte at two bits each, so a stride co-prime with 256
//! makes every axis advance each tick. `start` offsets the walk so batches continue where they stopped.

/// The tick numbers a run of `ticks` renders uses: `start, start+stride, ...`.
///
/// Python clamps each input first: `ticks` and `start` at 0 or more, `stride` at 1 or more.
pub mod vm;

/// The vendored param-sequencer ROM, compiled in so a release binary needs no repository next to it.
pub const DEFAULT_ROM: &[u8] = include_bytes!("../../../uxn_ctrl/paramgen.rom");

pub fn tick_numbers(ticks: i64, stride: i64, start: i64) -> Vec<i64> {
    let n = ticks.max(0);
    let s = stride.max(1);
    let b = start.max(0);
    (0..n).map(|k| b + k * s).collect()
}

/// The param lines the ROM emits for each tick of a run (Python `preview_uxn_sequence` without the
/// closed-loop feedback: open-loop, feedback byte 0). `ticks` comes from [`tick_numbers`].
pub fn param_lines(rom: &[u8], ticks: &[i64]) -> Result<Vec<String>, vm::VmError> {
    param_lines_with_feedback(rom, ticks, &vec![0; ticks.len()])
}

/// The param lines for each tick with its own feedback byte (Python `uxn_tick(tick, feedback=...)`,
/// `run_uxn_sequence(closed_loop=True)`). `feedback[i]` goes with `ticks[i]`; the ROM reads only its low
/// two bits. Each tick gets the four argv tokens `uxncli` reads in order: feedback, tick, tick // 256,
/// tick // 4.
pub fn param_lines_with_feedback(
    rom: &[u8],
    ticks: &[i64],
    feedback: &[u8],
) -> Result<Vec<String>, vm::VmError> {
    ticks
        .iter()
        .zip(feedback)
        .map(|(&t, &f)| {
            let feedback = f.to_string();
            let tick = t.to_string();
            let macro_tick = (t / 256).to_string();
            let mode_tick = (t / 4).to_string();
            let out = vm::run_with_args(rom, &[&feedback, &tick, &macro_tick, &mode_tick])?;
            Ok(String::from_utf8_lossy(&out).trim_end().to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::tick_numbers;

    #[test]
    fn default_stride_one_walks_from_zero() {
        assert_eq!(tick_numbers(4, 1, 0), vec![0, 1, 2, 3]);
    }

    #[test]
    fn stride_461_steps_by_461() {
        assert_eq!(tick_numbers(3, 461, 0), vec![0, 461, 922]);
    }

    #[test]
    fn start_offsets_the_walk() {
        assert_eq!(tick_numbers(3, 461, 5), vec![5, 466, 927]);
    }

    #[test]
    fn negative_and_zero_inputs_clamp_like_python() {
        assert_eq!(tick_numbers(-2, 1, 0), Vec::<i64>::new());
        assert_eq!(tick_numbers(3, 0, -4), vec![0, 1, 2]);
        assert_eq!(tick_numbers(3, -9, 2), vec![2, 3, 4]);
    }

    #[test]
    fn stride_461_covers_all_four_axis_values_in_twelve_ticks() {
        // The Python docstring's claim (verified in test_uxn_stream): low byte values over 12 ticks.
        let ticks = tick_numbers(12, 461, 0);
        let mut low_bits: Vec<i64> = ticks.iter().map(|t| t & 3).collect();
        low_bits.sort();
        low_bits.dedup();
        assert_eq!(low_bits, vec![0, 1, 2, 3]);
    }
}
