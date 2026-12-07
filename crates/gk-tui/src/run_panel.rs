//! The Run panel (Ctrl+5) as a headless model: the start gate and the log lines Python `tui/widgets/run_panel.py`
//! writes when Run is pressed. The render itself is not here; the engine call that follows a passed gate is a
//! later slice, so `start` says only whether a render should begin.

use gk_series::expand_amc_series;

use crate::session::SessionState;

pub fn uxn_preseed_tokens(s: &SessionState, mode: &str) -> Vec<String> {
    // Python `_uxn_preseed_line` seeds every setting the ROM does not emit. A setting left at its default is not
    // written here, so an untouched session renders what `--uxn-ctrl` renders. Python's mixers ignore another
    // mode's settings where the CLI refuses their tokens, so each tick gets only the ones of its own `mode`.
    let mut t = vec!["amc".to_string()];
    let mut put = |key: &str, value: String| t.extend([key.to_string(), value]);
    if s.env_pct != 8.0 {
        put("env", s.env_pct.to_string());
    }
    if s.reverse_prob != 0.0 {
        put("rv", s.reverse_prob.to_string());
    }
    let d = SessionState::default();
    if mode == "q" && (s.euclid_k != d.euclid_k || s.euclid_n != d.euclid_n) {
        put("ek", s.euclid_k.to_string());
        put("en", s.euclid_n.to_string());
    }
    if mode == "lib" && s.lib_policy == "contrast" {
        put("lib", "con".to_string());
    }
    if mode == "lib" && s.lib_clusters != d.lib_clusters {
        put("lk", s.lib_clusters.to_string());
    }
    if s.swing != 0.0 {
        put("sw", s.swing.to_string());
    }
    if mode == "q" && s.fill_gain_db != -6.0 {
        put("fg", s.fill_gain_db.to_string());
    }
    if mode == "poly" && !s.streams_spec.is_empty() {
        put("pr", s.streams_spec.clone());
    }
    if mode == "q" && !s.pattern_spec.trim().is_empty() {
        put("pat", s.pattern_spec.trim().to_string());
    }
    if let Some(c) = s.cycle_beats.filter(|_| mode == "q") {
        put("cyc", c.to_string());
    }
    if mode == "q" && s.pattern_rot != 0 {
        put("rot", s.pattern_rot.to_string());
    }
    if mode == "q" && !s.accents_spec.trim().is_empty() {
        put("acc", s.accents_spec.trim().to_string());
    }
    if let Some(n) = s.seed.as_i64() {
        put("seed", n.to_string());
    }
    if s.snap {
        t.push("snap".to_string());
    }
    if mode == "q" && !s.fill {
        t.push("nofill".to_string());
    }
    t
}

