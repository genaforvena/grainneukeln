//! Regenerates the gk-lang golden TSVs from the rules in docs/language.md, independent of
//! gk-lang. Port of the former tests/reference/make_gk_lang_*_reference.py generators;
//! output is byte-identical to them.
//!
//! Usage: oracle-lang-goldens [NAME]        print one table (or all, concatenated) to stdout
//!        oracle-lang-goldens --out DIR     write all 13 gk_lang_<name>_golden.tsv into DIR
//!
//! Names: band, euclid, fill, gain, mirror, mix, mute, onset, poly, random, slice, snap, ss,
//! stretch.

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const BEAT_MS: f64 = 500.0;

/// Half away from zero, matching Python's `math.floor(x + 0.5)` for x >= 0.
fn round_half_up(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

fn push_int(out: &mut String, x: i64) {
    out.push_str(&x.to_string());
}

/// Python `:g` for the small values used here (integers without a trailing `.0`).
fn fmt_g(x: f64, out: &mut String) {
    if x.fract() == 0.0 {
        out.push_str(&format!("{}", x as i64));
    } else {
        out.push_str(&format!("{}", x));
    }
}

fn hits_places(pattern: &str, cycle_beats: f64, total_ms: f64) -> Vec<i64> {
    let cycle_ms = cycle_beats * BEAT_MS;
    let slot_ms = cycle_ms / pattern.len() as f64;
    let mut places = Vec::new();
    let mut cycle = 0;
    while (cycle as f64) * cycle_ms < total_ms {
        for (i, c) in pattern.chars().enumerate() {
            let t = (cycle as f64) * cycle_ms + (i as f64) * slot_ms;
            if c == 'x' && t < total_ms {
                places.push(round_half_up(t));
            }
        }
        cycle += 1;
    }
    places
}

fn band() -> String {
    const SCRIPTS: &[(&str, &str)] = &[
        ("grid 2", "none"),
        ("grid 2 | band 300 4000", "300 4000"),
        ("band 300 4000 | band raw", "none"),
        ("band 300 4000 | band 3000 200", "300 4000"),
        ("band 300 4000 | band 0 3000", "300 4000"),
        ("band 300 4000 | band 3000", "300 4000"),
        ("band 500 4000 | band 100 2000", "100 2000"),
        ("band 300 4000 | band 4000 300", "300 4000"),
        ("mix \"band 300 4000\"", "300 4000"),
        ("band 300 4000 | mix \"band raw\"", "none"),
        ("band 1e3 4e3", "1000 4000"),
        ("band -300 4000", "none"),
        ("band inf 4000", "none"),
        ("band 300", "none"),
    ];
    let mut out = String::from("# script\tband\n");
    for (script, b) in SCRIPTS {
        out.push_str(script);
        out.push('\t');
        out.push_str(b);
        out.push('\n');
    }
    out
}

fn bjorklund(steps: usize, pulses: usize) -> Vec<u8> {
    let pulses = steps.min(pulses);
    let mut counts: Vec<usize> = Vec::new();
    let mut remainders: Vec<usize> = vec![pulses];
    let mut divisor = steps - pulses;
    let mut level = 0usize;
    loop {
        counts.push(divisor / remainders[level]);
        remainders.push(divisor % remainders[level]);
        divisor = remainders[level];
        level += 1;
        if remainders[level] <= 1 {
            break;
        }
    }
    counts.push(divisor);

    fn build(lv: isize, counts: &[usize], remainders: &[usize]) -> Vec<u8> {
        if lv == -1 {
            return vec![0];
        }
        if lv == -2 {
            return vec![1];
        }
        let lv = lv as usize;
        let mut seq = Vec::new();
        for _ in 0..counts[lv] {
            seq.extend(build(lv as isize - 1, counts, remainders));
        }
        if remainders[lv] != 0 {
            seq.extend(build(lv as isize - 2, counts, remainders));
        }
        seq
    }

    let seq = build(level as isize, &counts, &remainders);
    let i = seq.iter().position(|&x| x == 1).expect("a pulse");
    let mut rotated = seq[i..].to_vec();
    rotated.extend_from_slice(&seq[..i]);
    rotated
}

fn euclid() -> String {
    let cases = [
        (3usize, 8usize, 800.0, 800.0),
        (5, 8, 800.0, 800.0),
        (3, 8, 500.0, 500.0),
        (5, 8, 500.0, 500.0),
    ];
    let mut out = String::from("# k\tn\tbeat_ms\ttotal_ms\tplace_ms\n");
    for (k, n, beat_ms, total_ms) in cases {
        let slot = beat_ms / n as f64;
        let pattern = bjorklund(n, k);
        let mut times: Vec<i64> = Vec::new();
        let mut cycle = 0usize;
        while (cycle as f64) * beat_ms < total_ms {
            for (i, &hit) in pattern.iter().enumerate() {
                let t = (cycle as f64) * beat_ms + (i as f64) * slot;
                if hit == 1 && t < total_ms {
                    times.push(round_half_up(t));
                }
            }
            cycle += 1;
        }
        push_int(&mut out, k as i64);
        out.push('\t');
        push_int(&mut out, n as i64);
        out.push('\t');
        fmt_g(beat_ms, &mut out);
        out.push('\t');
        fmt_g(total_ms, &mut out);
        out.push('\t');
        for (j, t) in times.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            push_int(&mut out, *t);
        }
        out.push('\n');
    }
    out
}

