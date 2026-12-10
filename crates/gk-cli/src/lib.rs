//! Library target of gk-cli: the pure amc grammar, shared with the bin and the oracle golden tests.

pub mod amc;
pub mod cutter;
pub use gk_feedback::beats;
pub mod grind_presets;
pub mod lang;
pub mod tui_render;
pub use gk_feedback::uxn_feedback;
