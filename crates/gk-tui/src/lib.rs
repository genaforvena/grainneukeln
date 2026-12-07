//! The TUI of the Rust port. `app` is the model (screen stack, focus, amc line, key dispatch) and holds no
//! terminal state; `render` draws it with ratatui; `keys` is the binding table ported from `tui/app.py`.
//! The app model takes `KeyEvent`s, so a test can script keys headless with ratatui's `TestBackend`.

pub mod amc;
pub mod amc_line;
pub mod app;
pub mod crash_log;
pub mod help;
pub mod keys;
pub mod mixer;
pub mod outputs;
pub mod params;
pub mod player;
pub mod recipe;
pub mod render;
pub mod run;
pub mod run_panel;
pub mod session;
pub mod source_picker;
pub mod theme;
pub mod tracks;
pub mod uxn;

pub use app::{App, Focus, Screen};
pub use keys::Action;
pub use run::run;
