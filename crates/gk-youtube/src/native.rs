//! The pure half of the native YouTube path (F, `docs/rust-port.md`): no network here.
//!
//! A watch page carries its player data as `var ytInitialPlayerResponse = {...};`. This module
//! cuts that JSON out of the HTML and picks the audio stream that can be fetched without
//! deciphering (a format with a plain `url`, not a `signatureCipher`). The HTTP fetch and TLS
//! are not here: they wait for the owner's TLS decision (see `docs/rust-port.md`).

use serde_json::{json, Value};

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
    audio_candidates(player)?.into_iter().next().ok_or_else(|| {
        "no audio stream with a plain url (cipher-only streams are not ported)".into()
    })
}

/// Every audio stream with a plain url, highest bitrate first. A stream URL can answer 403 on its GET (seen for one
/// video's webm stream while its m4a stream served), so the download tries them in this order.
pub fn audio_candidates(player: &Value) -> Result<Vec<AudioChoice>, String> {
    let formats = player
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or("player response has no streamingData.adaptiveFormats")?;
    let mut choices: Vec<AudioChoice> = formats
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
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return Err("no audio stream with a plain url (cipher-only streams are not ported)".into());
    }
    choices.sort_by_key(|c| std::cmp::Reverse(c.bitrate));
    Ok(choices)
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

/// The web player key every YouTube page carries; the player API accepts it for any client.
const PLAYER_KEY: &str = "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8";
/// The Oculus YouTube client. Its player answers with plain stream urls when it is sent visitor data.
const VR_USER_AGENT: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";

/// The `visitorData` value of a watch page. Without it the ANDROID_VR player answers
/// `LOGIN_REQUIRED` ("not a bot").
pub fn visitor_data(html: &str) -> Option<String> {
    let marker = "\"visitorData\":\"";
    let start = html.find(marker)? + marker.len();
    let end = html[start..].find('"')?;
    Some(html[start..start + end].to_string())
}

/// The ANDROID_VR player request body for one video.
pub fn android_vr_player_body(video_id: &str, visitor_data: &str) -> Value {
    json!({
        "context": {"client": {
            "clientName": "ANDROID_VR",
            "clientVersion": "1.65.10",
            "deviceMake": "Oculus",
            "deviceModel": "Quest 3",
            "androidSdkVersion": 32,
            "osName": "Android",
            "osVersion": "12L",
            "hl": "en",
            "gl": "US",
            "visitorData": visitor_data,
        }},
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    })
}

/// The audio of one video: its bytes and the mime type of the stream they came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub title: Option<String>,
}

/// Downloads the audio of one video with no external program and no signature cipher: the watch
/// page gives the visitor data, the ANDROID_VR player API gives plain stream urls, and the best
/// audio stream is fetched whole. Verified live 12-08 (curl): itag 139 came back as the full file.
pub fn download_audio(video_id: &str) -> Result<Audio, String> {
    let watch = crate::http::get_text(&format!("https://www.youtube.com/watch?v={video_id}"))
        .map_err(|e| format!("YouTube watch page failed: {e}"))?;
    let visitor = visitor_data(&watch).ok_or("watch page has no visitorData")?;
    let body = android_vr_player_body(video_id, &visitor).to_string();
    let url =
        format!("https://www.youtube.com/youtubei/v1/player?prettyPrint=false&key={PLAYER_KEY}");
    let text = crate::http::post_json(
        &url,
        &[
            ("X-Goog-Visitor-Id", visitor.as_str()),
            ("User-Agent", VR_USER_AGENT),
        ],
        &body,
    )?;
    let player: Value =
        serde_json::from_str(&text).map_err(|e| format!("player response is not JSON: {e}"))?;
    let status = player
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("");
    if status != "OK" {
        let reason = player
            .pointer("/playabilityStatus/reason")
            .and_then(Value::as_str)
            .unwrap_or("no reason given");
        return Err(format!("YouTube says {status}: {reason}"));
    }
    let mut failures = Vec::new();
    let mut fetched = None;
    for choice in audio_candidates(&player)? {
        match crate::http::get_bytes(&choice.url, VR_USER_AGENT) {
            Ok(bytes) => {
                fetched = Some((bytes, choice));
                break;
            }
            Err(e) => failures.push(e),
        }
    }
    let (bytes, choice) = fetched.ok_or_else(|| failures.join("; "))?;
    let title = player
        .pointer("/videoDetails/title")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(Audio {
        bytes,
        mime_type: choice.mime_type,
        title,
    })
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

    /// Live check, not in CI: needs network. Downloads the whole audio of one short public video.
    #[test]
    #[ignore]
    fn live_audio_download_fetches_a_whole_stream() {
        let audio = download_audio("jNQXAC9IVRw").unwrap_or_else(|e| panic!("ERR {e}"));
        assert!(
            audio.bytes.len() > 10_000,
            "only {} bytes",
            audio.bytes.len()
        );
        assert!(!audio.bytes.starts_with(b"<"), "got a page, not media");
    }
}

#[cfg(test)]
mod candidate_tests {
    use super::*;

    #[test]
    fn audio_candidates_are_plain_urls_highest_bitrate_first() {
        let player = serde_json::json!({"streamingData": {"adaptiveFormats": [
            {"mimeType": "video/mp4", "url": "https://v/1", "bitrate": 9000},
            {"mimeType": "audio/mp4", "url": "https://a/140", "bitrate": 128000},
            {"mimeType": "audio/webm", "url": "https://a/251", "bitrate": 160000},
            {"mimeType": "audio/webm", "signatureCipher": "s=x", "bitrate": 999999}
        ]}});
        let urls: Vec<String> = audio_candidates(&player)
            .unwrap()
            .into_iter()
            .map(|c| c.url)
            .collect();
        assert_eq!(urls, ["https://a/251", "https://a/140"]);
        assert_eq!(pick_audio(&player).unwrap().url, "https://a/251");
    }
}
