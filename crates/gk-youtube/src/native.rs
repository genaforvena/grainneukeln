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

#[cfg(test)]
mod tests {
    use super::*;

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
