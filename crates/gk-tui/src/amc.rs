//! The amc grammar (Python `tui/amc.py`): one string that maps `SessionState` to and from the command line, the
//! same words the CLI and the TUI's command bar read. `parse_amc` is a strict left-to-right scan: a key consumes
//! its value and the scan resumes after it. Partial apply: every token that parses is kept, every token that does
//! not is an error, and `euclid k <= n` is checked once against the line's own k and n.
//!
//! Python behaviour kept on purpose:
//! - an unknown key swallows the value after it (when that value is not a key), so one typo is one error;
//! - `l` takes an absolute ms value or `/N` or `*N` of the value the line (or the state) already holds;
//! - numbers go through Python `float()` and `int(float())`, with the same inclusive ranges as `_num`;
//! - `pr`, `pat` and `acc` are validated by the same readers the CLI and the mixer panel use.

use crate::mixer::parse_stream_spec;
use crate::params::{py_digits, py_repr};
use crate::session::{SessionState, TrackSpec, MODES};
use gk_mix::pattern::{parse_accents, resolve_pattern};
use serde_json::Value;

/// Keys that take exactly one following value token (Python `VALUE_KEYS`).
const VALUE_KEYS: [&str; 21] = [
    "l", "s", "ss", "w", "m", "c", "pr", "ek", "en", "lib", "lk", "sw", "fg", "env", "rv", "src2",
    "seed", "pat", "cyc", "rot", "acc",
];
/// Keys that are bare flags (Python `FLAG_KEYS`).
const FLAG_KEYS: [&str; 4] = ["snap", "nosnap", "fill", "nofill"];

/// The state fields one amc line sets. `None` means the line did not touch the field.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AmcUpdates {
    pub snap: Option<bool>,
    pub fill: Option<bool>,
    pub sample_length_ms: Option<i64>,
    pub speed: Option<f64>,
    pub sample_speed: Option<f64>,
    pub window_divider: Option<i64>,
    pub mode: Option<String>,
    pub tracks: Option<Vec<TrackSpec>>,
    pub streams_spec: Option<String>,
    pub euclid_k: Option<i64>,
    pub euclid_n: Option<i64>,
    pub pattern_spec: Option<String>,
    pub cycle_beats: Option<f64>,
    pub pattern_rot: Option<i64>,
    pub accents_spec: Option<String>,
    pub lib_policy: Option<String>,
    pub lib_clusters: Option<i64>,
    pub swing: Option<f64>,
    pub fill_gain_db: Option<f64>,
    pub env_pct: Option<f64>,
    pub reverse_prob: Option<f64>,
    pub source2_path: Option<String>,
    pub seed: Option<i64>,
}

/// Python `parse_amc(text, base_length)`: `(updates, errors)`. Both come back, so the command bar can apply the
/// good half of a mostly-right line and say which token to fix. `base_length` is the current sample length.
pub fn parse_amc(text: &str, base_length: i64) -> (AmcUpdates, Vec<String>) {
    let mut tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.first() == Some(&"amc") {
        tokens.remove(0);
    }
    let mut u = AmcUpdates::default();
    let mut errors = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let key = tokens[i];
        if FLAG_KEYS.contains(&key) {
            match key {
                "snap" => u.snap = Some(true),
                "nosnap" => u.snap = Some(false),
                "fill" => u.fill = Some(true),
                _ => u.fill = Some(false),
            }
            i += 1;
            continue;
        }
        if !VALUE_KEYS.contains(&key) {
            errors.push(format!(
                "unknown token {} — known: {}",
                py_repr(key),
                all_keys_sorted().join(" ")
            ));
            // Swallow the unknown key's value when the next token is not itself a key: one typo, one error.
            i += if i + 1 < tokens.len() && !is_known(tokens[i + 1]) {
                2
            } else {
                1
            };
            continue;
        }
        if i + 1 >= tokens.len() {
            errors.push(format!("{key}: missing value"));
            break;
        }
        let val = tokens[i + 1];
        i += 2;
        if let Err(e) = apply_key(&mut u, key, val, base_length) {
            errors.push(e);
        }
    }
    // euclid k <= n is a cross-token invariant, checked on the line's own merged view.
    if let (Some(k), Some(n)) = (u.euclid_k, u.euclid_n) {
        if k > n {
            errors.push(format!("euclid: k ({k}) must be <= n ({n})"));
            u.euclid_k = None;
            u.euclid_n = None;
        }
    }
    (u, errors)
}

