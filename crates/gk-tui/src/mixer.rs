//! The mixer panel's model (Python `tui/widgets/mode_panel.py`): the mixer choice (rw, q, poly, lib), the euclid,
//! library, swing, fill and pattern knobs, and the validation of each on Apply. Pure: no widgets, so a headless test
//! can drive it. Same contract as `params.rs`: every field that validates is written, every field that does not is
//! kept and its reason reported.
//!
//! Python behaviour kept on purpose:
//! - A blank pattern, cycle or rotate is the legitimate "unset", not an error; a NON-blank spec that cannot be read
//!   is an error and never reaches the state, so a rejected `pat` cannot silently leave the euclid grid in place.
//! - `k` must be at most `n`; when it is not, both are refused together.
//! - The poly stream spec must parse; the check here is `parse_stream_spec`'s grammar, validation only.
//!   Known gap: the CLI's `amc pr` parser is not ported yet, so the TUI checks the spec with this copy.

use gk_mix::pattern::{parse_accents, resolve_pattern};

use crate::params::{float_field, int_field, py_g, py_repr};

/// The mixers the TUI accepts (`MODES` in `tui/state.py`).
pub const MODES: [&str; 4] = ["rw", "q", "poly", "lib"];
/// The library policies (`LIB_POLICIES` in `tui/state.py`).
pub const LIB_POLICIES: [&str; 2] = ["similarity", "contrast"];

/// The mixer knobs the session holds (Python `SessionState` fields behind the mixer panel).
#[derive(Debug, Clone, PartialEq)]
pub struct MixerValues {
    pub mode: String,
    pub lib_policy: String,
    pub euclid_k: i64,
    pub euclid_n: i64,
    pub lib_clusters: i64,
    pub swing: f64,
    pub fill_gain_db: f64,
    pub streams_spec: String,
    pub pattern_spec: String,
    pub accents_spec: String,
    /// `None` is "the pattern's own default".
    pub cycle_beats: Option<f64>,
    pub pattern_rot: i64,
    pub snap: bool,
    pub fill: bool,
}

/// The raw panel values as the operator left them. Checkboxes are already booleans.
pub struct MixerFields<'a> {
    pub mode: &'a str,
    pub lib_policy: &'a str,
    pub euclid_k: &'a str,
    pub euclid_n: &'a str,
    pub lib_clusters: &'a str,
    pub swing: &'a str,
    pub fill_gain_db: &'a str,
    pub streams_spec: &'a str,
    pub pattern_spec: &'a str,
    pub accents_spec: &'a str,
    pub cycle_beats: &'a str,
    pub pattern_rot: &'a str,
    pub snap: bool,
    pub fill: bool,
}

