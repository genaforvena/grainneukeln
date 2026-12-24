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

/// Downloads the audio of a URL with no external program into `<output_dir>/downloads/` and returns
/// the file's path. A YouTube URL uses the native player API (`native::download_audio`), named after
/// the video title (or its id) and kept in the stream's own container (`.m4a` or `.webm`; no encoder
/// is needed to fetch, and the decoder reads both). Any other `http(s)://` URL is fetched directly as
/// an audio file: the name comes from the URL's last path segment (decoded, sanitised) and, when that
/// has no audio extension, from the container's magic bytes; an HTML page is refused, not saved.
pub fn download_native(
    url: &str,
    output_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    if let Some(id) = video_id_of(url) {
        return download_youtube(&id, output_dir);
    }
    let netloc = split_url(url).map(|(h, _, _)| h).unwrap_or("");
    let host = netloc.to_ascii_lowercase();
    if is_youtube_host(host.split(':').next().unwrap_or(&host)) {
        return Err(format!("not a YouTube video URL: {url}"));
    }
    let body = http::get_bytes(url, "grainneukeln")
        .map_err(|e| format!("download from {netloc} failed: {e}"))?;
    let name = direct_file_name(url, &body)
        .map_err(|why| format!("download from {netloc} failed: {why}"))?;
    let dl_dir = output_dir.join("downloads");
    std::fs::create_dir_all(&dl_dir)
        .map_err(|e| format!("cannot create {}: {e}", dl_dir.display()))?;
    let path = dl_dir.join(name);
    std::fs::write(&path, &body).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

fn download_youtube(id: &str, output_dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let audio = native::download_audio(id).map_err(|e| format!("download of {id} failed: {e}"))?;
    let ext = if audio.mime_type.starts_with("audio/webm") {
        "webm"
    } else {
        "m4a"
    };
    let stem = clean_download_stem(&audio.title.unwrap_or_else(|| id.to_string()));
    let dl_dir = output_dir.join("downloads");
    std::fs::create_dir_all(&dl_dir)
        .map_err(|e| format!("cannot create {}: {e}", dl_dir.display()))?;
    let path = dl_dir.join(format!("{}.{ext}", stem.trim()));
    std::fs::write(&path, &audio.bytes)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Hosts handled as YouTube (yt-dlp's YouTube extractor in the reference).
fn is_youtube_host(host: &str) -> bool {
    host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
        || host == "youtu.be"
        || host == "www.youtu.be"
}

/// Extensions the decoder reads by name (`gk-audio` picks the decoder from the extension), plus
/// `.oga` (Ogg audio). Must match the accepted source formats: a URL naming one of them keeps
/// that name, and one naming an undecodable format such as `.wma` is sniffed/refused instead.
const DOWNLOAD_EXTS: &[&str] = &[
    "wav", "w64", "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "webm", "aiff", "aif", "aifc",
];

/// Wave64 header GUIDs: the `riff` GUID, then a u64 total size, then the `wave` GUID at byte 24.
const W64_RIFF_GUID: [u8; 16] = [
    b'r', b'i', b'f', b'f', 0x2e, 0x91, 0xcf, 0x11, 0xa5, 0xd6, 0x28, 0xdb, 0x04, 0xc1, 0x00, 0x00,
];
const W64_WAVE_GUID: [u8; 16] = [
    b'w', b'a', b'v', b'e', 0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
];
/// ASF/WMA header GUID (`30 26 B2 75 ...`); gk has no WMA decoder, so a WMA body is refused.
const ASF_GUID: [u8; 16] = [
    0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00, 0x62, 0xce, 0x6c,
];

/// The source-format family an accepted extension names, so `.ogg`/`.oga`/`.opus` and
/// `.aif`/`.aifc`/`.aiff` compare equal while a mismatched container (a `.mp3` URL serving FLAC)
/// is caught by the body's magic bytes.
fn ext_family(ext: &str) -> &'static str {
    match ext {
        "wav" => "wav",
        "w64" => "w64",
        "aiff" | "aif" | "aifc" => "aiff",
        "mp3" => "mp3",
        "ogg" | "oga" | "opus" => "ogg",
        "flac" => "flac",
        "m4a" => "m4a",
        "aac" => "aac",
        "webm" => "webm",
        _ => "other",
    }
}

/// The byte offset after a leading ID3v2 tag (`ID3` magic, syncsafe size, optional 10-byte footer).
fn id3v2_end(body: &[u8]) -> Option<usize> {
    if body.len() < 10 || &body[..3] != b"ID3" {
        return None;
    }
    let size = ((body[6] as usize & 0x7f) << 21)
        | ((body[7] as usize & 0x7f) << 14)
        | ((body[8] as usize & 0x7f) << 7)
        | (body[9] as usize & 0x7f);
    let footer = if body[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

/// Percent-decoding for a URL path (unlike a query value, `+` stays a plus).
fn decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The longest prefix of `s` that is at most `max_bytes` UTF-8 bytes, never splitting a character.
/// File names must stay under the 255-byte limit on Linux/macOS even when every char is 4 bytes.
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The YouTube title stem used for the saved file: host-unsafe and control characters become `_`,
/// the name is bounded to 150 UTF-8 bytes, and outer whitespace is trimmed.
fn clean_download_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    truncate_utf8_bytes(cleaned.trim(), 150).trim().to_string()
}

/// The file name for a direct URL download: the URL's last path segment (percent-decoded, host
/// separators and control characters replaced) when it carries an audio extension, otherwise that
/// stem plus the extension sniffed from the body's magic bytes. An HTML body is refused whatever
/// the URL path says, and a body with no audio extension and no recognised magic bytes is an error
/// naming what was found; it is never saved under a misleading name.
fn direct_file_name(url: &str, body: &[u8]) -> Result<String, String> {
    if looks_like_html(body) {
        return Err("the URL returned an HTML page, not an audio file".to_string());
    }
    if body.starts_with(&ASF_GUID) {
        return Err("the URL returned WMA/ASF audio, which gk cannot decode; convert it to .wav, .mp3, .m4a, .flac or .ogg first".to_string());
    }
    let path = split_url(url).map(|(_, p, _)| p).unwrap_or("");
    let raw = path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("");
    let decoded = decode_path(raw);
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if "/\\:*?\"<>|".contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect()
    };
    let (stem, url_ext) = match decoded.rsplit_once('.') {
        Some((s, e))
            if !s.is_empty()
                && DOWNLOAD_EXTS
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(e.trim())) =>
        {
            (s.to_string(), Some(e.trim().to_ascii_lowercase()))
        }
        _ => (decoded.clone(), None),
    };
    let sniffed = sniff_audio_ext(body);
    let extension = match url_ext {
        // The URL extension is what the user sees, but the container magic is authoritative: a
        // `.mp3` link serving FLAC (or an `ogg` link serving WebM) is saved under the real
        // container, since the decoder picks by extension (identical-name families such as
        // `.aifc`/`.aiff` or `.opus`/`.ogg` keep the URL's extension).
        Some(e) => match sniffed {
            Some(s) if ext_family(s) != ext_family(&e) => s.to_string(),
            _ => e,
        },
        None => sniffed
            .ok_or_else(|| {
                "the URL returned no recognised audio (save it with an audio extension, or give a direct audio URL)"
                    .to_string()
            })?
            .to_string(),
    };
    let cleaned = clean(stem.trim());
    let stem = truncate_utf8_bytes(cleaned.trim(), 150);
    let stem = if stem.is_empty() { "download" } else { stem };
    Ok(format!("{}.{}", stem, extension))
}

fn sniff_audio_ext(body: &[u8]) -> Option<&'static str> {
    // A leading ID3v2 tag can sit on MP3 as well as FLAC/WAV/Ogg; sniff the container after it.
    let mut body = body;
    let mut had_id3 = false;
    while body.starts_with(b"ID3") {
        had_id3 = true;
        match id3v2_end(body) {
            Some(end) if end < body.len() => body = &body[end..],
            _ => return Some("mp3"),
        }
    }
    let sniffed = sniff_container(body);
    if sniffed.is_some() {
        return sniffed;
    }
    had_id3.then_some("mp3")
}

