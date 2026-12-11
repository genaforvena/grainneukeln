//! The interactive loop: raw terminal through ratatui's `init`/`restore`, one key press at a time into the app
//! model, then a redraw (ratatui picks up a resized window on each draw). A panic on the UI thread restores the
//! terminal before it is printed; a panic on a worker thread leaves the screen alone, because the app goes on.
//! Only the terminal lives here; the model is `App`.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{AmcParser, App, Launch, RenderRunner, ScriptRunner, SourceLoader};
use crate::render::draw;
use crate::session::SessionState;

/// Run the TUI until `q`. `parse_amc` checks the amc line on Enter; `load_source` loads a local file typed in the
/// source panel; `render` is the engine Run calls; `run_script` is the Script line's engine (the same gk script
/// evaluator as `gk -e`). The session file at `session_path` is restored first (a missing
/// or corrupt file keeps the defaults) and checkpointed before each grind and on quit; `launch` (the command line)
/// is applied over it. Returns the first terminal
/// error; the terminal is restored either way.
pub fn run(
    parse_amc: AmcParser,
    load_source: SourceLoader,
    render: RenderRunner,
    run_script: ScriptRunner,
    session_path: PathBuf,
    launch: Launch,
) -> io::Result<()> {
    let previous_hook = std::panic::take_hook();
    let mut terminal = ratatui::try_init()?;
    // Replaces ratatui's hook, which restores the terminal for a panic on any thread.
    let ui = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui {
            ratatui::restore();
            previous_hook(info);
        }
    }));
    let mut app = App::with_engine(parse_amc, load_source, render).with_script_runner(run_script);
    if let Some(prior) = SessionState::load(&session_path) {
        app.restore_session(&prior);
        // Python's compose seeds the inputs with str(), not the refresh format: a restored 12.0 reads `12.0` at launch.
        app.params_text = crate::params::mount_text_from_values(&app.params);
    }
    app.session_path = Some(session_path);
    // Free-text search and URL download are native HTTPS (no external program).
    app.searcher = gk_youtube::native::search;
    app.downloader = gk_youtube::download_native;
    app.apply_launch(&launch);
    let result = event_loop(&mut terminal, app);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, mut app: App) -> io::Result<()> {
    loop {
        // A RECORD take ends on its own thread: collect it here, not only on a key press (Python's timer does).
        app.poll_take();
        app.poll_source();
        app.poll_series();
        app.poll_record_devices();
        terminal.draw(|f| draw(f, &app))?;
        if app.quit {
            app.checkpoint();
            return Ok(());
        }
        // Wait at most 100 ms for a key, so a finished take shows without one.
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                // Press only: Windows also reports releases, and a release must not run a binding twice.
                if key.kind == KeyEventKind::Press {
                    if is_interrupt(&key) {
                        app.quit = true;
                    } else {
                        app.handle_key(key);
                    }
                }
            }
        }
    }
}

/// Ctrl+C quits from any screen. In raw mode it arrives as a key, not as a signal.
fn is_interrupt(key: &KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c' | 'C'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ctrl_c_is_the_interrupt() {
        let key = |m| KeyEvent::new(KeyCode::Char('c'), m);
        assert!(is_interrupt(&key(KeyModifiers::CONTROL)));
        assert!(!is_interrupt(&key(KeyModifiers::NONE)));
    }
}