/// Python `apply_to_state()` of the mode panel: validate every field, write the ones that pass, return the reasons
/// for the rest. An empty list means the whole panel applied.
pub fn apply(state: &mut MixerValues, f: &MixerFields) -> Vec<String> {
    let mut errors = Vec::new();

    let mode = if MODES.contains(&f.mode) {
        Some(f.mode.to_string())
    } else {
        errors.push(format!(
            "Mode: {} not one of {}",
            py_repr(f.mode),
            MODES.join(", ")
        ));
        None
    };

    let mut ek = int_field(f.euclid_k.trim(), 1, 64, "Euclid k", &mut errors);
    let mut en = int_field(f.euclid_n.trim(), 1, 64, "Euclid n", &mut errors);
    if let (Some(k), Some(n)) = (ek, en) {
        if k > n {
            errors.push(format!("Euclid: k ({k}) must be <= n ({n})"));
            ek = None;
            en = None;
        }
    }

    let lib_clusters = int_field(f.lib_clusters.trim(), 1, 64, "Lib clusters", &mut errors);
    let swing = float_field(f.swing.trim(), 0.0, 100.0, "Swing %", &mut errors);
    let fill_gain = float_field(
        f.fill_gain_db.trim(),
        -60.0,
        0.0,
        "Fill gain dB",
        &mut errors,
    );

    let lib_policy = if LIB_POLICIES.contains(&f.lib_policy) {
        Some(f.lib_policy.to_string())
    } else {
        errors.push(format!(
            "Lib policy: {} not one of {}",
            py_repr(f.lib_policy),
            LIB_POLICIES.join(", ")
        ));
        None
    };

    let streams_raw = f.streams_spec.trim();
    let streams = if streams_raw.is_empty() {
        Some(String::new())
    } else {
        match parse_stream_spec(streams_raw) {
            Ok(()) => Some(streams_raw.to_string()),
            Err(e) => {
                errors.push(format!(
                    "Poly streams: cannot parse {} ({e})",
                    py_repr(streams_raw)
                ));
                None
            }
        }
    };

    // Blank is "unset" for all four pattern knobs. A non-blank spec that cannot be read is an error.
    let pattern_spec = f.pattern_spec.trim();
    let accents_spec = f.accents_spec.trim();
    let cyc_raw = f.cycle_beats.trim();
    let (cycle_beats, cyc_ok) = if cyc_raw.is_empty() {
        (None, true)
    } else {
        let v = float_field(cyc_raw, 0.01, 64.0, "Cycle beats", &mut errors);
        (v, v.is_some())
    };
    let rot_raw = f.pattern_rot.trim();
    let (pattern_rot, rot_ok) = if rot_raw.is_empty() {
        (0, true)
    } else {
        match int_field(rot_raw, -256, 256, "Rotate", &mut errors) {
            Some(v) => (v, true),
            None => (0, false),
        }
    };
    let mut pattern_ok = true;
    if !pattern_spec.is_empty() {
        let acc = (!accents_spec.is_empty()).then_some(accents_spec);
        let cyc = if cyc_ok { cycle_beats } else { None };
        let rot = if rot_ok { pattern_rot } else { 0 };
        if let Err(e) = resolve_pattern(pattern_spec, cyc, rot, acc) {
            errors.push(format!("Pattern: {e}"));
            pattern_ok = false;
        }
    } else if !accents_spec.is_empty() {
        if let Err(e) = parse_accents(accents_spec) {
            errors.push(format!("Pattern: {e}"));
            pattern_ok = false;
        }
    }

    if let Some(v) = mode {
        state.mode = v;
    }
    if let Some(v) = ek {
        state.euclid_k = v;
    }
    if let Some(v) = en {
        state.euclid_n = v;
    }
    if let Some(v) = lib_clusters {
        state.lib_clusters = v;
    }
    if let Some(v) = swing {
        state.swing = v;
    }
    if let Some(v) = fill_gain {
        state.fill_gain_db = v;
    }
    if let Some(v) = lib_policy {
        state.lib_policy = v;
    }
    if let Some(v) = streams {
        state.streams_spec = v;
    }
    if pattern_ok {
        state.pattern_spec = pattern_spec.to_string();
        state.accents_spec = accents_spec.to_string();
    }
    if cyc_ok {
        state.cycle_beats = cycle_beats;
    }
    if rot_ok {
        state.pattern_rot = pattern_rot;
    }
    state.snap = f.snap;
    state.fill = f.fill;
    errors
}

/// Python `refresh_from_state` of the mode panel: the text each input shows for the values held. Floats use
/// `f"{x:g}"`, and a cycle that is unset shows blank, not a number the state does not hold.
pub fn text_from_values(v: &MixerValues) -> [String; 10] {
    [
        v.euclid_k.to_string(),
        v.euclid_n.to_string(),
        v.lib_clusters.to_string(),
        py_g(v.swing),
        py_g(v.fill_gain_db),
        v.streams_spec.clone(),
        v.pattern_spec.clone(),
        v.cycle_beats.map(py_g).unwrap_or_default(),
        v.pattern_rot.to_string(),
        v.accents_spec.clone(),
    ]
}

