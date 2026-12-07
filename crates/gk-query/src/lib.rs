//! Classify a source string and split a free-text query, as Python `youtube/search.py`
//! (`is_url`, `is_local_path`, `parse_query`). No network: these are the deterministic parts.

pub mod ranking;
pub mod similarity;

/// Audio extensions that make a bare string a local path (Python `AUDIO_EXTS`).
pub const AUDIO_EXTS: [&str; 10] = [
    "wav", "mp3", "flac", "ogg", "m4a", "aac", "opus", "wma", "aiff", "aif",
];

/// Python `is_url`: an `http://` or `https://` prefix after stripping whitespace.
pub fn is_url(value: &str) -> bool {
    let v = value.trim();
    v.starts_with("http://") || v.starts_with("https://")
}

/// Python `is_local_path`: conservative, so "Radiohead Karma Police" stays a query. True for a
/// path prefix (`/`, `./`, `../`, `~/`) or a known audio extension, case-insensitively.
pub fn is_local_path(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() {
        return false;
    }
    if ["/", "./", "../", "~/"].iter().any(|p| v.starts_with(p)) {
        return true;
    }
    let low = v.to_lowercase();
    AUDIO_EXTS
        .iter()
        .any(|ext| low.ends_with(&format!(".{ext}")))
}

/// Python `parse_query`: split a free-text query into `(artist, title)`; either may be `None`.
/// Separators in priority order: ` - `, the en/em/minus dashes, ` + `, a bare `+` (when no space
/// precedes it), then ` by ` reversed. With no separator the whole string is the title.
/// Whitespace runs collapse to one space first, as Python's `re.sub(r"\s+", " ")` does.
pub fn parse_query(q: &str) -> (Option<String>, Option<String>) {
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() {
        return (None, None);
    }
    for sep in [" - ", " – ", " — ", " − "] {
        if let Some((head, tail)) = q.split_once(sep) {
            return (non_empty(head.trim()), non_empty(tail.trim()));
        }
    }
    if let Some((head, tail)) = q.split_once(" + ") {
        return (non_empty(head.trim()), non_empty(tail.trim()));
    }
    if let Some((head, tail)) = q.split_once('+') {
        if !head.contains(' ') {
            return (non_empty(head.trim()), non_empty(tail.trim()));
        }
    }
    if let Some(pos) = q.find(" by ") {
        let artist = q[pos + 4..].trim();
        let title = q[..pos].trim();
        return (Some(artist.to_string()), non_empty(title));
    }
    (None, Some(q))
}

/// Python `_format_duration`: `m:ss` from whole seconds (truncated), `?` when unknown.
pub fn format_duration(seconds: Option<f64>) -> String {
    match seconds {
        None => "?".to_string(),
        Some(sec) => {
            let total = sec.trunc() as i64;
            format!("{}:{:02}", total / 60, total % 60)
        }
    }
}

/// Python `_format_views`: `—` for none or zero, `1.2M` from a million, `12K` from a thousand
/// (rounded half to even, as Python's `:.0f`), else the count.
pub fn format_views(n: Option<u64>) -> String {
    match n {
        None | Some(0) => "—".to_string(),
        Some(n) if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        Some(n) if n >= 1_000 => format!("{:.0}K", n as f64 / 1_000.0),
        Some(n) => n.to_string(),
    }
}

/// Python `format_result_line`: the title, then a second line with channel, duration and views.
/// `idx` (1-based) is right-aligned in two columns when given.
pub fn format_result_line(
    title: &str,
    channel: &str,
    duration: Option<f64>,
    views: Option<u64>,
    idx: Option<usize>,
) -> String {
    let n = match idx {
        Some(i) => format!("{i:>2}. "),
        None => String::new(),
    };
    format!(
        "{n}{title}\n      {channel} · {} · {} views",
        format_duration(duration),
        format_views(views)
    )
}

