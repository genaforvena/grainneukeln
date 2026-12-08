//! Parity row 181 (Gong closed loop): the preset table of `scripts/grinds/gong_closed_loop.sh` continues one
//! non-repeating tick walk. Each source's `--uxn-start` is where the previous source's last tick plus one stride
//! lands, so the batch never repeats a tick. The oracle golden for the rendered recipes is not written yet.

use gk_cli::grind_presets::{GONG_CLOSED_LOOP, GONG_CLOSED_LOOP_STRIDE, GONG_CLOSED_LOOP_TICKS};

#[test]
fn six_sources_in_the_script_order() {
    let names: Vec<&str> = GONG_CLOSED_LOOP.iter().map(|(s, _)| *s).collect();
    assert_eq!(
        names,
        [
            "gonggede-besakih",
            "kulintang-chime",
            "hsaingwaing",
            "vietnam-gong",
            "bidayuh-gongs",
            "javanese-bronze"
        ]
    );
}

#[test]
fn each_start_is_i_times_ticks_times_stride() {
    for (i, (_, start)) in GONG_CLOSED_LOOP.iter().enumerate() {
        assert_eq!(
            *start,
            i as i64 * GONG_CLOSED_LOOP_TICKS * GONG_CLOSED_LOOP_STRIDE,
            "source {i}"
        );
    }
}

#[test]
fn the_walk_continues_across_sources_without_repeats() {
    let mut all = Vec::new();
    for (_, start) in GONG_CLOSED_LOOP {
        let run = gk_uxn::tick_numbers(GONG_CLOSED_LOOP_TICKS, GONG_CLOSED_LOOP_STRIDE, *start);
        all.extend(run);
    }
    let mut sorted = all.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "no tick repeats across the batch");
    for pair in all.windows(2) {
        assert_eq!(pair[1] - pair[0], GONG_CLOSED_LOOP_STRIDE);
    }
}