fn sniff_container(body: &[u8]) -> Option<&'static str> {
    if body.starts_with(b"RIFF") && body.get(8..12) == Some(b"WAVE") {
        return Some("wav");
    }
    if body.starts_with(&W64_RIFF_GUID) && body.get(24..40) == Some(&W64_WAVE_GUID) {
        return Some("w64");
    }
    if body.starts_with(b"fLaC") {
        return Some("flac");
    }
    if body.starts_with(b"OggS") {
        return Some(
            if body[..body.len().min(64)]
                .windows(8)
                .any(|w| w == b"OpusHead")
            {
                "opus"
            } else {
                "ogg"
            },
        );
    }
    // ADTS AAC and MPEG audio both start with an 0xFFF frame sync; MPEG audio sets a non-zero
    // layer (bits 2..1), ADTS sets layer 00 and carries the syncword in the top 12 bits.
    if body.len() >= 2 && body[0] == 0xFF && body[1] & 0xF6 == 0xF0 {
        return Some("aac");
    }
    if body.len() >= 2 && body[0] == 0xFF && body[1] & 0xE0 == 0xE0 && body[1] & 0x06 != 0 {
        return Some("mp3");
    }
    if body.get(4..8) == Some(b"ftyp") {
        return Some("m4a");
    }
    if body.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("webm");
    }
    if body.starts_with(b"FORM")
        && body
            .get(8..12)
            .is_some_and(|t| t == b"AIFF" || t == b"AIFC")
    {
        return Some("aiff");
    }
    None
}

