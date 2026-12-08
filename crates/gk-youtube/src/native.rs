//! The pure half of the native YouTube path (F, `docs/rust-port.md`): no network here.
//!
//! A watch page carries its player data as `var ytInitialPlayerResponse = {...};`. This module
//! cuts that JSON out of the HTML and picks the audio stream that can be fetched without
//! deciphering (a format with a plain `url`, not a `signatureCipher`). The HTTP fetch and TLS
//! are not here: they wait for the owner's TLS decision (see `docs/rust-port.md`).

use serde_json::Value;

/// The audio stream chosen from a player response.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioChoice {
    pub url: String,
    pub mime_type: String,
    pub bitrate: u64,
}

/// Returns the JSON object text that follows `marker` (e.g. `ytInitialPlayerResponse = `).
/// Braces are matched with string and escape awareness, so `}` inside a title does not end it.
pub fn json_object_after<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let start_at = html.find(marker)? + marker.len();
    let rest = &html[start_at..];
    let open = rest.find('{')?;
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[open..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses `ytInitialPlayerResponse` out of a watch page.
pub fn player_response(html: &str) -> Result<Value, String> {
    let text = json_object_after(html, "ytInitialPlayerResponse = ")
        .ok_or("watch page has no ytInitialPlayerResponse")?;
    serde_json::from_str(text).map_err(|e| format!("ytInitialPlayerResponse is not JSON: {e}"))
}

/// The best audio-only stream with a plain `url`, highest bitrate first. A stream that only has
/// a `signatureCipher` is skipped: it needs the player JS to decipher, which is not ported.
pub fn pick_audio(player: &Value) -> Result<AudioChoice, String> {
    let formats = player
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or("player response has no streamingData.adaptiveFormats")?;
    formats
        .iter()
        .filter_map(|f| {
            let mime = f.get("mimeType")?.as_str()?;
            if !mime.starts_with("audio/") {
                return None;
            }
            let url = f.get("url")?.as_str()?;
            let bitrate = f.get("bitrate").and_then(Value::as_u64).unwrap_or(0);
            Some(AudioChoice {
                url: url.to_string(),
                mime_type: mime.to_string(),
                bitrate,
            })
        })
        .max_by_key(|c| c.bitrate)
        .ok_or_else(|| {
            "no audio stream with a plain url (cipher-only streams are not ported)".into()
        })
}

/// One result of a YouTube search page, in page order.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub video_id: String,
    pub title: String,
    pub channel: Option<String>,
    pub length: Option<String>,
}

/// Parses `ytInitialData` out of a search results page and returns its `videoRenderer` hits in
/// page order. The renderers are found anywhere in the tree, so the page layout can change
/// without this breaking; a hit without a video id is skipped.
pub fn search_hits(html: &str) -> Result<Vec<Hit>, String> {
    let text =
        json_object_after(html, "ytInitialData = ").ok_or("search page has no ytInitialData")?;
    let data: Value =
        serde_json::from_str(text).map_err(|e| format!("ytInitialData is not JSON: {e}"))?;
    let mut hits = Vec::new();
    collect_renderers(&data, &mut hits);
    Ok(hits)
}

