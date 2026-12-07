//! The live recipe line above the amc bar (Python `tui/amc.py` `format_amc`, default `full=False`): the amc string
//! that reproduces the session, printed in the same grammar the bar reads. Unlike `run_panel::amc_tokens`, which
//! refuses what it does not map, this prints every field the session holds, so the line is never a claim that
//! leaves out a setting Run will use.

use crate::session::{SessionState, TrackSpec};

/// Python `format_amc(state)`: the `amc ...` line for the active mixer plus every knob set away from its default.
pub fn format_amc(s: &SessionState) -> String {
    let mut p: Vec<String> = vec![
        format!("m {}", s.mode),
        format!("l {}", s.sample_length_ms),
        format!("w {}", s.window_divider),
    ];
    if s.speed != 1.0 {
        p.push(format!("s {}", fmt_g(s.speed)));
    }
    if s.sample_speed != 1.0 {
        p.push(format!("ss {}", fmt_g(s.sample_speed)));
    }
    let bands = format_bands(&s.tracks);
    if bands != "raw" {
        p.push(format!("c {bands}"));
    }
    let pattern = s.pattern_spec.trim();
    if s.mode == "q" {
        // A `pat` replaces the euclidean generator, so ek/en are printed only when no pattern is set.
        if pattern.is_empty() {
            p.push(format!("ek {}", s.euclid_k));
            p.push(format!("en {}", s.euclid_n));
        }
        if !s.fill {
            p.push("nofill".into());
        }
        if s.fill_gain_db != -6.0 {
            p.push(format!("fg {}", fmt_g(s.fill_gain_db)));
        }
    }
    // pat/cyc/rot/acc print whenever set, outside the mode gate, so a pattern armed before a mode switch survives.
    if !pattern.is_empty() {
        p.push(format!("pat {pattern}"));
    }
    if let Some(cycle) = s.cycle_beats {
        p.push(format!("cyc {}", fmt_g(cycle)));
    }
    if s.pattern_rot != 0 {
        p.push(format!("rot {}", s.pattern_rot));
    }
    let accents = s.accents_spec.trim();
    if !accents.is_empty() {
        p.push(format!("acc {accents}"));
    }
    if s.mode == "poly" && !s.streams_spec.is_empty() {
        p.push(format!("pr {}", s.streams_spec));
    }
    if s.mode == "lib" {
        let policy = if s.lib_policy == "contrast" {
            "con"
        } else {
            "sim"
        };
        p.push(format!("lib {policy}"));
        p.push(format!("lk {}", s.lib_clusters));
    }
    if s.snap {
        p.push("snap".into());
    }
    if s.swing != 0.0 {
        p.push(format!("sw {}", fmt_g(s.swing)));
    }
    if s.env_pct != 8.0 {
        p.push(format!("env {}", fmt_g(s.env_pct)));
    }
    if s.reverse_prob != 0.0 {
        p.push(format!("rv {}", fmt_g(s.reverse_prob)));
    }
    if !s.source2_path.is_empty() {
        p.push(format!("src2 {}", s.source2_path));
    }
    match &s.seed {
        serde_json::Value::Null => {}
        serde_json::Value::String(text) => p.push(format!("seed {text}")),
        other => p.push(format!("seed {other}")),
    }
    format!("amc {}", p.join(" "))
}

/// Python `format_bands`: the `c` value for a band list. A bypass-only list is `raw`, and a source-2 band carries
/// the `2:` prefix.
pub fn format_bands(tracks: &[TrackSpec]) -> String {
    if tracks.is_empty() || tracks.iter().all(|t| t.bypass) {
        return "raw".into();
    }
    tracks
        .iter()
        .filter(|t| !t.bypass)
        .map(|t| {
            let prefix = if t.source2 { "2:" } else { "" };
            format!("{prefix}{},{}", t.low, t.high)
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Python `format(v, "g")` for the values the line prints: whole numbers without a point, otherwise up to six
/// significant digits with trailing zeros dropped. The exponent form Python uses for very small or large values is
/// not reproduced; the mixer ranges the TUI accepts stay in plain notation.
fn fmt_g(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e6 {
        return format!("{}", v as i64);
    }
    let text = format!("{v:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_session_prints_the_active_mixer_and_no_optional_knobs() {
        let s = SessionState {
            mode: "rw".into(),
            sample_length_ms: 300,
            window_divider: 2,
            env_pct: 8.0,
            ..SessionState::default()
        };
        assert_eq!(format_amc(&s), "amc m rw l 300 w 2");
    }

    #[test]
    fn poly_line_carries_streams_and_the_typed_length_and_no_euclid() {
        let s = SessionState {
            mode: "poly".into(),
            sample_length_ms: 300,
            streams_spec: "4;3".into(),
            ..SessionState::default()
        };
        let line = format_amc(&s);
        assert!(line.starts_with("amc m poly l 300"), "{line}");
        assert!(line.ends_with("pr 4;3"), "{line}");
        assert!(!line.contains("ek "), "{line}");
    }

    #[test]
    fn a_band_is_named_and_a_pattern_replaces_the_euclid_pair() {
        let s = SessionState {
            mode: "q".into(),
            tracks: vec![TrackSpec::new(200, 3000)],
            euclid_k: 3,
            euclid_n: 8,
            ..SessionState::default()
        };
        assert_eq!(format_bands(&s.tracks), "200,3000");
        assert!(format_amc(&s).contains("c 200,3000"));
        assert!(format_amc(&s).contains("ek 3 en 8"));
        let patterned = SessionState {
            pattern_spec: "x..x".into(),
            ..s
        };
        let line = format_amc(&patterned);
        assert!(line.contains("pat x..x"), "{line}");
        assert!(!line.contains("ek "), "{line}");
    }

    #[test]
    fn a_source_two_band_carries_the_prefix_and_bypass_bands_are_left_out() {
        let mut second = TrackSpec::new(100, 900);
        second.source2 = true;
        let mut off = TrackSpec::new(0, 50);
        off.bypass = true;
        assert_eq!(format_bands(&[off.clone()]), "raw");
        assert_eq!(format_bands(&[off, second]), "2:100,900");
    }

    #[test]
    fn adding_a_band_in_the_panel_adds_the_c_token_to_the_line() {
        let raw = SessionState {
            mode: "rw".into(),
            ..SessionState::default()
        };
        assert!(!format_amc(&raw).contains(" c "));
        let mut banded = raw.clone();
        banded.tracks = vec![TrackSpec::new(0, 15000)];
        assert!(format_amc(&banded).contains(" c 0,15000"));
    }
}