/// The words the CLI reads after `amc` for one render of the session (`amc m rw l 300 w 2 env 8 rv 0 seed 0`).
/// Mapped here: the rw, q and poly mixers, the window divider, speeds, env, reverse, seed, one band (`c low high`)
/// and the euclid `ek`/`en` of q. A session outside that is refused with the reason, not rendered differently.
pub fn amc_tokens(s: &SessionState) -> Result<Vec<String>, String> {
    if !matches!(s.mode.as_str(), "rw" | "q" | "poly" | "lib") {
        return Err(format!("mode {} is not mapped to an amc line yet", s.mode));
    }
    let mut t = vec![
        "amc".to_string(),
        "m".to_string(),
        s.mode.clone(),
        "l".to_string(),
        s.sample_length_ms.to_string(),
        "w".to_string(),
        s.window_divider.to_string(),
    ];
    if s.speed != 1.0 {
        t.extend(["s".to_string(), s.speed.to_string()]);
    }
    if s.sample_speed != 1.0 {
        t.extend(["ss".to_string(), s.sample_speed.to_string()]);
    }
    t.extend(["env".to_string(), s.env_pct.to_string()]);
    t.extend(["rv".to_string(), s.reverse_prob.to_string()]);
    // The same token rules as amc::format_amc (full = false), so Run renders what the recipe row shows. A `pat`
    // replaces the euclidean generator, so ek/en beside it would name a generator that did not render.
    let pattern = s.pattern_spec.trim();
    if s.mode == "q" {
        if pattern.is_empty() {
            t.extend(["ek".to_string(), s.euclid_k.to_string()]);
            t.extend(["en".to_string(), s.euclid_n.to_string()]);
        }
        if !s.fill {
            t.push("nofill".to_string());
        }
        if s.fill_gain_db != -6.0 {
            t.extend(["fg".to_string(), s.fill_gain_db.to_string()]);
        }
    }
    if !pattern.is_empty() {
        t.extend(["pat".to_string(), pattern.to_string()]);
    }
    if let Some(c) = s.cycle_beats {
        t.extend(["cyc".to_string(), c.to_string()]);
    }
    if s.pattern_rot != 0 {
        t.extend(["rot".to_string(), s.pattern_rot.to_string()]);
    }
    if !s.accents_spec.trim().is_empty() {
        t.extend(["acc".to_string(), s.accents_spec.trim().to_string()]);
    }
    if s.mode == "lib" {
        let policy = if s.lib_policy == "contrast" {
            "con"
        } else {
            "sim"
        };
        t.extend(["lib".to_string(), policy.to_string()]);
        t.extend(["lk".to_string(), s.lib_clusters.to_string()]);
    }
    if s.mode == "poly" && !s.streams_spec.is_empty() {
        t.extend(["pr".to_string(), s.streams_spec.clone()]);
    }
    if s.snap {
        t.push("snap".to_string());
    }
    if s.swing != 0.0 {
        t.extend(["sw".to_string(), s.swing.to_string()]);
    }
    if !s.source2_path.is_empty() {
        t.extend(["src2".to_string(), s.source2_path.clone()]);
    }
    if let Some(n) = s.seed.as_i64() {
        t.extend(["seed".to_string(), n.to_string()]);
    }
    // One `c` value carries every band (`c 0,250;2:900,7000`), as the amc grammar reads it. Python renders all of
    // them, so Run maps them all; all-bypass is raw and writes no `c`.
    let bands = crate::amc::format_bands(&s.tracks);
    if bands != "raw" {
        t.extend(["c".to_string(), bands]);
    }
    Ok(t)
}

/// What the gate decided for one press of Run.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// Refused: the reason was logged (`Cannot run: …` or `Series error: …`). Nothing starts.
    Refused,
    /// Passed: this many renders are queued (one when the series spec is empty or is a single combination).
    Go { combinations: usize },
}

/// The run log. Python writes each line to the `RichLog` as it happens; the model keeps them in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunPanel {
    pub log: Vec<String>,
}

impl RunPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `start()`: the first refusal of `is_runnable`, then (unless the Uxn ROM control is on, which skips the
    /// series spec) the series spec parsed the way `automixer/series.py` does. `uxn_rom_exists` is the caller's
    /// filesystem answer for the ROM path.
    pub fn start(
        &mut self,
        session: &SessionState,
        uxn_rom_exists: impl Fn(&str) -> bool,
    ) -> Start {
        if let Err(reason) = session.is_runnable(uxn_rom_exists) {
            self.log.push(format!("Cannot run: {reason}"));
            return Start::Refused;
        }
        if session.uxn_enabled {
            self.log.push(format!(
                "Running Uxn control ({} ticks{})...",
                session.uxn_ticks,
                if session.uxn_feedback {
                    ", closed-loop"
                } else {
                    ""
                }
            ));
            return Start::Go { combinations: 1 };
        }
        let spec = session.series_spec.trim();
        let mut combinations = 1;
        if !spec.is_empty() {
            let mut tokens = vec!["amc".to_string()];
            tokens.extend(spec.split_whitespace().map(str::to_string));
            match expand_amc_series(&tokens) {
                Err(e) => {
                    self.log.push(format!("Series error: {e}"));
                    return Start::Refused;
                }
                Ok(combos) => {
                    combinations = combos.len();
                    if combinations == 1 {
                        self.log.push(
                            "Series spec parsed to a single combination — running one render."
                                .to_string(),
                        );
                    } else {
                        self.log
                            .push(format!("Series armed: {combinations} combinations queued."));
                    }
                }
            }
        }
        self.log.push("Running...".to_string());
        Start::Go { combinations }
    }
}