fn collect_renderers(v: &Value, out: &mut Vec<Hit>) {
    match v {
        Value::Object(map) => {
            if let Some(r) = map.get("videoRenderer") {
                if let Some(hit) = hit_of(r) {
                    out.push(hit);
                }
                return;
            }
            for child in map.values() {
                collect_renderers(child, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_renderers(child, out);
            }
        }
        _ => {}
    }
}

fn hit_of(r: &Value) -> Option<Hit> {
    let video_id = r.get("videoId")?.as_str()?.to_string();
    let title = runs_text(r.get("title")?)?;
    Some(Hit {
        video_id,
        title,
        channel: r.get("ownerText").and_then(runs_text),
        length: r
            .pointer("/lengthText/simpleText")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// The text of a YouTube text object: `runs` joined, or `simpleText`.
fn runs_text(v: &Value) -> Option<String> {
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return Some(s.to_string());
    }
    let runs = v.get("runs")?.as_array()?;
    Some(
        runs.iter()
            .filter_map(|r| r.get("text").and_then(Value::as_str))
            .collect::<String>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"<html><script>var ytInitialData = {"contents":{"sections":[{"itemSection":{"contents":[{"videoRenderer":{"videoId":"aaa111","title":{"runs":[{"text":"Gong "},{"text":"Besakih } live"}]},"ownerText":{"runs":[{"text":"Chan A"}]},"lengthText":{"simpleText":"3:21"}}},{"adRenderer":{"x":1}},{"videoRenderer":{"title":{"simpleText":"no id"}}},{"videoRenderer":{"videoId":"bbb222","title":{"simpleText":"Second"}}}]}}]}};</script></html>"#;

    #[test]
    fn search_hits_come_out_in_page_order_and_idless_ones_are_skipped() {
        let hits = search_hits(SEARCH).unwrap();
        assert_eq!(
            hits,
            vec![
                Hit {
                    video_id: "aaa111".into(),
                    title: "Gong Besakih } live".into(),
                    channel: Some("Chan A".into()),
                    length: Some("3:21".into()),
                },
                Hit {
                    video_id: "bbb222".into(),
                    title: "Second".into(),
                    channel: None,
                    length: None,
                },
            ]
        );
    }

    /// A trimmed copy of a live `results?search_query=gong+gede` page (12-08, three of its 18 hits).
    const LIVE_SEARCH: &str = include_str!("../tests/fixtures/search_live_trimmed.html");

    #[test]
    fn live_search_page_fixture_yields_its_hits_with_channel_and_length() {
        let hits = search_hits(LIVE_SEARCH).unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.video_id.as_str()).collect();
        assert_eq!(ids, ["GjHIY1cVpvw", "uJF1YJftZD8", "TDCWaua8Zj8"]);
        assert_eq!(hits[0].title, "Gong Gede | Tabuh Lelambatan Klasik #01");
        assert_eq!(hits[0].channel.as_deref(), Some("Gaduh Sesetan"));
        assert_eq!(hits[2].length.as_deref(), Some("1:59:47"));
    }

    #[test]
    fn search_page_without_initial_data_is_an_error() {
        assert!(search_hits("<html></html>").is_err());
    }

    const PAGE: &str = r#"<html><script>var ytInitialPlayerResponse = {"videoDetails":{"title":"a } tricky \" title"},"streamingData":{"adaptiveFormats":[{"itag":251,"mimeType":"audio/webm; codecs=\"opus\"","bitrate":128000,"signatureCipher":"s=abc"},{"itag":140,"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"","bitrate":130000,"url":"https://r.example/140"},{"itag":137,"mimeType":"video/mp4","bitrate":900000,"url":"https://r.example/137"},{"itag":250,"mimeType":"audio/webm","bitrate":70000,"url":"https://r.example/250"}]}};</script></html>"#;

    #[test]
    fn json_is_cut_with_string_and_brace_awareness() {
        let text = json_object_after(PAGE, "ytInitialPlayerResponse = ").unwrap();
        assert!(text.starts_with('{') && text.ends_with('}'));
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["videoDetails"]["title"], "a } tricky \" title");
    }

    #[test]
    fn missing_marker_is_an_error() {
        assert!(player_response("<html>nothing</html>").is_err());
    }

    #[test]
    fn cipher_only_stream_is_skipped_and_highest_plain_audio_wins() {
        let v = player_response(PAGE).unwrap();
        let c = pick_audio(&v).unwrap();
        assert_eq!(c.url, "https://r.example/140");
        assert_eq!(c.bitrate, 130000);
        assert!(c.mime_type.starts_with("audio/mp4"));
    }

    #[test]
    fn only_cipher_streams_is_an_error() {
        let v: Value = serde_json::from_str(
            r#"{"streamingData":{"adaptiveFormats":[{"mimeType":"audio/webm","signatureCipher":"x"}]}}"#,
        )
        .unwrap();
        assert!(pick_audio(&v).is_err());
    }
}

/// Percent-encodes a search query for a `search_query=` parameter (unreserved bytes pass, space is `+`).
fn query_encode(q: &str) -> String {
    let mut out = String::with_capacity(q.len());
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Seconds of a `H:MM:SS` or `M:SS` length label, as the search page prints it.
fn seconds_of(label: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in label.split(':') {
        total = total * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Some(total)
}

/// Python `search()` without yt-dlp: the results page over HTTPS, its first `n` hits as `Entry`
/// values, ranked by `rank_entries` exactly as the yt-dlp path does.
pub fn search(query: &str, n: usize) -> Result<Vec<crate::score::Ranked>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://www.youtube.com/results?search_query={}",
        query_encode(query)
    );
    let html = crate::http::get_text(&url).map_err(|e| format!("YouTube search failed: {e}"))?;
    let hits = search_hits(&html).map_err(|e| format!("YouTube search failed: {e}"))?;
    let entries: Vec<Option<crate::score::Entry>> = hits
        .into_iter()
        .take(n)
        .map(|h| {
            Some(crate::score::Entry {
                url: Some(format!("https://www.youtube.com/watch?v={}", h.video_id)),
                id: Some(h.video_id),
                title: Some(h.title),
                channel: h.channel.clone(),
                uploader: h.channel,
                duration: h.length.as_deref().and_then(seconds_of),
                view_count: None,
            })
        })
        .collect();
    Ok(crate::score::rank_entries(&entries, query))
}

#[cfg(test)]
mod http_tests {
    use super::*;

    #[test]
    fn query_is_encoded_with_plus_for_space() {
        assert_eq!(query_encode("a b&c/é"), "a+b%26c%2F%C3%A9");
    }

    #[test]
    fn length_labels_become_seconds() {
        assert_eq!(seconds_of("3:45"), Some(225.0));
        assert_eq!(seconds_of("1:02:03"), Some(3723.0));
        assert_eq!(seconds_of("live"), None);
    }
}