fn fill() -> String {
    let cases: &[(&str, usize, i64, i64)] = &[
        ("slice /3 | grid 1 fill", 1, 167, 1100),
        ("slice *2 | grid 1 fill", 1, 1000, 1000),
        ("slice /2 | grid 2 fill", 2, 250, 2000),
        ("grid 1 fill", 1, 500, 800),
        ("slice 120 | grid 2 fill", 2, 120, 3000),
    ];
    let mut out = String::from("# script\ttotal_ms\tplace_ms\tlen_ms\tfill_ms\n");
    for (script, beats, length_ms, total_ms) in cases {
        let window = ((*beats as f64) * BEAT_MS).max(*length_ms as f64);
        let per_window = ((window / (*length_ms as f64) - 1e-9).ceil() as i64).max(1);
        let slot = window / per_window as f64;
        let count = ((*total_ms as f64) / slot).ceil() as i64;
        for i in 0..count {
            let place = round_half_up(i as f64 * slot);
            let end = round_half_up((i + 1) as f64 * slot).min(*total_ms);
            if end > place {
                out.push_str(script);
                out.push('\t');
                push_int(&mut out, *total_ms);
                out.push('\t');
                push_int(&mut out, place);
                out.push('\t');
                push_int(&mut out, end - place);
                out.push('\t');
                push_int(&mut out, end - place);
                out.push('\n');
            }
        }
    }
    out
}

fn gain() -> String {
    let total_ms = 2000.0;
    let tresillo = hits_places("x..x..x.", 2.0, total_ms);
    let bembe = hits_places("x.xx.x.xx.x.", 4.0, total_ms);
    // Stable sort by place: outer (tresillo) first on a tie, then inner (bembe).
    let mut merged: Vec<(i64, f64)> = Vec::new();
    for p in &tresillo {
        merged.push((*p, 1.0));
    }
    for p in &bembe {
        merged.push((*p, 0.5));
    }
    merged.sort_by_key(|row| row.0);
    let case_rows: Vec<(&str, Vec<(i64, f64)>)> = vec![
        (
            "grid 1 | pat tresillo | gain 0.5",
            tresillo.iter().map(|p| (*p, 0.5)).collect(),
        ),
        (
            "grid 1 | pat tresillo | gain 0.5 | gain 2",
            tresillo.iter().map(|p| (*p, 2.0)).collect(),
        ),
        (
            "grid 1 | pat tresillo | gain 0",
            tresillo.iter().map(|p| (*p, 1.0)).collect(),
        ),
        (
            "grid 1 | pat tresillo | gain 0.5 | gain -2",
            tresillo.iter().map(|p| (*p, 0.5)).collect(),
        ),
        (
            "grid 1 | pat tresillo | mix \"pat bembe | gain 0.5\"",
            merged.clone(),
        ),
        (
            "grid 1 | pat tresillo | mix \"pat bembe\" | gain 0.5",
            merged.iter().map(|r| (r.0, 0.5)).collect(),
        ),
        (
            "grid 1 | pat tresillo | mix \"gain 0.5 | pat bembe\"",
            merged.iter().map(|r| (r.0, 1.0)).collect(),
        ),
    ];
    let mut out = String::from("# script\tplace_ms\tgain\n");
    for (script, rows) in case_rows {
        for (place, g) in rows {
            out.push_str(script);
            out.push('\t');
            push_int(&mut out, place);
            out.push('\t');
            fmt_g(g, &mut out);
            out.push('\n');
        }
    }
    out
}