/// Python `strip() or None`: an empty part is absent, not the empty string.
fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(a: &str, b: &str) -> (Option<String>, Option<String>) {
        (Some(a.to_string()), Some(b.to_string()))
    }

    #[test]
    fn parse_query_matches_python_cases() {
        assert_eq!(
            parse_query("Radiohead - Karma Police"),
            s("Radiohead", "Karma Police")
        );
        assert_eq!(
            parse_query("Radiohead — Karma Police"),
            s("Radiohead", "Karma Police")
        );
        assert_eq!(
            parse_query("radiohead+karma police"),
            s("radiohead", "karma police")
        );
        assert_eq!(
            parse_query("radiohead + karma police"),
            s("radiohead", "karma police")
        );
        assert_eq!(
            parse_query("karma police by radiohead"),
            s("radiohead", "karma police")
        );
        // No separator: the whole string is the title, no artist.
        assert_eq!(
            parse_query("karma police"),
            (None, Some("karma police".to_string()))
        );
        assert_eq!(parse_query(""), (None, None));
        assert_eq!(parse_query("   "), (None, None));
    }

    #[test]
    fn parse_query_trailing_separator_is_not_a_split() {
        // Python strips the query first, so "Radiohead - " becomes "Radiohead -" with no " - " in it.
        assert_eq!(
            parse_query("Radiohead - "),
            (None, Some("Radiohead -".to_string()))
        );
        assert_eq!(parse_query("Radiohead - x"), s("Radiohead", "x"));
    }

    #[test]
    fn result_formatters_match_python_outputs() {
        // Outputs captured from youtube/search.py (_format_duration, _format_views,
        // format_result_line) with yt_dlp stubbed out; 1500 and 2500 round half to even.
        assert_eq!(format_duration(None), "?");
        assert_eq!(format_duration(Some(240.9)), "4:00");
        assert_eq!(format_duration(Some(3600.0)), "60:00");
        assert_eq!(format_duration(Some(12345.6)), "205:45");
        assert_eq!(format_views(None), "—");
        assert_eq!(format_views(Some(0)), "—");
        assert_eq!(format_views(Some(1499)), "1K");
        assert_eq!(format_views(Some(1500)), "2K");
        assert_eq!(format_views(Some(2500)), "2K");
        assert_eq!(format_views(Some(999_999)), "1000K");
        assert_eq!(format_views(Some(1_049_999)), "1.0M");
        assert_eq!(format_views(Some(1_050_000)), "1.1M");
        assert_eq!(format_views(Some(12_345_678)), "12.3M");
        assert_eq!(
            format_result_line(
                "Karma Police",
                "Radiohead - Topic",
                Some(264.2),
                Some(1_500_000),
                Some(3)
            ),
            " 3. Karma Police\n      Radiohead - Topic · 4:24 · 1.5M views"
        );
        assert_eq!(
            format_result_line(
                "Karma Police",
                "Radiohead - Topic",
                Some(264.2),
                Some(1_500_000),
                None
            ),
            "Karma Police\n      Radiohead - Topic · 4:24 · 1.5M views"
        );
        assert_eq!(
            format_result_line("x", "c", None, None, Some(12)),
            "12. x\n      c · ? · — views"
        );
    }

    #[test]
    fn urls_are_detected() {
        for u in [
            "http://x",
            "https://youtube.com/watch?v=abc",
            "https://youtu.be/abc",
        ] {
            assert!(is_url(u), "{u}");
        }
    }

    #[test]
    fn paths_are_detected() {
        for p in [
            "/tmp/x.wav",
            "./audio.mp3",
            "../music/song.flac",
            "~/song.m4a",
            "song.ogg",
            "C:/x.mp3",
        ] {
            assert!(is_local_path(p), "{p}");
        }
    }

    #[test]
    fn free_text_is_not_a_url_or_path() {
        for q in [
            "Radiohead Karma Police",
            "radiohead - karma police",
            "karma police",
            "radiohead+karma police",
        ] {
            assert!(!is_url(q), "{q}");
            assert!(!is_local_path(q), "{q}");
        }
        assert!(!is_local_path(""));
    }
}