/// Python `apply_amc(state, text)`: write every valid field onto `state`, return the error list.
pub fn apply_amc(state: &mut SessionState, text: &str) -> Vec<String> {
    let (u, errors) = parse_amc(text, state.sample_length_ms);
    apply_updates(state, &u);
    errors
}

/// Write the fields a parsed line set. Fields the line did not touch are left as they are.
pub fn apply_updates(state: &mut SessionState, u: &AmcUpdates) {
    if let Some(v) = u.snap {
        state.snap = v;
    }
    if let Some(v) = u.fill {
        state.fill = v;
    }
    if let Some(v) = u.sample_length_ms {
        state.sample_length_ms = v;
    }
    if let Some(v) = u.speed {
        state.speed = v;
    }
    if let Some(v) = u.sample_speed {
        state.sample_speed = v;
    }
    if let Some(v) = u.window_divider {
        state.window_divider = v;
    }
    if let Some(v) = &u.mode {
        state.mode = v.clone();
    }
    if let Some(v) = &u.tracks {
        state.tracks = v.clone();
    }
    if let Some(v) = &u.streams_spec {
        state.streams_spec = v.clone();
    }
    if let Some(v) = u.euclid_k {
        state.euclid_k = v;
    }
    if let Some(v) = u.euclid_n {
        state.euclid_n = v;
    }
    if let Some(v) = &u.pattern_spec {
        state.pattern_spec = v.clone();
    }
    if let Some(v) = u.cycle_beats {
        state.cycle_beats = Some(v);
    }
    if let Some(v) = u.pattern_rot {
        state.pattern_rot = v;
    }
    if let Some(v) = &u.accents_spec {
        state.accents_spec = v.clone();
    }
    if let Some(v) = &u.lib_policy {
        state.lib_policy = v.clone();
    }
    if let Some(v) = u.lib_clusters {
        state.lib_clusters = v;
    }
    if let Some(v) = u.swing {
        state.swing = v;
    }
    if let Some(v) = u.fill_gain_db {
        state.fill_gain_db = v;
    }
    if let Some(v) = u.env_pct {
        state.env_pct = v;
    }
    if let Some(v) = u.reverse_prob {
        state.reverse_prob = v;
    }
    if let Some(v) = &u.source2_path {
        state.source2_path = v.clone();
    }
    if let Some(v) = u.seed {
        state.seed = Value::from(v);
    }
}

fn is_known(tok: &str) -> bool {
    VALUE_KEYS.contains(&tok) || FLAG_KEYS.contains(&tok)
}

fn all_keys_sorted() -> Vec<&'static str> {
    let mut keys: Vec<&str> = VALUE_KEYS.iter().chain(FLAG_KEYS.iter()).copied().collect();
    keys.sort_unstable();
    keys
}

/// One value token. `Err` is the message Python would append to `errors` for that key.
fn apply_key(u: &mut AmcUpdates, key: &str, val: &str, base: i64) -> Result<(), String> {
    match key {
        "l" => {
            let cur = u.sample_length_ms.unwrap_or(base);
            u.sample_length_ms = Some(resolve_length(val, cur)?);
        }
        "s" => u.speed = Some(num_f(val, "s", 0.1, 10.0)?),
        "ss" => u.sample_speed = Some(num_f(val, "ss", 0.1, 10.0)?),
        "w" => u.window_divider = Some(num_i(val, "w", 1, 10)?),
        "m" => {
            if !MODES.contains(&val) {
                return Err(format!(
                    "m: {} not one of {}",
                    py_repr(val),
                    MODES.join(", ")
                ));
            }
            u.mode = Some(val.to_string());
        }
        "c" => u.tracks = Some(parse_bands(val)?),
        "pr" => {
            parse_stream_spec(val).map_err(|e| format!("pr: {e}"))?;
            u.streams_spec = Some(val.to_string());
        }
        "ek" => u.euclid_k = Some(num_i(val, "ek", 1, 64)?),
        "en" => u.euclid_n = Some(num_i(val, "en", 1, 64)?),
        "pat" => {
            // Resolve only to validate. Never fall back to the euclidean default: a pattern that did not
            // arrive must not render a plausible groove in silence.
            resolve_pattern(val, None, 0, None).map_err(|e| format!("pat: {e}"))?;
            u.pattern_spec = Some(val.to_string());
        }
        "cyc" => u.cycle_beats = Some(num_f(val, "cyc", 0.01, 64.0)?),
        "rot" => u.pattern_rot = Some(num_i(val, "rot", -256, 256)?),
        "acc" => {
            parse_accents(val).map_err(|e| format!("acc: {e}"))?;
            u.accents_spec = Some(val.to_string());
        }
        "lib" => {
            if !(val.starts_with("sim") || val.starts_with("con")) {
                return Err(format!(
                    "lib: {} — expected sim(ilarity) or con(trast)",
                    py_repr(val)
                ));
            }
            u.lib_policy = Some(if val.starts_with("con") {
                "contrast".to_string()
            } else {
                "similarity".to_string()
            });
        }
        "lk" => u.lib_clusters = Some(num_i(val, "lk", 1, 64)?),
        "sw" => u.swing = Some(num_f(val, "sw", 0.0, 100.0)?),
        "fg" => u.fill_gain_db = Some(num_f(val, "fg", -60.0, 0.0)?),
        "env" => u.env_pct = Some(num_f(val, "env", 0.0, 50.0)?),
        "rv" => u.reverse_prob = Some(num_f(val, "rv", 0.0, 1.0)?),
        "src2" => u.source2_path = Some(val.to_string()),
        "seed" => u.seed = Some(num_i(val, "seed", -(1 << 31), 1 << 31)?),
        _ => {}
    }
    Ok(())
}

