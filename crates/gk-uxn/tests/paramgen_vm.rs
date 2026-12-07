//! The pure-Rust VM runs `uxn_ctrl/paramgen.rom` the way the vendored `uxncli` does. The eight lines
//! below were printed by `uxn_ctrl/bin/uxncli paramgen.rom 0 TICK TICK/256 TICK/4` on this checkout
//! (porter, 2026-12-07). This is a local probe, not the oracle golden: oracle's
//! `tests/reference/uxn_ticks_golden.json` (requested) supersedes it when it lands.

use gk_uxn::vm::run_with_args;

const PROBES: [(u32, &str); 8] = [
    (0, "l 120 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q"),
    (1, "l 450 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q"),
    (2, "l 1100 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q"),
    (3, "l 2000 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q"),
    (4, "l 120 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly"),
    (5, "l 450 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly"),
    (461, "l 450 w 12 s 0.55 c 0,1500;5000,18000 ss 0.9 m poly"),
    (922, "l 1100 w 7 s 0.85 c 0,600;2500,11000 ss 1.8 m lib"),
];

#[test]
fn paramgen_lines_match_the_vendored_uxncli_probes() {
    let rom = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../uxn_ctrl/paramgen.rom"
    ))
    .unwrap();
    for (tick, want) in PROBES {
        let t = tick.to_string();
        let hi = (tick / 256).to_string();
        let mode = (tick / 4).to_string();
        let out = run_with_args(&rom, &["0", &t, &hi, &mode]).unwrap();
        let line = String::from_utf8(out).unwrap();
        assert_eq!(line.trim_end(), want, "tick {tick}");
    }
}

#[test]
fn feedback_is_read_before_the_tick_and_changes_the_c_band() {
    let rom = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../uxn_ctrl/paramgen.rom"
    ))
    .unwrap();
    // Tick 0 selects c band 0 open-loop; feedback 1 flips idx_c to band 1 (feedback & 3).
    let open = String::from_utf8(run_with_args(&rom, &["0", "0", "0", "0"]).unwrap()).unwrap();
    let closed = String::from_utf8(run_with_args(&rom, &["1", "0", "0", "0"]).unwrap()).unwrap();
    assert!(open.contains("c 0,0;1000,15000"), "{open}");
    assert!(closed.contains("c 0,120;700,7000"), "{closed}");
}

#[test]
fn param_lines_follow_the_tick_stream() {
    let rom = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../uxn_ctrl/paramgen.rom"
    ))
    .unwrap();
    let ticks = gk_uxn::tick_numbers(3, 461, 0);
    let lines = gk_uxn::param_lines(&rom, &ticks).unwrap();
    assert_eq!(lines[0], "l 120 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q");
    assert_eq!(
        lines[1],
        "l 450 w 12 s 0.55 c 0,1500;5000,18000 ss 0.9 m poly"
    );
    assert_eq!(
        lines[2],
        "l 1100 w 7 s 0.85 c 0,600;2500,11000 ss 1.8 m lib"
    );
}
