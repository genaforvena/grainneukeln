//! Key bindings, ported from `tui/app.py` `BINDINGS`. A binding is a key chord and the action it runs.
//! `show` mirrors Python's `show=False` (the footer hides it); the table is the source of truth for the
//! oracle's scripted-key checks.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What a key does. `FocusPanel` carries the Python panel id (`'1'`..`'6'`, `'o'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Run,
    FocusAmc,
    FocusSource,
    Record,
    FocusPanel(char),
    Info,
    Help,
    OpenCrashLog,
    Quit,
}

/// One row of the table: the Textual key string, the action, and its footer label.
pub struct Binding {
    pub key: &'static str,
    pub action: Action,
    pub label: &'static str,
    pub show: bool,
}

/// Python `BINDINGS` in order. Textual key strings: `ctrl+x` is Control+x; `f1,question` is two keys.
pub const BINDINGS: &[Binding] = &[
    Binding {
        key: "ctrl+r",
        action: Action::Run,
        label: "Run grind",
        show: true,
    },
    Binding {
        key: "ctrl+e",
        action: Action::FocusAmc,
        label: "amc bar",
        show: true,
    },
    Binding {
        key: "ctrl+l",
        action: Action::FocusSource,
        label: "Focus source",
        show: true,
    },
    Binding {
        key: "ctrl+g",
        action: Action::Record,
        label: "● Rec mic",
        show: true,
    },
    Binding {
        key: "ctrl+1",
        action: Action::FocusPanel('1'),
        label: "Source",
        show: false,
    },
    Binding {
        key: "ctrl+2",
        action: Action::FocusPanel('2'),
        label: "Params",
        show: false,
    },
    Binding {
        key: "ctrl+3",
        action: Action::FocusPanel('3'),
        label: "Mixer",
        show: false,
    },
    Binding {
        key: "ctrl+4",
        action: Action::FocusPanel('4'),
        label: "Bands",
        show: false,
    },
    Binding {
        key: "ctrl+5",
        action: Action::FocusPanel('5'),
        label: "Run",
        show: false,
    },
    Binding {
        key: "ctrl+6",
        action: Action::FocusPanel('6'),
        label: "Uxn",
        show: false,
    },
    Binding {
        key: "ctrl+o",
        action: Action::FocusPanel('o'),
        label: "Outputs",
        show: false,
    },
    Binding {
        key: "i",
        action: Action::Info,
        label: "Info",
        show: true,
    },
    Binding {
        key: "f1,question",
        action: Action::Help,
        label: "Help",
        show: true,
    },
    Binding {
        key: "ctrl+t",
        action: Action::OpenCrashLog,
        label: "Crash log",
        show: true,
    },
    Binding {
        key: "q",
        action: Action::Quit,
        label: "Quit",
        show: true,
    },
    // Textual's App default (not in tui/app.py's BINDINGS): ctrl+q quits too.
    Binding {
        key: "ctrl+q",
        action: Action::Quit,
        label: "Quit",
        show: false,
    },
];

/// The action for a key event, if a binding matches. Only Control chords and the plain bindings are
/// matched here; the App decides whether a plain letter is a binding or amc-bar text.
pub fn lookup(key: &KeyEvent) -> Option<Action> {
    if let Some(panel) = function_key_panel(key) {
        return Some(Action::FocusPanel(panel));
    }
    let want = chord_name(key)?;
    BINDINGS
        .iter()
        .find(|b| b.key.split(',').any(|k| k == want))
        .map(|b| b.action)
}

/// F2..F7 are the panels 1..6 and F8 is Outputs. Python has Ctrl+number only, but a terminal without the kitty
/// keyboard protocol (macOS Terminal.app) cannot send Ctrl+1..3, so Params and Mixer would be out of reach.
fn function_key_panel(key: &KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::F(n @ 2..=8) if key.modifiers.is_empty() => ['1', '2', '3', '4', '5', '6', 'o']
            .get(usize::from(n - 2))
            .copied(),
        _ => None,
    }
}

/// Textual's name for a key event: `ctrl+e`, `i`, `f1`, `question` (for `?`). `None` for keys with no name.
pub fn chord_name(key: &KeyEvent) -> Option<String> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let base = match key.code {
        KeyCode::Char('?') => "question".to_string(),
        KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
        KeyCode::F(n) => format!("f{n}"),
        _ => return None,
    };
    Some(if ctrl { format!("ctrl+{base}") } else { base })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f2_to_f8_reach_every_panel() {
        let panels: Vec<_> = (2..=8)
            .map(|n| lookup(&KeyEvent::new(KeyCode::F(n), KeyModifiers::NONE)))
            .collect();
        let want: Vec<_> = "123456o"
            .chars()
            .map(|c| Some(Action::FocusPanel(c)))
            .collect();
        assert_eq!(panels, want);
    }

    #[test]
    fn q_and_ctrl_q_both_quit() {
        let plain = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        let ctrl = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        assert_eq!(lookup(&plain), Some(Action::Quit));
        assert_eq!(lookup(&ctrl), Some(Action::Quit));
    }
}