fn mirror() -> String {
    let cycle_ms = 2.0 * BEAT_MS;
    let pattern = "x..x..x.";
    let slots = pattern.len();
    let slot_ms = cycle_ms / slots as f64;
    let hit_slots: Vec<usize> = pattern
        .chars()
        .enumerate()
        .filter(|(_, c)| *c == 'x')
        .map(|(i, _)| i)
        .collect();
    let mirrored: Vec<usize> = hit_slots.iter().map(|&s| slots - 1 - s).collect();
    let mut places = Vec::new();
    let mut cycle = 0;
    while (cycle as f64) * cycle_ms < 2000.0 {
        for &s in &mirrored {
            let t = (cycle as f64) * cycle_ms + (s as f64) * slot_ms;
            if t < 2000.0 {
                places.push(round_half_up(t));
            }
        }
        cycle += 1;
    }
    places.sort();
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for p in places {
        push_int(&mut out, p);
        out.push_str("\t1000\n");
    }
    out
}

fn mix() -> String {
    let tresillo = hits_places("x..x..x.", 2.0, 2000.0);
    let bembe = hits_places("x.xx.x.xx.x.", 4.0, 2000.0);
    let mut merged = tresillo;
    merged.extend(bembe);
    merged.sort();
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for p in merged {
        push_int(&mut out, p);
        out.push_str("\t1000\n");
    }
    out
}

fn mute() -> String {
    let cycle_ms = 2.0 * BEAT_MS;
    let pattern = "x..x..x.";
    let slots = pattern.len();
    let slot_ms = cycle_ms / slots as f64;
    let hit_slots: Vec<usize> = pattern
        .chars()
        .enumerate()
        .filter(|(_, c)| *c == 'x')
        .map(|(i, _)| i)
        .collect();
    let mut places = Vec::new();
    let mut cycle = 0;
    while (cycle as f64) * cycle_ms < 2000.0 {
        for &s in &hit_slots {
            let t = (cycle as f64) * cycle_ms + (s as f64) * slot_ms;
            if t >= 2000.0 {
                continue;
            }
            let p = round_half_up(t);
            let window_start = (p / 500) * 500;
            let beat_pos = (p - window_start) / 500 + 1;
            let starts_on_listed_beat = p == window_start && beat_pos == 1;
            if !starts_on_listed_beat {
                places.push(p);
            }
        }
        cycle += 1;
    }
    places.sort();
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for p in places {
        push_int(&mut out, p);
        out.push_str("\t1000\n");
    }
    out
}

fn onset() -> String {
    const ONSETS: &[i64] = &[250, 1700, 3100, 5000, 7600];
    let total_ms = 8000;
    let window = 1000;
    let mut out = String::from("# place_ms\tsrc_ms\n");
    for i in 0..(total_ms / window) {
        let place = i * window;
        let src = ONSETS
            .iter()
            .copied()
            .filter(|&o| o >= place)
            .min()
            .unwrap_or(place);
        push_int(&mut out, place);
        out.push('\t');
        push_int(&mut out, src);
        out.push('\n');
    }
    out
}

