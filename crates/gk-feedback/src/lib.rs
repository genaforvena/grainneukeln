//! Closed-loop Uxn feedback: the beat list the Python `cutter.beats` holds, and the density and feedback-byte measures
//! that drive the ROM. Shared by the CLI and the TUI preview.

pub mod beats;
pub mod uxn_feedback;