/// Validate the poly `pr` spec: segments split by `;`, each `ratio[@length][:low-high]` (Python
/// `parse_stream_spec`). Returns the reason Python's exception would give, for the panel to show.
pub(crate) fn parse_stream_spec(spec: &str) -> Result<(), String> {
    for seg in spec.split(';') {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let (head, band) = match seg.split_once(':') {
            Some((h, b)) => (h, Some(b)),
            None => (seg, None),
        };
        let ratio = match head.split_once('@') {
            Some((r, l)) => {
                parse_float_text(l)?;
                r
            }
            None => head,
        };
        parse_int_text(ratio)?;
        if let Some(band) = band {
            let parts: Vec<&str> = band.split('-').collect();
            if parts.len() != 2 {
                return Err(if parts.len() < 2 {
                    format!(
                        "not enough values to unpack (expected 2, got {})",
                        parts.len()
                    )
                } else {
                    "too many values to unpack (expected 2)".to_string()
                });
            }
            parse_int_text(parts[0])?;
            parse_int_text(parts[1])?;
        }
    }
    Ok(())
}

fn parse_int_text(s: &str) -> Result<i64, String> {
    crate::params::py_digits(s.trim())
        .parse::<i64>()
        .map_err(|_| {
            format!(
                "invalid literal for int() with base 10: {}",
                py_repr(s.trim())
            )
        })
}

