//! The interactive loop: raw terminal through ratatui's `init`/`restore` (which also restores on panic), one
//! key press at a time into the app model, then a redraw. Only the terminal lives here; the model is `App`.

use std::io;
use std::path::PathBuf;

use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::app::{AmcParser, App, RenderRunner, SourceLoader};
use crate::render::draw;
use crate::session::SessionState;

/// Run the TUI until `q`. `parse_amc` checks the amc line on Enter; `load_source` loads a local file typed in the
/// source panel; `render` is the engine Run calls. The session file at `session_path` is restored first (a missing
/// or corrupt file keeps the defaults) and checkpointed before each grind and on quit. Returns the first terminal
/// error; the terminal is restored either way.
pub fn run(
    parse_amc: AmcParser,
    load_source: SourceLoader,
    render: RenderRunner,
    session_path: PathBuf,
) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let mut app = App::with_engine(parse_amc, load_source, render);
    if let Some(prior) = SessionState::load(&session_path) {
        app.restore_session(&prior);
    }
    app.session_path = Some(session_path);
    let result = event_loop(&mut terminal, app);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, mut app: App) -> io::Result<()> {
    loop {
        terminal.draw(|f| draw(f, &app))?;
        if app.quit {
            app.checkpoint();
            return Ok(());
        }
        if let Event::Key(key) = event::read()? {
            // Press only: Windows also reports releases, and a release must not run a binding twice.
            if key.kind == KeyEventKind::Press {
                app.handle_key(key);
            }
        }
    }
}
