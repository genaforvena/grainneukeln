//! `--dump-grains PATH` writes one line per grain: `window start_ms length_ms` for `m rw`, and
//! `place_ms source_ms reversed` for `m q`, `m poly` and `m lib`. The library reverse draw (`rv`) happens
//! inside the renderer, and the log must record the real draw instead of marking every cut forward.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Render one amc line with `--dump-grains` and return the log lines.
fn grain_log(line: &[&str], tag: &str) -> Vec<String> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    // Each call gets its own directory: the tests in this file run in parallel in one process, so the pid
    // alone collides (two calls with the same tag removed each other's dir mid-render).
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "gk-grain-log-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp output dir");
    let log = dir.join("log.txt");
    let out = Command::new(cli)
        .arg("--seed")
        .arg("7")
        .arg(&src)
        .arg(&dir)
        .arg("amc")
        .args(line)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert!(
        out.status.success(),
        "amc {line:?} must run: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&log).expect("the grain log is written");
    let _ = std::fs::remove_dir_all(&dir);
    text.lines().map(str::to_owned).collect()
}

fn columns(lines: &[String], n: usize) -> Vec<Vec<&str>> {
    lines
        .iter()
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f.len(), n, "line {l:?} has {n} columns");
            f
        })
        .collect()
}

#[test]
fn rw_logs_window_start_and_length() {
    let lines = grain_log(&["m", "rw"], "rw");
    let rows = columns(&lines, 3);
    // `window start_ms length_ms`: a window, a start inside the source and the grain length.
    assert!(rows
        .iter()
        .all(|r| r[2].parse::<u32>().is_ok_and(|len| len > 0)));
}

#[test]
fn q_poly_and_lib_log_place_source_and_reverse() {
    for (tag, line) in [
        ("q", &["m", "q", "ek", "3", "en", "8"][..]),
        ("poly", &["m", "poly"][..]),
        ("lib", &["m", "lib"][..]),
        ("q-pat", &["m", "q", "pat", "clave32", "rot", "2"][..]),
    ] {
        let lines = grain_log(line, tag);
        let rows = columns(&lines, 3);
        assert!(!rows.is_empty(), "{tag}: the log has grains");
        for r in &rows {
            r[0].parse::<i64>()
                .unwrap_or_else(|_| panic!("{tag}: place_ms {:?}", r[0]));
            r[1].parse::<i64>()
                .unwrap_or_else(|_| panic!("{tag}: source_ms {:?}", r[1]));
            assert!(matches!(r[2], "0" | "1"), "{tag}: reversed flag {:?}", r[2]);
        }
        // The places are the output slots in order, so the log is sortable by its first column.
        let places: Vec<i64> = rows.iter().map(|r| r[0].parse().unwrap()).collect();
        let sorted: Vec<i64> = {
            let mut p = places.clone();
            p.sort_unstable();
            p
        };
        assert_eq!(places, sorted, "{tag}: the log is sorted by place_ms");
    }
}

/// The reverse stream of `m lib rv` is salted from the seed, so a fixed seed gives a fixed draw: some cuts
/// reversed (not all forward, the old bug) but not all of them.
#[test]
fn lib_rv_logs_the_real_reverse_draw() {
    let reversed = |line: &[&str], tag: &str| -> usize {
        let lines = grain_log(line, tag);
        columns(&lines, 3).iter().filter(|r| r[2] == "1").count()
    };
    let total = grain_log(&["m", "lib", "rv", "0.5"], "lib-rv-7").len();
    let r7 = reversed(&["m", "lib", "rv", "0.5"], "lib-rv-7");
    assert!(
        r7 > 0,
        "rv 0.5 must reverse some cuts, not mark them all forward"
    );
    assert!(
        r7 < total,
        "rv 0.5 must not reverse every cut ({r7}/{total})"
    );
    // rv 0 draws nothing: every cut is forward.
    assert_eq!(reversed(&["m", "lib", "rv", "0"], "lib-rv-0"), 0);
}

/// Parity row 110's bound (`tests/reference/make_lib_rv_stats_reference.py`, oracle 2026-12-08, Python side):
/// `m lib lk 6 env 0 lib sim rv 0.5` reverses about half the grains, `rv 0` reverses none, and reversal never
/// moves a grain on the grid. The draw is deterministic per seed, so each seed is one binomial sample; over
/// 20 seeds (2000 grains) a biased draw or a moved grid shows up far more reliably than in one seed's 100.
#[test]
fn lib_rv_rate_and_grid_hold_over_seeds() {
    // The helper above always passes `--seed 7`; this test needs one render per seed, so it drives the CLI.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let render = |seed: &str, rv: &str, tag: &str| -> Vec<(String, String, String)> {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "gk-lib-rv-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp output dir");
        let log = dir.join("log.txt");
        let out = Command::new(cli)
            .arg("--seed")
            .arg(seed)
            .arg(&src)
            .arg(&dir)
            .arg("amc")
            .args([
                "l", "120", "m", "lib", "lk", "6", "env", "0", "lib", "sim", "rv", rv,
            ])
            .arg("--dump-grains")
            .arg(&log)
            .output()
            .expect("the CLI runs");
        assert!(
            out.status.success(),
            "seed {seed} rv {rv} must run: {:?}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&log).expect("the grain log is written");
        let _ = std::fs::remove_dir_all(&dir);
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        columns(&lines, 3)
            .into_iter()
            .map(|r| (r[0].to_owned(), r[1].to_owned(), r[2].to_owned()))
            .collect()
    };
    // Each seed is one binomial(100, 0.5) sample: the 40-60% band is 2 SE, so a single seed outside it is
    // ordinary (exact p >= 1/20 per seed even for a fair draw) and the test never fails on one seed.
    // Seed 1 reverses 62 and seed 12 reverses 39 of 100.
    let (mut reversed_total, mut grains_total) = (0usize, 0usize);
    for seed in (0..20).map(|s| s.to_string()) {
        let half = render(&seed, "0.5", &format!("{seed}-half"));
        let none = render(&seed, "0", &format!("{seed}-none"));
        let n = half.len();
        assert!(n >= 20, "seed {seed}: {n} grains is too few for a rate");
        reversed_total += half.iter().filter(|r| r.2 == "1").count();
        grains_total += n;
        assert_eq!(
            none.iter().filter(|r| r.2 == "1").count(),
            0,
            "seed {seed}: rv 0 must reverse none"
        );
        let grid = |rows: &[(String, String, String)]| -> Vec<(String, String)> {
            rows.iter().map(|r| (r.0.clone(), r.1.clone())).collect()
        };
        assert_eq!(
            grid(&half),
            grid(&none),
            "seed {seed}: reversal moved a grain on the grid"
        );
    }
    // Pooled over 20 seeds (N = 2000): SE = 0.0112 at p = 0.5, so the 4-SE band is 0.455-0.545. The pinned
    // draw is 1034/2000 = 0.517 (z = 1.5, exact two-sided p = 0.13), and 0.25/0.75 pool to 503/2000 and
    // 1509/2000 (z 0.15 and 0.46): the gate is fair at all three probabilities.
    let rate = reversed_total as f64 / grains_total as f64;
    let bound = 4.0 * (0.25 / grains_total as f64).sqrt();
    assert!(
        (rate - 0.5).abs() <= bound,
        "rv 0.5 over 20 seeds reversed {reversed_total}/{grains_total} ({rate:.3}), bound +-{bound:.3}"
    );
}