fn parse_float_text(s: &str) -> Result<f64, String> {
    crate::params::py_digits(s.trim())
        .parse::<f64>()
        .map_err(|_| format!("could not convert string to float: {}", py_repr(s.trim())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> MixerValues {
        MixerValues {
            mode: "rw".into(),
            lib_policy: "similarity".into(),
            euclid_k: 3,
            euclid_n: 8,
            lib_clusters: 6,
            swing: 0.0,
            fill_gain_db: -12.0,
            streams_spec: String::new(),
            pattern_spec: String::new(),
            accents_spec: String::new(),
            cycle_beats: None,
            pattern_rot: 0,
            snap: false,
            fill: true,
        }
    }

    fn fields() -> MixerFields<'static> {
        MixerFields {
            mode: "rw",
            lib_policy: "similarity",
            euclid_k: "3",
            euclid_n: "8",
            lib_clusters: "6",
            swing: "0",
            fill_gain_db: "-12",
            streams_spec: "",
            pattern_spec: "",
            accents_spec: "",
            cycle_beats: "",
            pattern_rot: "",
            snap: false,
            fill: true,
        }
    }

    #[test]
    fn a_good_panel_writes_every_mixer_field() {
        // Python test_valid_values_write_back.
        let mut s = state();
        let f = MixerFields {
            mode: "q",
            euclid_k: "5",
            euclid_n: "13",
            swing: "66",
            fill_gain_db: "-3",
            lib_policy: "contrast",
            lib_clusters: "8",
            streams_spec: "4:1-2000;3:6000-15000",
            snap: true,
            fill: false,
            ..fields()
        };
        assert!(apply(&mut s, &f).is_empty());
        assert_eq!(s.mode, "q");
        assert_eq!((s.euclid_k, s.euclid_n), (5, 13));
        assert_eq!(s.swing, 66.0);
        assert_eq!(s.fill_gain_db, -3.0);
        assert_eq!(s.lib_policy, "contrast");
        assert_eq!(s.lib_clusters, 8);
        assert_eq!(s.streams_spec, "4:1-2000;3:6000-15000");
        assert!(s.snap);
        assert!(!s.fill);
    }

    #[test]
    fn k_above_n_refuses_both_and_keeps_the_old_pair() {
        // Python test_euclid_k_gt_n_reported_not_written.
        let mut s = state();
        let f = MixerFields {
            euclid_k: "9",
            euclid_n: "8",
            ..fields()
        };
        assert_eq!(
            apply(&mut s, &f),
            vec!["Euclid: k (9) must be <= n (8)".to_string()]
        );
        assert_eq!((s.euclid_k, s.euclid_n), (3, 8));
    }

    #[test]
    fn a_bad_stream_spec_is_refused_and_not_written() {
        // Python test_bad_streams_spec_reported_not_written.
        let mut s = state();
        let f = MixerFields {
            streams_spec: "notaratio:bad",
            ..fields()
        };
        let errs = apply(&mut s, &f);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].starts_with("Poly streams: cannot parse 'notaratio:bad'"));
        assert_eq!(s.streams_spec, "");
    }

    #[test]
    fn stream_spec_grammar_accepts_length_and_band_forms() {
        assert!(parse_stream_spec("3").is_ok());
        assert!(parse_stream_spec("3;2").is_ok());
        assert!(parse_stream_spec("4@1.5:1-2000").is_ok());
        assert_eq!(
            parse_stream_spec("3:1").unwrap_err(),
            "not enough values to unpack (expected 2, got 1)"
        );
        assert_eq!(
            parse_stream_spec("3:1-2-3").unwrap_err(),
            "too many values to unpack (expected 2)"
        );
        assert_eq!(
            parse_stream_spec("3@x").unwrap_err(),
            "could not convert string to float: 'x'"
        );
    }

    #[test]
    fn swing_range_and_non_numeric_clusters_are_reported_and_kept() {
        // Python test_out_of_range_and_nonnumeric_reported.
        let mut s = state();
        let f = MixerFields {
            swing: "999",
            lib_clusters: "x",
            ..fields()
        };
        let errs = apply(&mut s, &f);
        assert_eq!(
            errs,
            vec![
                "Lib clusters: not an integer ('x')".to_string(),
                "Swing %: 999.0 out of range 0.0-100.0".to_string(),
            ]
        );
        assert_eq!(s.swing, 0.0);
        assert_eq!(s.lib_clusters, 6);
    }

    #[test]
    fn pattern_fields_write_back_and_blank_is_unset() {
        // Python test_pattern_fields_write_back and test_blank_pattern_fields_are_the_default_not_an_error.
        let mut s = state();
        let f = MixerFields {
            pattern_spec: "bembe",
            cycle_beats: "4",
            pattern_rot: "2",
            accents_spec: "0,-9,-5",
            ..fields()
        };
        assert!(apply(&mut s, &f).is_empty());
        assert_eq!(s.pattern_spec, "bembe");
        assert_eq!(s.cycle_beats, Some(4.0));
        assert_eq!(s.pattern_rot, 2);
        assert_eq!(s.accents_spec, "0,-9,-5");

        let mut s = state();
        assert!(apply(&mut s, &fields()).is_empty());
        assert_eq!(s.pattern_spec, "");
        assert_eq!(s.cycle_beats, None);
        assert_eq!(s.pattern_rot, 0);
    }

    #[test]
    fn an_unknown_pattern_or_a_bad_accent_map_is_refused_and_not_written() {
        // Python test_unknown_pattern_reported_not_written and test_bad_accent_map_reported_not_written.
        let mut s = state();
        let f = MixerFields {
            pattern_spec: "notapattern",
            ..fields()
        };
        let errs = apply(&mut s, &f);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].starts_with("Pattern: "));
        assert_eq!(s.pattern_spec, "", "no silent euclid fallback");

        let mut s = state();
        let f = MixerFields {
            accents_spec: "0,notadb",
            ..fields()
        };
        let errs = apply(&mut s, &f);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].starts_with("Pattern: "));
        assert_eq!(s.accents_spec, "");
    }

    #[test]
    fn refresh_shows_an_unset_cycle_as_blank() {
        let mut s = state();
        let t = text_from_values(&s);
        assert_eq!(t[7], "");
        s.cycle_beats = Some(4.0);
        s.swing = 66.0;
        let t = text_from_values(&s);
        assert_eq!(t[7], "4");
        assert_eq!(t[3], "66");
    }
}
