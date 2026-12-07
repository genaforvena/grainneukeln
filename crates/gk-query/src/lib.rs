//! Classify a source string and split a free-text query, as Python `youtube/search.py`
//! (`is_url`, `is_local_path`, `parse_query`). No network: these are the deterministic parts.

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