fn poly() -> String {
    let total_ms = 1000;
    let mut times = std::collections::BTreeSet::new();
    for &count in &[4i64, 3i64] {
        let step = BEAT_MS / count as f64;
        let mut beat = 0;
        while (beat as f64) * BEAT_MS < total_ms as f64 {
            for j in 0..count {
                let t = (beat as f64) * BEAT_MS + (j as f64) * step;
                if t < total_ms as f64 {
                    times.insert(round_half_up(t));
                }
            }
            beat += 1;
        }
    }
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for p in times {
        push_int(&mut out, p);
        out.push_str("\t1000\n");
    }
    out
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn random() -> String {
    const SEED: u64 = 7;
    const TOTAL_MS: u64 = 8000;
    const GRAINS: usize = 8;
    const WINDOW: i64 = 1000;
    const PROBS: &[(&str, f64)] = &[("0.5", 0.5), ("1", 1.0)];
    let mut out = String::from("# p\tindex\tplace_ms\tsrc_ms\treversed\n");
    for (p_label, p) in PROBS {
        let mut state = SEED;
        let mut src = Vec::new();
        for _ in 0..GRAINS {
            let v = splitmix64(&mut state);
            src.push(v % TOTAL_MS);
        }
        let mut reversed_flags = Vec::new();
        for _ in 0..GRAINS {
            let v = splitmix64(&mut state);
            let u = (v >> 11) as f64 / (1u64 << 53) as f64;
            reversed_flags.push(if u < *p { 1 } else { 0 });
        }
        for i in 0..GRAINS {
            out.push_str(p_label);
            out.push('\t');
            push_int(&mut out, i as i64);
            out.push('\t');
            push_int(&mut out, i as i64 * WINDOW);
            out.push('\t');
            push_int(&mut out, src[i] as i64);
            out.push('\t');
            push_int(&mut out, reversed_flags[i]);
            out.push('\n');
        }
    }
    out
}

fn slice() -> String {
    let window = 1000;
    let len_ms = 250;
    let env_pct = 12;
    let mut out = String::from("# place_ms\tlen_ms\tenv_pct\n");
    for i in 0..(8000 / window) {
        push_int(&mut out, i * window);
        out.push('\t');
        push_int(&mut out, len_ms);
        out.push('\t');
        push_int(&mut out, env_pct);
        out.push('\n');
    }
    out
}

fn snap() -> String {
    let cycle_ms = 2.0 * BEAT_MS;
    let pattern = "x..x..x.";
    let grain_ms = 250.0;
    let slot_ms = cycle_ms / pattern.len() as f64;
    let speed_milli = round_half_up(grain_ms / slot_ms * 1000.0);
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for (s, c) in pattern.chars().enumerate() {
        if c == 'x' {
            push_int(&mut out, round_half_up(s as f64 * slot_ms));
            out.push('\t');
            push_int(&mut out, speed_milli);
            out.push('\n');
        }
    }
    out
}

fn ss() -> String {
    let window = 1000;
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for i in 0..(8000 / window) {
        push_int(&mut out, i * window);
        out.push_str("\t900\n");
    }
    out
}

fn stretch() -> String {
    let slots = 8.0;
    let hits = [0usize, 3, 6];
    let stretch = 0.5;
    let slot_ms = BEAT_MS / slots;
    let mut out = String::from("# place_ms\tspeed_milli\n");
    for &s in &hits {
        let placed = round_half_up(s as f64 * slot_ms);
        push_int(&mut out, round_half_up(placed as f64 / stretch));
        out.push_str("\t1000\n");
    }
    out
}

const ALL: &[(&str, fn() -> String)] = &[
    ("band", band),
    ("euclid", euclid),
    ("fill", fill),
    ("gain", gain),
    ("mirror", mirror),
    ("mix", mix),
    ("mute", mute),
    ("onset", onset),
    ("poly", poly),
    ("random", random),
    ("slice", slice),
    ("snap", snap),
    ("ss", ss),
    ("stretch", stretch),
];

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--out" {
        let dir = Path::new(&args[1]);
        for (name, gen) in ALL {
            let path = dir.join(format!("gk_lang_{name}_golden.tsv"));
            if let Err(e) = fs::write(&path, gen()) {
                eprintln!("UNKNOWN: cannot write {}: {e}", path.display());
                return ExitCode::from(3);
            }
        }
        println!(
            "wrote {} gk_lang_*_golden.tsv files to {}",
            ALL.len(),
            dir.display()
        );
        return ExitCode::SUCCESS;
    }
    if args.is_empty() {
        for (_, gen) in ALL {
            print!("{}", gen());
        }
        return ExitCode::SUCCESS;
    }
    if args.len() == 1 {
        if let Some((_, gen)) = ALL.iter().find(|(name, _)| *name == args[0]) {
            print!("{}", gen());
            return ExitCode::SUCCESS;
        }
    }
    eprintln!("usage: oracle-lang-goldens [NAME | --out DIR]");
    ExitCode::from(2)
}