/// Python `set_ready`: the Run button label. Ready shows the shortcut; not ready names the first refusal.
pub fn button_label(ready: Result<(), String>) -> String {
    match ready {
        Ok(()) => "Run grind  (Ctrl+R)".to_string(),
        // Python's button names the missing source in its own words; the log keeps the longer reason.
        Err(reason) if reason.starts_with("No source loaded") => {
            "Run grind — load a source first".to_string()
        }
        Err(reason) => format!("Run grind — {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uxn_tick_is_seeded_only_with_its_own_modes_settings() {
        let s = SessionState {
            euclid_k: 5,
            pattern_rot: 1,
            lib_policy: "contrast".to_string(),
            reverse_prob: 0.5,
            ..SessionState::default()
        };
        assert_eq!(uxn_preseed_tokens(&s, "rw").join(" "), "amc rv 0.5");
        let q = uxn_preseed_tokens(&s, "q").join(" ");
        assert!(q.contains("ek 5") && q.contains("rot 1") && !q.contains("lib"));
        assert_eq!(
            uxn_preseed_tokens(&s, "lib").join(" "),
            "amc rv 0.5 lib con"
        );
        assert_eq!(
            uxn_preseed_tokens(&SessionState::default(), "q"),
            vec!["amc"]
        );
    }
    use crate::session::TrackSpec;

    fn loaded() -> SessionState {
        SessionState {
            loaded: true,
            sample_length_ms: 300,
            ..SessionState::default()
        }
    }

    #[test]
    fn refuses_without_a_source_and_logs_the_reason() {
        let mut panel = RunPanel::new();
        let s = SessionState::default();
        assert_eq!(panel.start(&s, |_| false), Start::Refused);
        assert_eq!(
            panel.log,
            vec!["Cannot run: No source loaded — enter a file/URL in Source and press Enter"]
        );
    }

    #[test]
    fn a_plain_loaded_session_runs_one_render() {
        let mut panel = RunPanel::new();
        assert_eq!(
            panel.start(&loaded(), |_| false),
            Start::Go { combinations: 1 }
        );
        assert_eq!(panel.log, vec!["Running...".to_string()]);
    }

    #[test]
    fn a_series_spec_is_expanded_and_counted() {
        let mut panel = RunPanel::new();
        let s = SessionState {
            series_spec: "l [120,250]".to_string(),
            ..loaded()
        };
        assert_eq!(panel.start(&s, |_| false), Start::Go { combinations: 2 });
        assert_eq!(
            panel.log,
            vec!["Series armed: 2 combinations queued.", "Running..."]
        );
    }

    #[test]
    fn a_malformed_series_is_refused_before_any_render() {
        let mut panel = RunPanel::new();
        let s = SessionState {
            series_spec: "l [100:200:0]".to_string(),
            ..loaded()
        };
        assert_eq!(panel.start(&s, |_| false), Start::Refused);
        assert_eq!(panel.log.len(), 1);
        assert!(
            panel.log[0].starts_with("Series error: "),
            "{:?}",
            panel.log
        );
    }

    #[test]
    fn uxn_control_skips_the_series_check() {
        let mut panel = RunPanel::new();
        let s = SessionState {
            uxn_enabled: true,
            uxn_rom_path: "rom.rom".to_string(),
            uxn_ticks: 4,
            series_spec: "l [100:200:0]".to_string(),
            ..loaded()
        };
        assert_eq!(panel.start(&s, |_| true), Start::Go { combinations: 1 });
        assert_eq!(panel.log, vec!["Running Uxn control (4 ticks)..."]);
    }

    #[test]
    fn a_missing_uxn_rom_is_refused_before_the_run_starts() {
        // Python test_missing_rom_is_reported_before_a_run_starts: is_runnable refuses, nothing is spawned.
        let mut panel = RunPanel::new();
        let s = SessionState {
            uxn_enabled: true,
            uxn_rom_path: "/tmp/definitely-not-here.rom".to_string(),
            uxn_ticks: 8,
            ..loaded()
        };
        assert_eq!(panel.start(&s, |_| false), Start::Refused);
        assert_eq!(
            panel.log,
            vec!["Cannot run: Uxn ROM not found: /tmp/definitely-not-here.rom"]
        );
    }

    #[test]
    fn zero_uxn_ticks_are_refused_before_the_run_starts() {
        // Python test_zero_ticks_refused.
        let mut panel = RunPanel::new();
        let s = SessionState {
            uxn_enabled: true,
            uxn_ticks: 0,
            ..loaded()
        };
        assert_eq!(panel.start(&s, |_| true), Start::Refused);
        assert_eq!(panel.log, vec!["Cannot run: Uxn ticks must be >= 1"]);
    }

    #[test]
    fn button_label_matches_python_set_ready() {
        assert_eq!(button_label(Ok(())), "Run grind  (Ctrl+R)");
        assert_eq!(
            button_label(Err("load a source first".to_string())),
            "Run grind — load a source first"
        );
    }

    #[test]
    fn a_plain_session_maps_to_the_amc_words_the_cli_reads() {
        let s = SessionState {
            loaded: true,
            sample_length_ms: 300,
            seed: serde_json::json!(0),
            ..SessionState::default()
        };
        let t = amc_tokens(&s).unwrap();
        assert_eq!(t.join(" "), "amc m rw l 300 w 2 env 8 rv 0 seed 0");
    }

    #[test]
    fn one_band_and_q_euclid_are_mapped_and_speeds_only_when_set() {
        let s = SessionState {
            mode: "q".to_string(),
            sample_length_ms: 120,
            speed: 0.5,
            euclid_k: 3,
            euclid_n: 8,
            tracks: vec![TrackSpec::new(200, 3000)],
            seed: serde_json::Value::Null,
            ..SessionState::default()
        };
        let t = amc_tokens(&s).unwrap();
        assert_eq!(
            t.join(" "),
            "amc m q l 120 w 2 s 0.5 env 8 rv 0 ek 3 en 8 c 200,3000"
        );
    }

    #[test]
    fn the_mixer_fields_reach_the_tokens_as_the_recipe_writes_them() {
        // Python action_run renders from the whole state, so a pattern, accents, streams and the snap/fill flags
        // must reach the line Run sends, not only the panel fields the old mapping covered.
        let q = SessionState {
            mode: "q".to_string(),
            sample_length_ms: 300,
            pattern_spec: "x.x.".to_string(),
            pattern_rot: 1,
            accents_spec: "1,0".to_string(),
            cycle_beats: Some(2.0),
            fill: false,
            snap: true,
            source2_path: "/x.wav".to_string(),
            seed: serde_json::Value::Null,
            ..SessionState::default()
        };
        assert_eq!(
            amc_tokens(&q).unwrap().join(" "),
            "amc m q l 300 w 2 env 8 rv 0 nofill pat x.x. cyc 2 rot 1 acc 1,0 snap src2 /x.wav"
        );
        let poly = SessionState {
            mode: "poly".to_string(),
            sample_length_ms: 300,
            streams_spec: "4;3".to_string(),
            swing: 66.0,
            seed: serde_json::Value::Null,
            ..SessionState::default()
        };
        assert_eq!(
            amc_tokens(&poly).unwrap().join(" "),
            "amc m poly l 300 w 2 env 8 rv 0 pr 4;3 sw 66"
        );
    }

    #[test]
    fn an_unmapped_mode_is_refused_with_the_reason() {
        let other = SessionState {
            mode: "uxn".to_string(),
            ..SessionState::default()
        };
        assert_eq!(
            amc_tokens(&other).unwrap_err(),
            "mode uxn is not mapped to an amc line yet"
        );
    }

    #[test]
    fn lib_mode_writes_its_policy_and_clusters() {
        let lib = SessionState {
            mode: "lib".to_string(),
            lib_policy: "contrast".to_string(),
            lib_clusters: 5,
            sample_length_ms: 300,
            seed: serde_json::Value::Null,
            ..SessionState::default()
        };
        assert_eq!(
            amc_tokens(&lib).unwrap().join(" "),
            "amc m lib l 300 w 2 env 8 rv 0 lib con lk 5"
        );
    }

    #[test]
    fn several_bands_travel_in_one_c_value_and_bypass_writes_none() {
        let two = SessionState {
            tracks: vec![
                TrackSpec::new(0, 250),
                TrackSpec {
                    low: 900,
                    high: 7000,
                    source2: true,
                    bypass: false,
                },
            ],
            seed: serde_json::Value::Null,
            sample_length_ms: 300,
            ..SessionState::default()
        };
        assert_eq!(
            amc_tokens(&two).unwrap().join(" "),
            "amc m rw l 300 w 2 env 8 rv 0 c 0,250;2:900,7000"
        );
        let raw = SessionState {
            tracks: vec![TrackSpec {
                low: 0,
                high: 250,
                source2: false,
                bypass: true,
            }],
            seed: serde_json::Value::Null,
            sample_length_ms: 300,
            ..SessionState::default()
        };
        assert!(!amc_tokens(&raw).unwrap().iter().any(|t| t == "c"));
    }
}
