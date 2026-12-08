//! The source panel's search picker as a headless model (Python `tui/widgets/source_panel.py`: `_search`,
//! `_show_results`, `_hide_results`, `on_option_list_option_selected`).
//!
//! Python behaviour kept on purpose:
//! - A free-text source is a YouTube search for `PICK_N` results. The first result is highlighted, so one Enter on the
//!   picker loads it; Up and Down move the highlight.
//! - Each row is `gk_youtube::format_result_line` with its 1-based number.
//! - Enter on a highlighted row loads its URL through the same path as a pasted URL, and the picker closes.
//! - No results hide the picker and say so; a failed search says `Search failed: …`.
//!
//! The search itself is injected (`SourceSearcher`), as the loader is: a headless test passes a fake, and the TUI binary
//! passes `gk_youtube::native::search`.

use gk_youtube::{score::format_result_line, Ranked};

/// How many results a search asks for (Python `_search` passes 12).
pub const PICK_N: usize = 12;

/// The injected search: the query and how many results to ask for.
pub type SourceSearcher = fn(&str, usize) -> Result<Vec<Ranked>, String>;

/// The search picker: the results of the last search, the highlighted row, and whether the picker has focus (Enter
/// picks) or the source input does (Enter searches again).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourcePicker {
    results: Vec<Ranked>,
    cursor: usize,
    /// The query the results answer.
    pub query: String,
    /// True after a search shows results; typing in the source input gives the focus back to the input.
    pub focused: bool,
}

impl SourcePicker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `_show_results`: replace the results and highlight the first row. No results hide the picker.
    pub fn show(&mut self, query: &str, results: Vec<Ranked>) {
        self.query = query.to_string();
        self.cursor = 0;
        self.focused = !results.is_empty();
        self.results = results;
    }

    /// Python `_hide_results`: clear the rows and drop the focus.
    pub fn hide(&mut self) {
        self.results.clear();
        self.cursor = 0;
        self.focused = false;
    }

    /// Whether the picker is on screen (it has rows).
    pub fn visible(&self) -> bool {
        !self.results.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Up and Down: move the highlight within the rows and give the picker the focus.
    pub fn move_cursor(&mut self, delta: isize) {
        if self.results.is_empty() {
            return;
        }
        let last = self.results.len() as isize - 1;
        self.cursor = (self.cursor as isize + delta).clamp(0, last) as usize;
        self.focused = true;
    }

    /// The URL Enter would load: the highlighted row, when the picker has the focus.
    pub fn picked_url(&self) -> Option<&str> {
        if !self.focused {
            return None;
        }
        self.results.get(self.cursor).map(|r| r.url.as_str())
    }

    /// The rows as the picker draws them, numbered from 1.
    pub fn rows(&self) -> Vec<String> {
        self.results
            .iter()
            .enumerate()
            .map(|(i, r)| format_result_line(r, Some(i + 1)))
            .collect()
    }

    /// The status line after a search with results (Python `_show_results`).
    pub fn results_status(&self) -> String {
        format!(
            "{} results for “{}” — Enter loads #1 · ↑↓ to pick · retype to refine",
            self.results.len(),
            self.query
        )
    }
}

/// The search-failure status (Python `_on_search_error`).
pub fn failed_status(reason: &str) -> String {
    format!("Search failed: {reason}")
}

/// The no-results status (Python `_show_results` with an empty list).
pub fn no_results_status(query: &str) -> String {
    format!("No YouTube results for “{query}” — retype to refine")
}

/// The searcher used when none is wired (a test model, or a TUI built without yt-dlp).
pub fn no_searcher(_: &str, _: usize) -> Result<Vec<Ranked>, String> {
    Err("no YouTube search is wired into this TUI".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked(url: &str, title: &str) -> Ranked {
        Ranked {
            url: url.to_string(),
            title: title.to_string(),
            channel: "chan".to_string(),
            duration: Some(61.0),
            view_count: None,
            score: 1.0,
            rank: 1,
        }
    }

    #[test]
    fn results_show_highlight_the_first_row_and_enter_picks_it() {
        let mut picker = SourcePicker::new();
        picker.show(
            "miles",
            vec![ranked("https://a", "So What"), ranked("https://b", "Blue")],
        );
        assert!(picker.visible());
        assert!(picker.focused);
        assert_eq!(picker.picked_url(), Some("https://a"));
        assert_eq!(picker.cursor(), 0);
        assert_eq!(
            picker.results_status(),
            "2 results for “miles” — Enter loads #1 · ↑↓ to pick · retype to refine"
        );
        assert_eq!(picker.rows().len(), 2);
        assert!(picker.rows()[0].contains("So What"));
    }

    #[test]
    fn down_moves_the_highlight_and_clamps_at_the_last_row() {
        let mut picker = SourcePicker::new();
        picker.show(
            "q",
            vec![ranked("https://a", "a"), ranked("https://b", "b")],
        );
        picker.move_cursor(1);
        assert_eq!(picker.picked_url(), Some("https://b"));
        picker.move_cursor(5);
        assert_eq!(picker.cursor(), 1);
        picker.move_cursor(-9);
        assert_eq!(picker.cursor(), 0);
    }

    #[test]
    fn no_pick_when_the_input_has_the_focus_and_hide_clears_the_rows() {
        let mut picker = SourcePicker::new();
        picker.show("q", vec![ranked("https://a", "a")]);
        picker.focused = false;
        assert_eq!(picker.picked_url(), None);
        picker.hide();
        assert!(!picker.visible());
        assert!(picker.rows().is_empty());
    }

    #[test]
    fn an_empty_result_hides_the_picker() {
        let mut picker = SourcePicker::new();
        picker.show("nothing", Vec::new());
        assert!(!picker.visible());
        assert_eq!(
            no_results_status("nothing"),
            "No YouTube results for “nothing” — retype to refine"
        );
        assert_eq!(failed_status("boom"), "Search failed: boom");
    }

    #[test]
    fn the_default_searcher_says_no_search_is_wired() {
        assert_eq!(
            no_searcher("x", PICK_N).unwrap_err(),
            "no YouTube search is wired into this TUI"
        );
    }
}
