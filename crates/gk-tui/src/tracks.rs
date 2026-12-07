//! The bands panel's model (Python `tui/widgets/tracks_panel.py`): the list of tracks, each a band the grinder renders
//! in parallel, and the edits the panel makes to it. Pure: no widgets, so a headless test can drive it.
//!
//! Python behaviour kept on purpose:
//! - A new track is a real band (`0..15000`, filtered) unless it is the first track, which is raw. Adding a second raw
//!   row would just sum the same full-range material onto itself.
//! - Naming a band (Set, or `c lo,hi` on the amc bar) switches that row to the filter. A raw band is the CLI's default
//!   and skips the filter entirely, so the `filter` column says which one a grind is paying for.
//! - Editing the Hz band keeps the row's A/B source tag. Toggling the tag does not reset the band.
//! - The list never goes below one track.

use crate::params::py_digits;
use crate::session::TrackSpec;

/// The bands panel: the tracks, the selected row and the status line the panel shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TracksPanel {
    tracks: Vec<TrackSpec>,
    cursor: usize,
    /// What the last edit said (`status_text` in Python). Empty until an edit.
    pub status: String,
}

impl TracksPanel {
    pub fn new(tracks: Vec<TrackSpec>) -> Self {
        Self {
            tracks,
            cursor: 0,
            status: String::new(),
        }
    }

