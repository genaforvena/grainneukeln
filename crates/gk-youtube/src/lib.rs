//! Input classification, query parsing and the small formatters of Python `youtube/search.py`
//! (seam 9). Pure Rust. The ranking (`score`: `rank_entries`, `format_result_line`)
//! and `difflib` (the `SequenceMatcher` ratio it uses) are here. The HTTPS search and download
//! live in `native` (no external program).
//!
//! Each function is the Python function of the same name. The unit tests carry the cases of
//! `youtube/test_search.py` that pin them, so the expectations come from Python, not from this code.

pub mod difflib;
pub mod http;
pub mod native;
pub mod score;
pub use score::{
    channel_score, duration_score, entry_score, format_result_line, norm, rank_entries, similarity,
    title_score, variant_adjustment, Entry, Ranked,
};

/// Audio extensions that make a bare name a local path (Python `AUDIO_EXTS`).
pub const AUDIO_EXTS: &[&str] = &[
    "wav", "mp3", "flac", "ogg", "m4a", "aac", "opus", "wma", "aiff", "aif",
];

/// Downloads the audio of a YouTube URL with no external program (`native::download_audio`) into
/// `<output_dir>/downloads/`, named after the video title (or its id), and returns that file's path.
/// The container is the stream's own (`.m4a` or `.webm`), not Python's mp3: no encoder is needed to
/// fetch, and the decoder reads both.
pub fn download_native(
    url: &str,
    output_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let id = video_id_of(url).ok_or_else(|| format!("not a YouTube video URL: {url}"))?;
    let audio = native::download_audio(&id).map_err(|e| format!("download of {id} failed: {e}"))?;
    let ext = if audio.mime_type.starts_with("audio/webm") {
        "webm"
    } else {
        "m4a"
    };
    let stem: String = audio
        .title
        .unwrap_or_else(|| id.clone())
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(150)
        .collect();
    let dl_dir = output_dir.join("downloads");
    std::fs::create_dir_all(&dl_dir)
        .map_err(|e| format!("cannot create {}: {e}", dl_dir.display()))?;
    let path = dl_dir.join(format!("{}.{ext}", stem.trim()));
    std::fs::write(&path, &audio.bytes)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Python `is_url`: an `http://` or `https://` prefix after stripping whitespace.
pub fn is_url(value: &str) -> bool {
    let v = value.trim();
    v.starts_with("http://") || v.starts_with("https://")
}

/// Python `is_local_path`: a path prefix, or a name ending in an audio extension. Free text is not a path.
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

/// Python `parse_query`: split a free-text query into `(artist, title)`. Either may be `None`.
///
/// Whitespace runs collapse to one space first. Separators in priority order: ` - `, ` – `, ` — `,
/// ` − ` (first one present wins); ` + `; a `+` with no space before it; ` by ` (reversed, so the
/// text after it is the artist). With no separator the whole query is the title and the artist is `None`.
pub fn parse_query(q: &str) -> (Option<String>, Option<String>) {
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() {
        return (None, None);
    }
    for sep in [" - ", " – ", " — ", " − "] {
        if let Some((head, tail)) = q.split_once(sep) {
            return (Some(head.trim().to_string()), non_empty(tail.trim()));
        }
    }
    if let Some((head, tail)) = q.split_once(" + ") {
        return (Some(head.trim().to_string()), non_empty(tail.trim()));
    }
    if let Some((head, tail)) = q.split_once('+') {
        if !head.contains(' ') {
            return (Some(head.trim().to_string()), non_empty(tail.trim()));
        }
    }
    if let Some(start) = q.find(" by ") {
        let artist = q[start + 4..].trim().to_string();
        let title = q[..start].trim().to_string();
        return (Some(artist), Some(title));
    }
    (None, Some(q))
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// The video id of a YouTube URL: the `v` query value or a `/shorts/`, `/embed/` or `/live/` path
/// on a youtube.com (or youtube-nocookie.com) host, or the first path segment of a youtu.be URL.
/// Like Python's `parse_qs`, an empty `v` value is dropped and the first non-empty one wins.
pub fn video_id_of(url: &str) -> Option<String> {
    let (netloc, path, query) = split_url(url)?;
    let host = netloc.to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or(&host);
    let is_youtube = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com");
    if is_youtube {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "v" && !v.is_empty() {
                    return Some(percent_decode(v));
                }
            }
        }
        let mut segments = path.split('/').filter(|s| !s.is_empty());
        return match segments.next()? {
            "shorts" | "embed" | "live" => segments.next().map(str::to_string),
            _ => None,
        };
    }
    if host == "youtu.be" || host == "www.youtu.be" {
        return Some(
            path.split('/')
                .find(|s| !s.is_empty())
                .unwrap_or("")
                .to_string(),
        );
    }
    None
}

/// Python `_normalize_url`: `http…` stays, anything else is a bare video id and becomes its watch URL.
/// An empty input gives `None`.
pub fn normalize_url(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    if url.starts_with("http") {
        return Some(url.to_string());
    }
    Some(format!("https://www.youtube.com/watch?v={url}"))
}