fn looks_like_html(body: &[u8]) -> bool {
    let head = &body[..body.len().min(512)];
    let text = String::from_utf8_lossy(head);
    // A BOM or leading whitespace can precede the markup; no supported audio container starts with `<`.
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    text.starts_with('<')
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
    fn direct_urls_name_from_path_or_magic_and_refuse_html() {
        assert_eq!(
            direct_file_name("https://example.com/a/b/My%20Song.MP3?x=1", b"junk").unwrap(),
            "My Song.mp3"
        );
        assert_eq!(
            direct_file_name(
                "https://example.com/stream/42",
                b"RIFF\x24\x00\x00\x00WAVEfmt "
            )
            .unwrap(),
            "42.wav"
        );
        assert_eq!(
            direct_file_name(
                "https://example.com/",
                b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00OpusHead"
            )
            .unwrap(),
            "download.opus"
        );
        assert_eq!(
            direct_file_name("https://example.com/x.mp3?token=a/b", b"").unwrap(),
            "x.mp3"
        );
        let html = direct_file_name("https://example.com/song", b"<!DOCTYPE html><html></html>")
            .unwrap_err();
        assert!(html.contains("HTML page"), "{html}");
        let html_at_ext = direct_file_name(
            "https://example.com/song.wav",
            b"<!DOCTYPE html><html></html>",
        )
        .unwrap_err();
        assert!(html_at_ext.contains("HTML page"), "{html_at_ext}");
        for body in [
            &b"\xef\xbb\xbf<!DOCTYPE html><html></html>"[..],
            &b"<!-- comment --><html><body>hi</body></html>"[..],
            &b"  \n<head><title>x</title></head>"[..],
        ] {
            let err = direct_file_name("https://example.com/song.wav", body).unwrap_err();
            assert!(err.contains("HTML page"), "{body:?}: {err}");
        }
        let junk = direct_file_name("https://example.com/song", b"not audio").unwrap_err();
        assert!(junk.contains("no recognised audio"), "{junk}");
    }

    #[test]
    fn direct_urls_keep_w64_and_aifc_and_refuse_wma() {
        // Wave64 magic: `riff` GUID, u64 size, then the `wave` GUID at byte 24.
        let mut w64 = W64_RIFF_GUID.to_vec();
        w64.extend_from_slice(&[0u8; 8]);
        w64.extend_from_slice(&W64_WAVE_GUID);
        assert_eq!(
            direct_file_name("https://example.com/song.w64", b"junk").unwrap(),
            "song.w64"
        );
        assert_eq!(
            direct_file_name("https://example.com/stream", &w64).unwrap(),
            "stream.w64"
        );
        assert_eq!(
            direct_file_name("https://example.com/song.aifc", b"junk").unwrap(),
            "song.aifc"
        );
        let aifc = b"FORM\x00\x00\x00\x04AIFCCOMM";
        assert_eq!(
            direct_file_name("https://example.com/stream", aifc).unwrap(),
            "stream.aiff"
        );
        // WMA/ASF is not a format gk decodes, whatever the URL path says.
        let mut asf = ASF_GUID.to_vec();
        asf.extend_from_slice(&[0u8; 16]);
        for url in [
            "https://example.com/stream.wma",
            "https://example.com/stream",
            "https://example.com/song.mp3",
        ] {
            let err = direct_file_name(url, &asf).unwrap_err();
            assert!(err.contains("WMA/ASF"), "{url}: {err}");
            assert!(err.contains("cannot decode"), "{url}: {err}");
        }
    }

    #[test]
    fn direct_url_sniffs_adts_aac_separately_from_raw_mp3() {
        // ADTS AAC starts FF Fx with layer bits 00; MP3 starts FF Fx with a non-zero layer.
        let adts = b"\xff\xf1\x5c\x40\x3e\x1f\xfc\xde\x02\x00Lavc60";
        assert_eq!(
            direct_file_name("https://example.com/stream", adts).unwrap(),
            "stream.aac"
        );
        let mp3 = b"\xff\xfb\x90\x64\x00\x00\x00\x00";
        assert_eq!(
            direct_file_name("https://example.com/stream", mp3).unwrap(),
            "stream.mp3"
        );
        let id3_mp3 = b"ID3\x04\x00\x00\x00\x00\x00\x00";
        assert_eq!(
            direct_file_name("https://example.com/stream", id3_mp3).unwrap(),
            "stream.mp3"
        );
        // A URL path that already names the extension wins.
        assert_eq!(
            direct_file_name("https://example.com/stream.aac", adts).unwrap(),
            "stream.aac"
        );
    }

    #[test]
    fn direct_url_uses_the_body_format_when_the_url_extension_disagrees() {
        let flac = b"fLaC\x00\x00\x00\x22";
        // A `.mp3` link serving FLAC is saved as `.flac`, so the extension-based decoder reads it.
        assert_eq!(
            direct_file_name("https://example.com/song.mp3", flac).unwrap(),
            "song.flac"
        );
        let webm = b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81";
        assert_eq!(
            direct_file_name("https://example.com/stream.m4a?x=1", webm).unwrap(),
            "stream.webm"
        );
        let mut opus = b"OggS\x00\x02".to_vec();
        opus.resize(28, 0);
        opus.extend_from_slice(b"OpusHead");
        assert_eq!(
            direct_file_name("https://example.com/call.wav", &opus).unwrap(),
            "call.opus"
        );
        // Same-container extensions keep the URL's spelling.
        let aifc = b"FORM\x00\x00\x00\x04AIFCCOMM";
        assert_eq!(
            direct_file_name("https://example.com/song.aifc", aifc).unwrap(),
            "song.aifc"
        );
        assert_eq!(
            direct_file_name("https://example.com/song.opus", &opus).unwrap(),
            "song.opus"
        );
        // An ID3v2 tag does not hide a FLAC body from the sniffer; a tag alone is still MP3.
        let mut tagged_flac = b"ID3\x04\x00\x00\x00\x00\x00\x0a".to_vec();
        tagged_flac.resize(20, 0);
        tagged_flac.extend_from_slice(flac);
        assert_eq!(
            direct_file_name("https://example.com/song.mp3", &tagged_flac).unwrap(),
            "song.flac"
        );
        assert_eq!(
            direct_file_name(
                "https://example.com/stream",
                b"ID3\x04\x00\x00\x00\x00\x00\x00"
            )
            .unwrap(),
            "stream.mp3"
        );
    }

    #[test]
    fn long_unicode_download_names_stay_under_the_filesystem_name_limit() {
        let url = format!("https://example.com/{}.wav", "%F0%9F%8E%B5".repeat(150));
        let name = direct_file_name(&url, b"RIFF\x24\x00\x00\x00WAVEfmt ").unwrap();
        assert_eq!(name.len(), 152, "148 stem bytes plus .wav: {name}");
        assert!(name.ends_with(".wav") && name.is_char_boundary(name.len() - 4));

        let title = "\u{1F3B5}".repeat(150);
        let stem = clean_download_stem(&title);
        assert_eq!(stem.len(), 148, "truncated to a whole char under 150 bytes");
        assert!(stem.chars().all(|c| c == '\u{1F3B5}'));
        assert_eq!(clean_download_stem("  a/b:c  "), "a_b_c");
    }

    #[test]
    fn youtube_hosts_without_a_video_id_are_still_refused() {
        let dir = std::env::temp_dir().join(format!("gk-yt-refuse-{}", std::process::id()));
        let e = download_native("https://www.youtube.com/playlist?list=x", &dir).unwrap_err();
        assert!(e.contains("not a YouTube video URL"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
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
