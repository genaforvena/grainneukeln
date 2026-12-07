//! The Run panel (Ctrl+5) as a headless model: the start gate and the log lines Python `tui/widgets/run_panel.py`
//! writes when Run is pressed. The render itself is not here; the engine call that follows a passed gate is a
//! later slice, so `start` says only whether a render should begin.

use gk_series::expand_amc_series;

use crate::session::SessionState;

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
        Err(reason) => format!("Run grind — {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn button_label_matches_python_set_ready() {
        assert_eq!(button_label(Ok(())), "Run grind  (Ctrl+R)");
        assert_eq!(
            button_label(Err("load a source first".to_string())),
            "Run grind — load a source first"
        );
    }
}
