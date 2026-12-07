//! The interactive loop: raw terminal through ratatui's `init`/`restore` (which also restores on panic), one
//! key press at a time into the app model, then a redraw. Only the terminal lives here; the model is `App`.

use std::io;

use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::app::App;
use crate::render::draw;

/// Run the TUI until `q`. Returns the first terminal error; the terminal is restored either way.
pub fn run() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, App::new());
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, mut app: App) -> io::Result<()> {
    loop {
        terminal.draw(|f| draw(f, &app))?;
        if app.quit {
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
