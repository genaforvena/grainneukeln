//! The app model: a screen stack (main, then modal help on top), the focused control, the amc line and the
//! key dispatch. It holds no terminal state, so `handle_key` takes ratatui `KeyEvent`s and a headless test
//! can script them.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::keys::{self, Action};

/// The screen on top of the stack. `Main` is the base screen; `Help` is the modal `?` / F1 overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Help,
}

/// Where typed text goes. `Panel` is one of the numbered panels (`'1'`..`'6'`, `'o'`); `Amc` is the amc bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Panel(char),
    Amc,
}

/// Checks one amc line (the CLI's grammar, injected by the caller because gk-tui cannot depend on gk-cli).
/// `Ok` carries a short status for the amc bar; `Err` carries the reason the line was refused.
pub type AmcParser = fn(&str) -> Result<String, String>;

fn no_parser(_: &str) -> Result<String, String> {
    Err("no amc parser is wired into this TUI".to_string())
}

pub struct App {
    pub screens: Vec<Screen>,
    pub focus: Focus,
    pub amc_line: String,
    pub quit: bool,
    /// The last action dispatched. The real run/record/info behaviour lands with its seam; until then this is
    /// what a scripted test can observe.
    pub last_action: Option<Action>,
    /// The result of the last Enter on the amc bar: what the parser said about the line.
    pub amc_status: Option<String>,
    parser: AmcParser,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            screens: vec![Screen::Main],
            focus: Focus::Panel('1'),
            amc_line: String::new(),
            quit: false,
            last_action: None,
            amc_status: None,
            parser: no_parser,
        }
    }

    /// A model whose Enter on the amc bar checks the line with `parser`.
    pub fn with_amc_parser(parser: AmcParser) -> Self {
        Self {
            parser,
            ..Self::new()
        }
    }

    /// Enter on the amc bar: hand the line to the parser and keep its verdict for the bar to show.
    pub fn apply_amc(&mut self) {
        self.amc_status = Some(match (self.parser)(&self.amc_line) {
            Ok(status) => format!("ok: {status}"),
            Err(reason) => format!("error: {reason}"),
        });
    }

    /// The screen the user sees (the top of the stack).
    pub fn top(&self) -> Screen {
        *self.screens.last().unwrap_or(&Screen::Main)
    }

    /// One key press. On the help screen only Esc, F1 and `?` act (they close it). Otherwise a binding runs,
    /// except that plain text keys belong to the amc bar while it has focus, as Textual's Input takes them.
    /// Control chords run from any focus, including the amc bar (see `ctrl+e` in the test below).
    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.top() == Screen::Help {
            if matches!(key.code, KeyCode::Esc | KeyCode::F(1) | KeyCode::Char('?')) {
                self.screens.pop();
            }
            return;
        }
        let plain = !key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(action) = keys::lookup(&key) {
            let typing = self.focus == Focus::Amc && plain && matches!(key.code, KeyCode::Char(_));
            if !typing {
                self.dispatch(action);
                return;
            }
        }
        if self.focus == Focus::Amc && plain {
            match key.code {
                KeyCode::Enter => self.apply_amc(),
                KeyCode::Char(c) => self.amc_line.push(c),
                KeyCode::Backspace => {
                    self.amc_line.pop();
                }
                _ => {}
            }
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        self.last_action = Some(action);
        match action {
            Action::FocusAmc => self.focus = Focus::Amc,
            Action::FocusSource => self.focus = Focus::Panel('1'),
            Action::FocusPanel(c) => self.focus = Focus::Panel(c),
            Action::Help => self.screens.push(Screen::Help),
            Action::Quit => self.quit = true,
            Action::Run | Action::Record | Action::Info | Action::OpenCrashLog => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }
    fn ch(c: char) -> KeyEvent {
        press(KeyCode::Char(c), KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        press(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn ctrl_e_focuses_the_amc_bar_from_the_source_panel() {
        // Python: from the initial source Input, Ctrl+E never reached the amc bar (the focused Input took it).
        // Rust deliberately differs: the chord works from every focus. Recorded in docs/rust-port.md.
        let mut app = App::new();
        assert_eq!(app.focus, Focus::Panel('1'));
        app.handle_key(ctrl('e'));
        assert_eq!(app.focus, Focus::Amc);
    }

    #[test]
    fn typed_letters_go_to_the_amc_bar_and_not_to_quit() {
        let mut app = App::new();
        app.handle_key(ctrl('e'));
        for c in "m q".chars() {
            app.handle_key(ch(c));
        }
        assert_eq!(app.amc_line, "m q");
        assert!(!app.quit, "q typed into the amc bar must not quit");
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "m ");
    }

    #[test]
    fn q_quits_outside_the_amc_bar() {
        let mut app = App::new();
        app.handle_key(ch('q'));
        assert!(app.quit);
    }

    #[test]
    fn help_opens_on_f1_and_question_and_closes_on_esc() {
        let mut app = App::new();
        app.handle_key(press(KeyCode::F(1), KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Main);
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Main);
    }

    #[test]
    fn numbered_panel_chords_set_focus() {
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        assert_eq!(app.focus, Focus::Panel('4'));
        app.handle_key(ctrl('o'));
        assert_eq!(app.focus, Focus::Panel('o'));
    }

    fn accept_only_amc(line: &str) -> Result<String, String> {
        if line.starts_with("amc") {
            Ok(format!("{} tokens", line.split_whitespace().count()))
        } else {
            Err(format!("{line:?} does not start with amc"))
        }
    }

    #[test]
    fn enter_on_the_amc_bar_sends_the_line_to_the_parser() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.handle_key(ctrl('e'));
        for c in "amc m q".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.amc_status.as_deref(), Some("ok: 3 tokens"));

        for _ in 0.."amc m q".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        app.handle_key(ch('x'));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.amc_status.as_deref(),
            Some("error: \"x\" does not start with amc")
        );
        assert!(!app.quit);
    }

    #[test]
    fn enter_outside_the_amc_bar_does_nothing() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.amc_status, None);
    }
}
