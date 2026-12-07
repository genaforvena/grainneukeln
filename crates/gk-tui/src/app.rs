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

/// Loads a local source file on Enter in the source panel (the caller's decoder, injected because gk-tui does not
/// depend on gk-audio). `Ok` carries a short summary for the status line; `Err` carries why the file did not load.
pub type SourceLoader = fn(&str) -> Result<String, String>;

fn no_loader(_: &str) -> Result<String, String> {
    Err("no source loader is wired into this TUI".to_string())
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
    /// The source panel's input text (typed in panel 1, as Python's source Input takes it).
    pub source_text: String,
    /// What the source panel last made of an Enter: the kind of the typed source, or nothing yet.
    pub source_status: Option<String>,
    parser: AmcParser,
    loader: SourceLoader,
}

/// The three kinds of source the Python source panel tells apart on submit (`tui/widgets/source_panel.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Url,
    Path,
    Search,
}

/// Python source-panel classification: an http(s) URL, a local path or audio file name, else a YouTube search.
/// The helpers are `gk_youtube`'s, the same ones the CLI uses, so the TUI and the CLI cannot disagree.
pub fn classify_source(text: &str) -> SourceKind {
    if gk_youtube::is_url(text) {
        SourceKind::Url
    } else if gk_youtube::is_local_path(text) {
        SourceKind::Path
    } else {
        SourceKind::Search
    }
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
            source_text: String::new(),
            source_status: None,
            parser: no_parser,
            loader: no_loader,
        }
    }

    /// A model whose Enter on the amc bar checks the line with `parser`.
    pub fn with_amc_parser(parser: AmcParser) -> Self {
        Self {
            parser,
            ..Self::new()
        }
    }

    /// A model wired with both the amc parser and the local source loader.
    pub fn with_wiring(parser: AmcParser, loader: SourceLoader) -> Self {
        Self {
            parser,
            loader,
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
        let text_focus = matches!(self.focus, Focus::Amc | Focus::Panel('1'));
        if let Some(action) = keys::lookup(&key) {
            let typing = text_focus && plain && matches!(key.code, KeyCode::Char(_));
            if !typing {
                self.dispatch(action);
                return;
            }
        }
        if text_focus && plain {
            let (text, submit): (&mut String, fn(&mut App)) = if self.focus == Focus::Amc {
                (&mut self.amc_line, App::apply_amc)
            } else {
                (&mut self.source_text, App::submit_source)
            };
            match key.code {
                KeyCode::Char(c) => text.push(c),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Enter => submit(self),
                _ => {}
            }
        }
    }

    /// Enter in the source panel: classify the typed source. A local file is loaded through the injected loader
    /// (Python `load()`: "Loading…", then the result or "Load failed"). URLs and searches need yt-dlp and are not
    /// loaded yet; they keep their classification line.
    pub fn submit_source(&mut self) {
        let text = self.source_text.trim().to_string();
        self.source_status = Some(match classify_source(&text) {
            _ if text.is_empty() => "empty: type a path, a URL or an artist - track".to_string(),
            SourceKind::Url => format!("URL: {text}"),
            SourceKind::Path => match (self.loader)(&text) {
                Ok(summary) => format!("✓ Loaded: {summary}"),
                Err(reason) => format!("Load failed: {reason}"),
            },
            SourceKind::Search => format!("YouTube search: {text}"),
        });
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
    fn q_quits_outside_the_text_inputs() {
        let mut app = App::new();
        app.handle_key(ctrl('5'));
        app.handle_key(ch('q'));
        assert!(app.quit);
    }

    /// A stand-in loader: a path containing "missing" fails the way a missing file does, any other path loads.
    fn fake_loader(path: &str) -> Result<String, String> {
        if path.contains("missing") {
            Err(format!("{path}: No such file or directory"))
        } else {
            Ok("44100 frames · 44100 Hz".to_string())
        }
    }

    #[test]
    fn typed_source_is_classified_on_enter() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        assert_eq!(app.focus, Focus::Panel('1'));
        for c in "./take.wav".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source_status.as_deref(),
            Some("✓ Loaded: 44100 frames · 44100 Hz")
        );
        assert!(!app.quit);

        for _ in 0.."./take.wav".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "https://example.org/v".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source_status.as_deref(),
            Some("URL: https://example.org/v")
        );

        for _ in 0.."https://example.org/v".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "miles - so what".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source_status.as_deref(),
            Some("YouTube search: miles - so what")
        );
    }

    #[test]
    fn a_failed_local_load_is_reported_and_the_url_path_is_not_loaded() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        for c in "./missing.wav".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source_status.as_deref(),
            Some("Load failed: ./missing.wav: No such file or directory")
        );
        // A URL needs yt-dlp: it keeps the classification line and never reaches the loader.
        for _ in 0.."./missing.wav".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "https://example.org/v".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source_status.as_deref(),
            Some("URL: https://example.org/v")
        );
    }

    #[test]
    fn help_opens_on_f1_and_question_and_closes_on_esc() {
        let mut app = App::new();
        app.handle_key(press(KeyCode::F(1), KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Main);
        // `?` is a bare-letter binding: it opens help only where no text input has focus (panel 1 is one).
        app.handle_key(ctrl('2'));
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Main);
        app.handle_key(ctrl('1'));
        app.handle_key(ch('?'));
        assert_eq!(
            app.top(),
            Screen::Main,
            "? in the source input types, it does not open help"
        );
        assert_eq!(app.source_text, "?");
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