/// Python `_resolve_length`: `l` takes an absolute ms value or a `/N` or `*N` transform of `base`, at least 1 ms.
pub fn resolve_length(val: &str, base: i64) -> Result<i64, String> {
    let not_a_number = || format!("l: not a number or /N, *N ({})", py_repr(val));
    let base = base as f64;
    let ms = if let Some(rest) = val.strip_prefix('/') {
        let d = py_float(rest).ok_or_else(not_a_number)?;
        if d == 0.0 {
            return Err("l: cannot divide by 0".to_string());
        }
        base / d
    } else if let Some(rest) = val.strip_prefix('*') {
        let m = py_float(rest).ok_or_else(not_a_number)?;
        base * m
    } else {
        py_float(val).ok_or_else(not_a_number)?
    };
    // Python: `int(round(nan))` raises ValueError, which the command bar reports as not a number.
    clamp_ms(ms).ok_or_else(not_a_number)
}

fn clamp_ms(v: f64) -> Option<i64> {
    // Python `max(1, int(round(v)))`: round half to even, then the 1 ms floor. NaN and inf have no
    // int: Python raises ValueError for NaN and OverflowError for inf; both are refused here as not
    // a number (owner decision pending on the message wording for inf, see docs/parity-matrix.md row 78).
    let r = v.round_ties_even();
    if !r.is_finite() {
        return None;
    }
    Some((r as i64).max(1))
}

/// Python `_num(cast, val, key, lo, hi)` for a float: `float(val)` in range.
fn num_f(val: &str, key: &str, lo: f64, hi: f64) -> Result<f64, String> {
    let v = py_float(val).ok_or_else(|| format!("{key}: not a number ({})", py_repr(val)))?;
    if !(lo <= v && v <= hi) {
        return Err(format!(
            "{key}: {} out of range {}-{}",
            py_float_repr(v),
            py_float_repr(lo),
            py_float_repr(hi)
        ));
    }
    Ok(v)
}

/// Python `_num(int, val, key, lo, hi)`: `int(float(val))` in range. The value truncates toward zero.
fn num_i(val: &str, key: &str, lo: i64, hi: i64) -> Result<i64, String> {
    let f = py_float(val).ok_or_else(|| format!("{key}: not a number ({})", py_repr(val)))?;
    let t = f.trunc();
    if !(lo as f64 <= t && t <= hi as f64) {
        return Err(format!("{key}: {t} out of range {lo}-{hi}"));
    }
    Ok(t as i64)
}

/// Python `float(s)` for the text the grammar sends: surrounding space and digit underscores are allowed.
fn py_float(s: &str) -> Option<f64> {
    py_digits(s.trim()).parse::<f64>().ok()
}