    pub fn tracks(&self) -> &[TrackSpec] {
        &self.tracks
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Python `set_tracks`: replace the whole list (the amc bar does this). An empty list becomes the default raw track.
    pub fn set_tracks(&mut self, tracks: Vec<TrackSpec>) {
        self.tracks = if tracks.is_empty() {
            vec![TrackSpec {
                low: 0,
                high: 15000,
                source2: false,
                bypass: true,
            }]
        } else {
            tracks
        };
        self.clamp_cursor();
    }

    /// Move the selection, as the DataTable's row cursor does. Clamped to the rows that exist.
    pub fn move_cursor(&mut self, row: usize) {
        self.cursor = row;
        self.clamp_cursor();
    }

    /// Python `add_track`: the first track is raw, any later one is a real band.
    pub fn add_track(&mut self) {
        let bypass = self.tracks.is_empty();
        self.tracks.push(TrackSpec {
            low: 0,
            high: 15000,
            source2: false,
            bypass,
        });
    }

    /// Python `remove_selected`: drops the selected row, but never the last one.
    pub fn remove_selected(&mut self) {
        if self.tracks.len() <= 1 {
            return;
        }
        if self.cursor < self.tracks.len() {
            self.tracks.remove(self.cursor);
            self.clamp_cursor();
        }
    }

    /// Python `set_selected_range`: name the band on the selected row. Naming a band turns the filter on; the A/B tag
    /// stays as it was.
    pub fn set_selected_range(&mut self, low: i64, high: i64) {
        if let Some(t) = self.tracks.get_mut(self.cursor) {
            *t = TrackSpec {
                low,
                high,
                source2: t.source2,
                bypass: false,
            };
        }
    }

    /// Python `_apply_edit`: the low and high inputs as typed. Whole numbers (Python `int()`, so `1_000` is fine), and
    /// `0 <= low < high`. A refused edit keeps the old band and says why in `status`.
    pub fn apply_edit(&mut self, low_text: &str, high_text: &str) {
        let (low, high) = match (
            py_digits(low_text.trim()).parse::<i64>(),
            py_digits(high_text.trim()).parse::<i64>(),
        ) {
            (Ok(l), Ok(h)) => (l, h),
            _ => {
                self.status = "Band needs whole numbers (Hz)".to_string();
                return;
            }
        };
        if !(0 <= low && low < high) {
            self.status = format!("Invalid band: need 0 ≤ low < high (got {low}..{high})");
            return;
        }
        self.set_selected_range(low, high);
        self.status = format!("Set band → {low}..{high} Hz (filtered — press b for raw)");
    }

    /// Python `toggle_selected_source`: flip the selected row between A and B.
    pub fn toggle_selected_source(&mut self) {
        if let Some(t) = self.tracks.get_mut(self.cursor) {
            t.source2 = !t.source2;
            let tag = if t.source2 { "B" } else { "A" };
            self.status = format!("Track {} source → {tag}", self.cursor + 1);
        }
    }

    /// Python `toggle_selected_bypass`: flip the selected row between the filter and RAW.
    pub fn toggle_selected_bypass(&mut self) {
        if let Some(t) = self.tracks.get_mut(self.cursor) {
            t.bypass = !t.bypass;
            self.status = if t.bypass {
                format!(
                    "Track {} → RAW pass-through (fast, band ignored)",
                    self.cursor + 1
                )
            } else {
                format!("Track {} → band-pass filter (slow)", self.cursor + 1)
            };
        }
    }

    /// The five cells of one row, as the DataTable shows them: `#`, low Hz, high Hz, `src`, `filter`.
    pub fn row(&self, i: usize) -> [String; 5] {
        let t = &self.tracks[i];
        [
            (i + 1).to_string(),
            t.low.to_string(),
            t.high.to_string(),
            if t.source2 { "B" } else { "A" }.to_string(),
            if t.bypass { "raw" } else { "band" }.to_string(),
        ]
    }

    /// The panel's border title (Python `_refresh`): the track count, and how many rows pay for the filter.
    pub fn border_title(&self) -> String {
        let filtered = self.tracks.iter().filter(|t| !t.bypass).count();
        let cost = if filtered == 0 {
            String::new()
        } else {
            format!(" · {filtered} filtered (slow)")
        };
        format!("◈ 4 · bands ({}){cost}", self.tracks.len())
    }

    fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.tracks.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one() -> TracksPanel {
        TracksPanel::new(vec![TrackSpec {
            low: 0,
            high: 15000,
            source2: false,
            bypass: false,
        }])
    }

    #[test]
    fn add_and_remove_and_never_below_one() {
        // Python test_add_and_remove and test_never_below_one.
        let mut p = one();
        p.add_track();
        assert_eq!(p.tracks().len(), 2);
        p.remove_selected();
        assert_eq!(p.tracks().len(), 1);
        p.remove_selected();
        assert_eq!(p.tracks().len(), 1, "floor at one track");
    }

    #[test]
    fn a_new_track_after_the_first_is_a_band_and_the_first_is_raw() {
        let mut p = TracksPanel::new(Vec::new());
        p.add_track();
        assert!(p.tracks()[0].bypass, "the first track is raw");
        p.add_track();
        assert!(!p.tracks()[1].bypass, "a later track is a band");
        assert!(!p.tracks()[1].source2, "new track defaults to source A");
    }

    #[test]
    fn edit_range_names_a_band_and_keeps_the_source_tag() {
        // Python test_edit_range and test_band_edit_preserves_source_toggle.
        let mut p = one();
        p.toggle_selected_source();
        p.set_selected_range(200, 400);
        assert_eq!((p.tracks()[0].low, p.tracks()[0].high), (200, 400));
        assert!(!p.tracks()[0].bypass, "naming a band turns the filter on");
        assert!(
            p.tracks()[0].source2,
            "band edit must not reset the A/B tag"
        );
        assert_eq!(p.row(0)[3], "B");
    }

    #[test]
    fn set_applies_a_valid_band_and_refuses_an_invalid_one() {
        // Python test_band_edit_ui_applies_to_selected_row and test_band_edit_rejects_invalid_range.
        let mut p = one();
        p.apply_edit("300", "1200");
        assert_eq!((p.tracks()[0].low, p.tracks()[0].high), (300, 1200));
        assert_eq!(
            p.status,
            "Set band → 300..1200 Hz (filtered — press b for raw)"
        );

        p.apply_edit("5000", "100");
        assert_eq!((p.tracks()[0].low, p.tracks()[0].high), (300, 1200));
        assert!(p.status.to_lowercase().contains("invalid"));

        p.apply_edit("x", "100");
        assert_eq!(p.status, "Band needs whole numbers (Hz)");
        p.apply_edit("1_000", "2_000");
        assert_eq!((p.tracks()[0].low, p.tracks()[0].high), (1000, 2000));
    }

    #[test]
    fn source_toggle_twice_returns_to_a_and_the_row_says_so() {
        // Python test_toggle_source_flips_selected_row and test_toggle_source_twice_returns_to_a.
        let mut p = one();
        p.toggle_selected_source();
        assert_eq!(p.row(0)[3], "B");
        assert_eq!(p.status, "Track 1 source → B");
        p.toggle_selected_source();
        assert_eq!(p.row(0)[3], "A");
    }

    #[test]
    fn bypass_toggle_and_the_filter_column_and_title() {
        let mut p = one();
        assert_eq!(p.row(0)[4], "band");
        assert_eq!(p.border_title(), "◈ 4 · bands (1) · 1 filtered (slow)");
        p.toggle_selected_bypass();
        assert_eq!(p.row(0)[4], "raw");
        assert_eq!(p.status, "Track 1 → RAW pass-through (fast, band ignored)");
        assert_eq!(p.border_title(), "◈ 4 · bands (1)");
    }

    #[test]
    fn set_tracks_with_nothing_gives_the_default_raw_track() {
        let mut p = one();
        p.add_track();
        p.move_cursor(1);
        p.set_tracks(Vec::new());
        assert_eq!(p.tracks().len(), 1);
        assert!(p.tracks()[0].bypass);
        assert_eq!(p.cursor(), 0, "the cursor follows the list down");
    }
}