/// Python `_format_duration`: `m:ss` from whole seconds (truncated); `None` prints `?`.
pub fn format_duration(seconds: Option<f64>) -> String {
    match seconds {
        None => "?".to_string(),
        Some(s) => {
            let total = s.trunc() as i64;
            format!("{}:{:02}", total / 60, total % 60)
        }
    }
}

/// Python `_format_views`: `—` for zero or missing, `1.2M`, `345K`, else the plain count.
pub fn format_views(n: Option<u64>) -> String {
    match n {
        None | Some(0) => "—".to_string(),
        Some(n) if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        Some(n) if n >= 1_000 => format!("{:.0}K", n as f64 / 1_000.0),
        Some(n) => n.to_string(),
    }
}

/// Split `scheme://netloc/path?query` into `(netloc, path, query)`; `None` when there is no `//`.
pub(crate) fn split_url(url: &str) -> Option<(&str, &str, &str)> {
    let rest = url.split_once("//")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let netloc = &rest[..end];
    let tail = &rest[end..];
    let tail = tail.split('#').next().unwrap_or("");
    let (path, query) = match tail.split_once('?') {
        Some((p, q)) => (p, q),
        None => (tail, ""),
    };
    Some((netloc, path, query))
}

/// Percent-decoding and `+` as space, as `parse_qs` does for values.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_query_matches_python_tests() {
        assert_eq!(
            parse_query("Radiohead - Karma Police"),
            (Some("Radiohead".into()), Some("Karma Police".into()))
        );
        assert_eq!(
            parse_query("Radiohead — Karma Police"),
            (Some("Radiohead".into()), Some("Karma Police".into()))
        );
        assert_eq!(
            parse_query("radiohead+karma police"),
            (Some("radiohead".into()), Some("karma police".into()))
        );
        assert_eq!(
            parse_query("radiohead + karma police"),
            (Some("radiohead".into()), Some("karma police".into()))
        );
        assert_eq!(
            parse_query("karma police by radiohead"),
            (Some("radiohead".into()), Some("karma police".into()))
        );
        assert_eq!(
            parse_query("karma police"),
            (None, Some("karma police".into()))
        );
        assert_eq!(parse_query(""), (None, None));
        assert_eq!(parse_query("   "), (None, None));
    }

    #[test]
    fn classification_matches_python_tests() {
        for u in [
            "http://x",
            "https://youtube.com/watch?v=abc",
            "https://youtu.be/abc",
        ] {
            assert!(is_url(u), "{u}");
        }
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
        for q in [
            "Radiohead Karma Police",
            "radiohead - karma police",
            "karma police",
            "radiohead+karma police",
        ] {
            assert!(!is_url(q), "{q}");
            assert!(!is_local_path(q), "{q}");
        }
    }

    #[test]
    fn video_id_reads_watch_and_short_links() {
        assert_eq!(
            video_id_of("https://www.youtube.com/watch?v=abc123&t=5").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            video_id_of("https://youtu.be/abc123?si=x").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            video_id_of("https://www.youtube.com/watch?v=").as_deref(),
            None
        );
        assert_eq!(video_id_of("https://soundcloud.com/a/b"), None);
    }

    #[test]
    fn video_id_reads_shorts_embed_live_and_trailing_slash() {
        for url in [
            "https://www.youtube.com/shorts/abc123",
            "https://www.youtube.com/shorts/abc123?feature=share",
            "https://youtube.com/shorts/abc123/",
            "https://www.youtube.com/embed/abc123",
            "https://www.youtube-nocookie.com/embed/abc123",
            "https://www.youtube.com/live/abc123?si=x",
            "https://music.youtube.com/shorts/abc123",
            "https://youtu.be/abc123/",
            "https://youtu.be/abc123/extra",
            "https://www.youtu.be/abc123",
        ] {
            assert_eq!(video_id_of(url).as_deref(), Some("abc123"), "{url}");
        }
        assert_eq!(video_id_of("https://www.youtube.com/shorts/"), None);
        assert_eq!(video_id_of("https://notyoutube.com/watch?v=abc123"), None);
        assert_eq!(
            video_id_of("https://youtube.com.evil.test/watch?v=abc123"),
            None
        );
    }

    #[test]
    fn normalize_url_adds_watch_prefix_to_bare_ids() {
        assert_eq!(
            normalize_url("abc123").as_deref(),
            Some("https://www.youtube.com/watch?v=abc123")
        );
        assert_eq!(normalize_url("https://x/y").as_deref(), Some("https://x/y"));
        assert_eq!(normalize_url(""), None);
    }

    #[test]
    fn formatters_match_python() {
        assert_eq!(format_duration(None), "?");
        assert_eq!(format_duration(Some(253.9)), "4:13");
        assert_eq!(format_views(None), "—");
        assert_eq!(format_views(Some(0)), "—");
        assert_eq!(format_views(Some(999)), "999");
        assert_eq!(format_views(Some(12_345)), "12K");
        assert_eq!(format_views(Some(1_250_000)), "1.2M");
    }
}