/// Python's float repr for the range messages: `5.0`, not `5`.
fn py_float_repr(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e16 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

/// Python `parse_bands(spec)` for `c`: `low,high` pairs separated by `;`, each optionally `2:` for Source B.
/// The word `raw` (alone, or empty) is one pass-through band.
pub fn parse_bands(spec: &str) -> Result<Vec<TrackSpec>, String> {
    let spec = spec.trim();
    if spec.is_empty() || spec == "raw" {
        return Ok(vec![TrackSpec {
            low: 0,
            high: 15000,
            source2: false,
            bypass: true,
        }]);
    }
    let mut tracks = Vec::new();
    for seg in spec.split(';') {
        let mut seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let mut src2 = false;
        if let Some(rest) = seg.strip_prefix("2:") {
            src2 = true;
            seg = rest;
        }
        let Some((low_s, high_s)) = seg.split_once(',') else {
            return Err(format!("c: band {} needs low,high", py_repr(seg)));
        };
        let (low, high) = match (
            py_digits(low_s.trim()).parse::<i64>(),
            py_digits(high_s.trim()).parse::<i64>(),
        ) {
            (Ok(l), Ok(h)) => (l, h),
            _ => return Err(format!("c: band {} needs whole-number Hz", py_repr(seg))),
        };
        if !(0 <= low && low < high) {
            return Err(format!("c: band {low}-{high} needs 0 <= low < high"));
        }
        tracks.push(TrackSpec {
            low,
            high,
            source2: src2,
            bypass: false,
        });
    }
    if tracks.is_empty() {
        return Err("c: no bands parsed".to_string());
    }
    Ok(tracks)
}

/// Python `format_bands`: the inverse of `parse_bands`.
pub fn format_bands(tracks: &[TrackSpec]) -> String {
    if tracks.is_empty() || tracks.iter().all(|t| t.bypass) {
        return "raw".to_string();
    }
    tracks
        .iter()
        .filter(|t| !t.bypass)
        .map(|t| format!("{}{},{}", if t.source2 { "2:" } else { "" }, t.low, t.high))
        .collect::<Vec<_>>()
        .join(";")
}

/// Python `%g` (the `:g` format spec): six significant digits, trailing zeros dropped.
fn fmt_g(v: f64) -> String {
    if !v.is_finite() {
        return format!("{v}");
    }
    if v == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{:.5e}", v);
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        let mant = strip_zeros(mant);
        return format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let decimals = (5 - exp).max(0) as usize;
    strip_zeros(&format!("{:.*}", decimals, v))
}

fn strip_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// Python `format_amc(state, full)`: the amc line that reproduces the state. `full` prints every knob.
pub fn format_amc(state: &SessionState, full: bool) -> String {
    let mut p: Vec<String> = vec![
        format!("m {}", state.mode),
        format!("l {}", state.sample_length_ms),
        format!("w {}", state.window_divider),
    ];
    if full || state.speed != 1.0 {
        p.push(format!("s {}", fmt_g(state.speed)));
    }
    if full || state.sample_speed != 1.0 {
        p.push(format!("ss {}", fmt_g(state.sample_speed)));
    }
    let bands = format_bands(&state.tracks);
    if full || bands != "raw" {
        p.push(format!("c {bands}"));
    }
    let pattern_spec = state.pattern_spec.trim();
    if full || state.mode == "q" {
        // A `pat` replaces the euclidean generator, so ek/en beside it would name a generator that did not render.
        if pattern_spec.is_empty() {
            p.push(format!("ek {}", state.euclid_k));
            p.push(format!("en {}", state.euclid_n));
        }
        if !state.fill {
            p.push("nofill".to_string());
        }
        if full || state.fill_gain_db != -6.0 {
            p.push(format!("fg {}", fmt_g(state.fill_gain_db)));
        }
    }
    // pat/cyc/rot/acc print whenever set, outside the mode gate, so a pattern survives a mode switch.
    if !pattern_spec.is_empty() {
        p.push(format!("pat {pattern_spec}"));
    }
    if let Some(c) = state.cycle_beats {
        p.push(format!("cyc {}", fmt_g(c)));
    }
    if state.pattern_rot != 0 {
        p.push(format!("rot {}", state.pattern_rot));
    }
    if !state.accents_spec.trim().is_empty() {
        p.push(format!("acc {}", state.accents_spec.trim()));
    }
    if (full || state.mode == "poly") && !state.streams_spec.is_empty() {
        p.push(format!("pr {}", state.streams_spec));
    }
    if full || state.mode == "lib" {
        p.push(format!(
            "lib {}",
            if state.lib_policy == "contrast" {
                "con"
            } else {
                "sim"
            }
        ));
        p.push(format!("lk {}", state.lib_clusters));
    }
    if state.snap {
        p.push("snap".to_string());
    }
    if full || state.swing != 0.0 {
        p.push(format!("sw {}", fmt_g(state.swing)));
    }
    if full || state.env_pct != 8.0 {
        p.push(format!("env {}", fmt_g(state.env_pct)));
    }
    if full || state.reverse_prob != 0.0 {
        p.push(format!("rv {}", fmt_g(state.reverse_prob)));
    }
    if !state.source2_path.is_empty() {
        p.push(format!("src2 {}", state.source2_path));
    }
    if let Some(seed) = state.amc_seed() {
        p.push(format!("seed {seed}"));
    }
    format!("amc {}", p.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> SessionState {
        SessionState::default()
    }

    #[test]
    fn valid_line_sets_every_field_it_names() {
        let mut s = state();
        let errs = apply_amc(
            &mut s,
            "amc m q l 250 s 2 ss 0.5 w 4 c 0,250;900,7000 ek 3 en 8 snap sw 66 env 12 rv 0.25 fg -9 lk 5 seed 42 src2 /x.wav",
        );
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(s.mode, "q");
        assert_eq!(s.sample_length_ms, 250);
        assert_eq!(s.speed, 2.0);
        assert_eq!(s.sample_speed, 0.5);
        assert_eq!(s.window_divider, 4);
        assert_eq!(s.tracks.len(), 2);
        assert_eq!((s.euclid_k, s.euclid_n), (3, 8));
        assert!(s.snap);
        assert_eq!(s.swing, 66.0);
        assert_eq!(s.env_pct, 12.0);
        assert_eq!(s.reverse_prob, 0.25);
        assert_eq!(s.fill_gain_db, -9.0);
        assert_eq!(s.lib_clusters, 5);
        assert_eq!(s.amc_seed(), Some(42));
        assert_eq!(s.source2_path, "/x.wav");
    }

    #[test]
    fn length_resolves_against_the_line_then_the_state() {
        assert_eq!(resolve_length("/2", 500).unwrap(), 250);
        assert_eq!(resolve_length("*3", 500).unwrap(), 1500);
        assert_eq!(resolve_length("1", 500).unwrap(), 1);
        assert_eq!(resolve_length("0.2", 500).unwrap(), 1, "at least 1 ms");
        // `round` is half to even: 5/2 is 2, 7/2 is 4.
        assert_eq!(resolve_length("/2", 5).unwrap(), 2);
        assert_eq!(resolve_length("/2", 7).unwrap(), 4);
        // Within one line the second `l` works on the first `l`'s result.
        let (u, e) = parse_amc("l 800 l /2", 100);
        assert!(e.is_empty());
        assert_eq!(u.sample_length_ms, Some(400));
        assert_eq!(
            resolve_length("/0", 5).unwrap_err(),
            "l: cannot divide by 0"
        );
        assert_eq!(
            resolve_length("x", 5).unwrap_err(),
            "l: not a number or /N, *N ('x')"
        );
        // Python: float('nan') parses, then int(round(nan)) raises ValueError, reported as not a number.
        assert_eq!(
            resolve_length("nan", 5).unwrap_err(),
            "l: not a number or /N, *N ('nan')"
        );
        assert_eq!(
            resolve_length("*nan", 5).unwrap_err(),
            "l: not a number or /N, *N ('*nan')"
        );
        // Python: int(round(inf)) raises OverflowError, which parse_amc does not catch. Rust refuses inf.
        assert_eq!(
            resolve_length("inf", 5).unwrap_err(),
            "l: not a number or /N, *N ('inf')"
        );
        assert_eq!(
            resolve_length("*inf", 5).unwrap_err(),
            "l: not a number or /N, *N ('*inf')"
        );
        assert_eq!(resolve_length("/inf", 5).unwrap(), 1);
    }

    #[test]
    fn range_errors_use_python_wording_and_keep_the_rest() {
        let mut s = state();
        s.speed = 1.0;
        let errs = apply_amc(&mut s, "s 20 w 4 rv 2");
        assert_eq!(s.speed, 1.0, "an out-of-range value is not written");
        assert_eq!(s.window_divider, 4, "the good half is kept");
        assert_eq!(
            errs,
            vec![
                "s: 20.0 out of range 0.1-10.0".to_string(),
                "rv: 2.0 out of range 0.0-1.0".to_string(),
            ]
        );
        assert_eq!(parse_amc("w 11", 0).1, vec!["w: 11 out of range 1-10"]);
        assert_eq!(
            parse_amc("w 2.9", 0).0.window_divider,
            Some(2),
            "int(float()) truncates"
        );
        assert_eq!(parse_amc("fg x", 0).1, vec!["fg: not a number ('x')"]);
    }

    #[test]
    fn one_unknown_key_is_one_error_and_its_value_is_swallowed() {
        let (u, errs) = parse_amc("zzz 1 w 3", 0);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("unknown token 'zzz' — known: "));
        assert_eq!(u.window_divider, Some(3));
    }

    #[test]
    fn missing_value_is_reported_and_the_scan_stops() {
        let (u, errs) = parse_amc("w 3 s", 0);
        assert_eq!(errs, vec!["s: missing value"]);
        assert_eq!(u.window_divider, Some(3));
    }

    #[test]
    fn mode_lib_and_policy_follow_the_python_rules() {
        assert_eq!(parse_amc("m poly", 0).0.mode.as_deref(), Some("poly"));
        assert_eq!(
            parse_amc("m xx", 0).1,
            vec!["m: 'xx' not one of rw, q, poly, lib"]
        );
        assert_eq!(
            parse_amc("lib con", 0).0.lib_policy.as_deref(),
            Some("contrast")
        );
        assert_eq!(
            parse_amc("lib sim", 0).0.lib_policy.as_deref(),
            Some("similarity")
        );
        assert_eq!(
            parse_amc("lib x", 0).1,
            vec!["lib: 'x' — expected sim(ilarity) or con(trast)"]
        );
    }

    #[test]
    fn bands_follow_parse_bands_and_format_back() {
        let t = parse_bands("raw").unwrap();
        assert!(t[0].bypass);
        assert_eq!(format_bands(&t), "raw");
        let t = parse_bands("2:0,250; 900,7000").unwrap();
        assert!(t[0].source2 && !t[1].source2);
        assert_eq!(format_bands(&t), "2:0,250;900,7000");
        assert_eq!(
            parse_bands("5-9").unwrap_err(),
            "c: band '5-9' needs low,high"
        );
        assert_eq!(
            parse_bands("9,5").unwrap_err(),
            "c: band 9-5 needs 0 <= low < high"
        );
        assert_eq!(parse_bands(" ; ").unwrap_err(), "c: no bands parsed");
    }

    #[test]
    fn euclid_k_above_n_drops_both_from_the_line() {
        let mut s = state();
        s.euclid_k = 3;
        s.euclid_n = 8;
        let errs = apply_amc(&mut s, "ek 9 en 4");
        assert_eq!(errs, vec!["euclid: k (9) must be <= n (4)"]);
        assert_eq!((s.euclid_k, s.euclid_n), (3, 8));
        // Equal k and n is legal.
        assert!(apply_amc(&mut state(), "ek 3 en 3").is_empty());
    }

    #[test]
    fn pattern_and_accent_are_validated_not_guessed() {
        let mut s = state();
        let errs = apply_amc(&mut s, "pat no-such-pattern-xyz");
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("pat: "));
        assert_eq!(
            s.pattern_spec, "",
            "an unknown pattern never reaches the state"
        );
    }

    #[test]
    fn format_then_parse_round_trips_the_line() {
        let mut s = state();
        apply_amc(
            &mut s,
            "m poly l 300 w 2 c 0,250;900,7000 sw 66 snap env 12",
        );
        let line = format_amc(&s, false);
        let mut back = state();
        let errs = apply_amc(&mut back, &line);
        assert!(errs.is_empty(), "{errs:?} from {line}");
        assert_eq!(format_amc(&back, false), line);
        assert!(line.starts_with("amc m poly l 300 w 2 "), "{line}");
    }

    #[test]
    fn format_full_prints_every_knob() {
        let s = state();
        let full = format_amc(&s, true);
        assert!(full.contains(" lib sim lk 6"), "{full}");
        assert!(full.contains(" sw 0 "), "{full}");
        assert!(
            format_amc(&s, false).starts_with("amc m rw l 0 w 2"),
            "{}",
            format_amc(&s, false)
        );
    }

    #[test]
    fn g_format_matches_python() {
        assert_eq!(fmt_g(2.0), "2");
        assert_eq!(fmt_g(0.5), "0.5");
        assert_eq!(fmt_g(-6.0), "-6");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(0.00001), "1e-05");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(66.0), "66");
    }
}
