//! Per-axis result scores as Python `youtube/search.py` `_title_score`, `_channel_score` and
//! `_duration_score`. Inputs that Python treats as "missing" arrive as empty strings or `None`.

use crate::similarity::{norm, similarity};

/// Python `_title_score`: best of the direct "{artist} - {title}" match and 0.75 times the bare
/// title match. An empty title is neutral-low (0.4). An empty artist makes the canonical be the title.
pub fn title_score(entry_title: &str, artist: &str, title: &str) -> f64 {
    if title.is_empty() {
        return 0.4;
    }
    let canonical = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{artist} - {title}")
    };
    let direct = similarity(entry_title, &canonical);
    let title_only = similarity(entry_title, title);
    direct.max(0.75 * title_only)
}

/// Python `_channel_score`: is the entry from the artist's own channel? `channel` and `uploader`
/// are the entry's fields, with `""` for a missing one. Empty artist scores 0.0.
pub fn channel_score(channel: &str, uploader: &str, artist: &str) -> f64 {
    if artist.is_empty() {
        return 0.0;
    }
    let chan = norm(channel);
    let upl = norm(uploader);
    let a = norm(artist);
    let a_nospace = a.replace(' ', "");

    // Auto-generated "<Artist> - Topic" channel.
    if chan.ends_with(" topic") && chan.starts_with(&format!("{a} ")) {
        return 1.0;
    }
    if chan == format!("{a} topic") {
        return 1.0;
    }
    // VEVO channels.
    if chan.ends_with("vevo") && chan.starts_with(&a_nospace) {
        return 0.95;
    }
    if upl.ends_with("vevo") && upl.starts_with(&a_nospace) {
        return 0.95;
    }
    // Exact artist match.
    if chan == a || upl == a {
        return 0.9;
    }
    // Artist as a whole token of the channel or uploader, or as a substring.
    let tokens = chan.split(' ').chain(upl.split(' '));
    if tokens.clone().any(|t| t == a) {
        return 0.55;
    }
    if chan.contains(&a) || upl.contains(&a) {
        return 0.35;
    }
    0.0
}

/// Python `_duration_score`: favor the 2:00 to 6:00 band, demote extremes.
pub fn duration_score(duration: Option<f64>) -> f64 {
    let Some(d) = duration else {
        return 0.3;
    };
    if d < 30.0 {
        0.0
    } else if d < 90.0 {
        0.2
    } else if (120.0..=360.0).contains(&d) {
        1.0
    } else if (90.0..120.0).contains(&d) || (360.0 < d && d <= 600.0) {
        0.7
    } else if 600.0 < d && d <= 900.0 {
        0.4
    } else {
        0.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    // Goldens: Python `youtube/search.py` run with yt_dlp stubbed (/tmp/porter-golden/rank_gen.py).
    #[test]
    fn title_score_matches_python() {
        assert!(close(
            title_score("Karma Police", "Radiohead", "Karma Police"),
            0.75
        ));
        assert!(close(
            title_score("Karma Police (Official Audio)", "Radiohead", "Karma Police"),
            0.4897959183673469
        ));
        assert!(close(title_score("Karma Police", "", "Karma Police"), 1.0));
        assert!(close(title_score("x", "a", ""), 0.4));
        assert!(close(title_score("", "", ""), 0.4));
        assert!(close(
            title_score("Creep", "Radiohead", "Karma Police"),
            0.1764705882352941
        ));
        assert!(close(
            title_score("Radiohead - Creep", "Radiohead", "Creep"),
            1.0
        ));
    }

    #[test]
    fn channel_score_matches_python() {
        assert!(close(
            channel_score("Radiohead - Topic", "", "Radiohead"),
            1.0
        ));
        assert!(close(channel_score("RadioheadVEVO", "", "Radiohead"), 0.95));
        assert!(close(
            channel_score("", "radioheadvevo", "Radio Head"),
            0.95
        ));
        assert!(close(channel_score("Radiohead", "", "Radiohead"), 0.9));
        assert!(close(
            channel_score("Radiohead Official", "", "Radiohead"),
            0.55
        ));
        assert!(close(channel_score("fan radiohead", "", "radiohead"), 0.55));
        assert!(close(channel_score("xradioheadx", "", "radiohead"), 0.35));
        assert!(close(channel_score("Other", "", "Radiohead"), 0.0));
        assert!(close(channel_score("x", "", ""), 0.0));
        assert!(close(channel_score("", "", "Radiohead"), 0.0));
        assert!(close(
            channel_score("Radiohead Topic", "", "Radiohead"),
            1.0
        ));
    }

    #[test]
    fn duration_score_matches_python() {
        let cases: [(Option<f64>, f64); 16] = [
            (None, 0.3),
            (Some(0.0), 0.0),
            (Some(29.9), 0.0),
            (Some(30.0), 0.2),
            (Some(89.9), 0.2),
            (Some(90.0), 0.7),
            (Some(119.9), 0.7),
            (Some(120.0), 1.0),
            (Some(240.9), 1.0),
            (Some(360.0), 1.0),
            (Some(360.1), 0.7),
            (Some(600.0), 0.7),
            (Some(600.5), 0.4),
            (Some(900.0), 0.4),
            (Some(900.1), 0.1),
            (Some(12345.6), 0.1),
        ];
        for (d, want) in cases {
            assert!(close(duration_score(d), want), "duration {d:?}");
        }
    }
}

/// Python `NEGATIVE_KEYWORDS`, in source order.
const NEGATIVE_KEYWORDS: &[&str] = &[
    "cover",
    "covers",
    "remix",
    "remixes",
    "remixed",
    "live",
    "acoustic",
    "reaction",
    "reacts",
    "instrumental",
    "karaoke",
    "8d",
    "slowed",
    "sped up",
    "reverb",
    "mashup",
    "mash up",
    "tutorial",
    "guitar lesson",
    "piano tutorial",
    "teaser",
    "snippet",
    "preview",
    "lyric video",
    "lyrics video",
    "with lyrics",
    "lyrics",
];

/// Python `HEAVY_NEGATIVE`.
const HEAVY_NEGATIVE: &[&str] = &[
    "cover", "covers", "remix", "remixes", "remixed", "reaction", "reacts", "mashup",
];

/// Python `MEDIUM_NEGATIVE`.
const MEDIUM_NEGATIVE: &[&str] = &[
    "live",
    "acoustic",
    "instrumental",
    "karaoke",
    "lyric video",
    "lyrics video",
    "with lyrics",
    "lyrics",
];

/// Python `\w` for str: Unicode alphanumerics and underscore.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Match `words` in `s` at its start, separated by one or more whitespace characters (Python
/// `re.escape(word).replace(r"\ ", r"\s+")`). Returns the end offset of the match.
fn match_words_at(s: &str, words: &[&str]) -> Option<usize> {
    let mut rest = s;
    let mut pos = 0;
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            let trimmed = rest.trim_start_matches(char::is_whitespace);
            let gap = rest.len() - trimmed.len();
            if gap == 0 {
                return None;
            }
            pos += gap;
            rest = trimmed;
        }
        if !rest.starts_with(w) {
            return None;
        }
        pos += w.len();
        rest = &rest[w.len()..];
    }
    Some(pos)
}

/// Python `re.search(r"\b" + phrase + r"\b", s)` where the phrase is `words` joined by `\s+`.
fn phrase_in(s: &str, words: &[&str]) -> bool {
    for (i, _) in s.char_indices() {
        if s[..i].chars().next_back().is_some_and(is_word) {
            continue;
        }
        if let Some(end) = match_words_at(&s[i..], words) {
            if !s[i + end..].chars().next().is_some_and(is_word) {
                return true;
            }
        }
    }
    false
}

/// Python `_variant_adjustment`: signed adjustment for variant keywords in the title. `query_lc`
/// is the normalized query (Python `_norm(query)`). Matched keywords are summed in sorted order;
/// Python sums them in set order, which varies per process, so last-bit differences are expected.
pub fn variant_adjustment(entry_title: &str, query_lc: &str) -> f64 {
    if entry_title.is_empty() {
        return 0.0;
    }
    let title_lc = entry_title.to_lowercase();
    let mut matched: Vec<&str> = Vec::new();
    for kw in NEGATIVE_KEYWORDS {
        let hit = if kw.contains(' ') {
            // Multi-word negatives are plain substring checks in Python.
            title_lc.contains(kw)
        } else {
            phrase_in(&title_lc, &[kw])
        };
        if hit {
            matched.push(kw);
        }
    }
    matched.sort_unstable();
    let mut adj = 0.0;
    for word in matched {
        let words: Vec<&str> = word.split(' ').collect();
        let in_query = phrase_in(query_lc, &words);
        let heavy = HEAVY_NEGATIVE.contains(&word);
        let medium = MEDIUM_NEGATIVE.contains(&word);
        adj += match (in_query, heavy, medium) {
            (true, true, _) => 1.5,
            (true, false, true) => 1.2,
            (true, false, false) => 0.8,
            (false, true, _) => -0.5,
            (false, false, true) => -0.4,
            (false, false, false) => -0.3,
        };
    }
    adj
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// Goldens from Python `youtube.search._variant_adjustment` (yt_dlp stubbed), args
    /// `(title, _norm(query))`. Sums with more than one keyword are order-sensitive in the last
    /// bit only, so they are compared with a tolerance.
    #[test]
    fn variant_adjustment_matches_python() {
        let cases: &[(&str, &str, f64)] = &[
            ("Karma Police", "karma police", 0.0),
            ("Karma Police (Cover)", "karma police", -0.5),
            ("Karma Police (Cover)", "karma police cover", 1.5),
            ("Karma Police Live at Glastonbury", "karma police", -0.4),
            ("Karma Police Live at Glastonbury", "karma police live", 1.2),
            ("Creep Remixed by X", "creep", -0.5),
            ("Creep Remixed by X", "creep remix", -0.5),
            ("Song (Acoustic Version)", "song acoustic", 1.2),
            ("Song (Acoustic Version)", "song", -0.4),
            ("Song sped up", "song", -0.3),
            ("Song  Sped   Up", "song sped up", 0.0),
            ("Mash Up", "mash up", 0.8),
            ("mash up of things", "things", -0.3),
            ("Guitar Lesson: song", "song", -0.3),
            ("Piano Tutorial song", "song piano tutorial", 1.6),
            ("Song (Lyric Video)", "song", -0.4),
            ("Song lyrics", "song lyrics", 1.2),
            ("Song with lyrics", "song", -0.8),
            ("Song Lyrics Video", "song lyrics video", 2.4),
            ("Song 8D audio", "song 8d", 0.8),
            ("Song slowed + reverb", "song", -0.6),
            ("Song reverb", "song reverb", 0.8),
            ("livelihood", "song", 0.0),
            ("lives", "live", 0.0),
            ("Reaction to song", "song", -0.5),
            ("Song Karaoke", "song karaoke", 1.2),
            ("Song instrumental", "song", -0.4),
            ("Teaser of song", "song", -0.3),
            ("Preview snippet", "song", -0.6),
            ("Song TUTORIAL", "song tutorial", 0.8),
            ("covers band", "covers", 1.5),
            ("Cover Song", "song cover", 1.5),
            ("Cover", "", -0.5),
            ("Remix Remix", "remix", 1.5),
            ("live cover acoustic karaoke", "live", -0.1),
            ("", "song", 0.0),
            ("Song - reacts", "song reacts", 1.5),
            ("Song live at x", "song lives", -0.4),
            ("Song tutorial guitar lesson", "guitar lesson", 0.5),
            ("Song  Mash-Up", "mash up", 0.0),
        ];
        for (title, query, want) in cases {
            let got = variant_adjustment(title, query);
            assert!(
                close(got, *want),
                "{title:?} / {query:?}: got {got}, want {want}"
            );
        }
    }
}

/// One yt_dlp flat search entry, the fields Python `_entry_score` and `rank_entries` read.
/// A missing key or JSON null is `None`; Python's `or` fallbacks are applied by the functions.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub url: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub channel: Option<String>,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub view_count: Option<u64>,
}

/// One ranked result, Python `rank_entries` output (`_rank` is the original index).
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub url: String,
    pub title: String,
    pub channel: String,
    pub duration: Option<f64>,
    pub view_count: Option<u64>,
    pub score: f64,
    pub rank: usize,
}

/// Python `_entry_score`. `orig_rank` is the entry's index in the yt_dlp result list. Same term
/// order as Python, so the sum is bit-identical.
pub fn entry_score(entry: &Entry, artist: &str, title: &str, query: &str, orig_rank: usize) -> f64 {
    let et = entry.title.as_deref().unwrap_or("");
    let query_lc = norm(query);

    let title_s = title_score(et, artist, title);
    let chan_s = channel_score(
        entry.channel.as_deref().unwrap_or(""),
        entry.uploader.as_deref().unwrap_or(""),
        artist,
    );
    let dur_s = duration_score(entry.duration);
    let var_s = variant_adjustment(et, &query_lc);

    let vc = entry.view_count.unwrap_or(0);
    let view_s = ((vc + 1) as f64).log10() / 10.0;

    let rank_s = 1.0 / (1.0 + orig_rank as f64 * 0.1);

    2.5 * title_s + 2.0 * chan_s + 0.5 * dur_s + var_s + 0.3 * view_s + 0.2 * rank_s
}

/// Python `_normalize_url`: a bare id becomes the canonical watch URL; empty is `None`.
pub fn normalize_url(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    if url.starts_with("http") {
        return Some(url.to_string());
    }
    Some(format!("https://www.youtube.com/watch?v={url}"))
}

/// The video id of a YouTube URL (`urlparse` netloc, `parse_qs` first `v` with blank values
/// dropped, `youtu.be` path, or a `/shorts/`, `/embed/` or `/live/` path). Any other URL is `None`.
pub fn video_id_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r)?;
    let netloc_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let netloc = &rest[..netloc_end];
    let after = &rest[netloc_end..];
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    let path = &after[..path_end];
    let query = after[path_end..]
        .strip_prefix('?')
        .map(|q| q.split('#').next().unwrap_or(""))
        .unwrap_or("");
    let host = netloc.to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or(&host);
    let is_youtube = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com");
    if is_youtube {
        if let Some(id) = query_first_value(query, "v") {
            return Some(id);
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

/// Python `parse_qs(q).get(key, [None])[0]`: first non-empty value for `key`, percent-decoded,
/// `+` as space.
fn query_first_value(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if decode_component(k) == key && !v.is_empty() {
            let decoded = decode_component(v);
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn decode_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Python `rank_entries`: normalize, dedupe by video id (first wins), score, stable sort by
/// score descending. `entries` are in yt_dlp's relevance order.
pub fn rank_entries(entries: &[Option<Entry>], query: &str) -> Vec<Ranked> {
    let (artist, title) = crate::parse_query(query);
    let artist = artist.unwrap_or_default();
    let title = title.unwrap_or_default();
    let mut out: Vec<Ranked> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (rank, e) in entries.iter().enumerate() {
        let Some(e) = e else { continue };
        let raw = e
            .url
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(e.id.as_deref());
        let Some(url) = raw.and_then(normalize_url) else {
            continue;
        };
        let vid = video_id_of(&url).unwrap_or_else(|| url.clone());
        if !seen.insert(vid) {
            continue;
        }
        out.push(Ranked {
            title: e
                .title
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("(no title)")
                .to_string(),
            channel: e
                .channel
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(e.uploader.as_deref().filter(|s| !s.is_empty()))
                .unwrap_or("")
                .to_string(),
            duration: e.duration,
            view_count: e.view_count,
            score: entry_score(e, &artist, &title, query, rank),
            rank,
            url,
        });
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

#[cfg(test)]
mod rank_tests {
    use super::*;

    fn entry(
        url: Option<&str>,
        id: Option<&str>,
        title: Option<&str>,
        channel: Option<&str>,
        uploader: Option<&str>,
        duration: Option<f64>,
        view_count: Option<u64>,
    ) -> Option<Entry> {
        Some(Entry {
            url: url.map(String::from),
            id: id.map(String::from),
            title: title.map(String::from),
            channel: channel.map(String::from),
            uploader: uploader.map(String::from),
            duration,
            view_count,
        })
    }

    fn entries() -> Vec<Option<Entry>> {
        vec![
            entry(
                Some("https://www.youtube.com/watch?v=a1"),
                Some("a1"),
                Some("Karma Police"),
                Some("Radiohead - Topic"),
                None,
                Some(262.0),
                Some(1_000_000),
            ),
            entry(
                Some("https://www.youtube.com/watch?v=a2"),
                Some("a2"),
                Some("Karma Police (Cover)"),
                Some("Some Fan"),
                None,
                Some(200.0),
                Some(500),
            ),
            entry(
                Some("https://youtu.be/a1"),
                Some("a1"),
                Some("Karma Police dup"),
                Some("dup"),
                None,
                Some(262.0),
                None,
            ),
            entry(
                Some("b7"),
                None,
                Some("Karma Police Live"),
                None,
                Some("RadioheadVEVO"),
                Some(25.0),
                Some(0),
            ),
            entry(None, Some("c3"), None, None, Some("Radiohead"), None, None),
            entry(
                Some(""),
                Some("c4"),
                Some("Karma Police"),
                None,
                None,
                Some(700.0),
                Some(12345),
            ),
            entry(None, None, Some("nourl"), None, None, None, None),
            Some(Entry::default()),
            None,
            entry(
                Some("http://example.com/watch?x=1&v=zz9"),
                None,
                Some("Karma Police lyrics"),
                Some("Radiohead"),
                None,
                Some(240.0),
                None,
            ),
        ]
    }

    /// Golden from Python `youtube.search.rank_entries` (yt_dlp stubbed): (url, score, _rank).
    fn check(query: &str, want: &[(&str, f64, usize)]) {
        let got = rank_entries(&entries(), query);
        assert_eq!(got.len(), want.len(), "{query:?}: {got:?}");
        for (r, (url, score, rank)) in got.iter().zip(want) {
            assert_eq!(r.url, *url, "{query:?}");
            assert_eq!(r.rank, *rank, "{query:?} {url}");
            assert!(
                (r.score - score).abs() < 1e-12,
                "{query:?} {url}: {} vs {score}",
                r.score
            );
        }
    }

    #[test]
    fn rank_entries_matches_python() {
        check(
            "Radiohead - Karma Police",
            &[
                ("https://www.youtube.com/watch?v=a1", 4.755000013028828, 0),
                ("http://example.com/watch?x=1&v=zz9", 3.4686777920410785, 9),
                ("https://www.youtube.com/watch?v=b7", 3.205570291777188, 3),
                ("https://www.youtube.com/watch?v=c4", 2.3310791215122664, 5),
                ("https://www.youtube.com/watch?v=c3", 2.092857142857143, 4),
                ("https://www.youtube.com/watch?v=a2", 1.7628133135941992, 1),
            ],
        );
        check(
            "karma police",
            &[
                ("https://www.youtube.com/watch?v=a1", 3.380000013028828, 0),
                ("https://www.youtube.com/watch?v=c4", 2.9560791215122664, 5),
                ("https://www.youtube.com/watch?v=a2", 2.262813313594199, 1),
                ("http://example.com/watch?x=1&v=zz9", 2.140747028862479, 9),
                ("https://www.youtube.com/watch?v=b7", 1.8228116710875333, 3),
                ("https://www.youtube.com/watch?v=c3", 0.29285714285714287, 4),
            ],
        );
        check(
            "Creep",
            &[
                ("https://www.youtube.com/watch?v=a1", 1.468235307146475, 0),
                ("https://www.youtube.com/watch?v=c4", 1.0443144156299131, 5),
                ("https://www.youtube.com/watch?v=a2", 0.6975959222898513, 1),
                ("http://example.com/watch?x=1&v=zz9", 0.6219298245614034, 9),
                ("https://www.youtube.com/watch?v=c3", 0.29285714285714287, 4),
                ("https://www.youtube.com/watch?v=b7", 0.20839160839160842, 3),
            ],
        );
    }

    #[test]
    fn rank_entries_titles_channels_and_dedupe() {
        let got = rank_entries(&entries(), "karma police");
        let c3 = got.iter().find(|r| r.rank == 4).unwrap();
        assert_eq!(c3.title, "(no title)");
        assert_eq!(c3.channel, "Radiohead");
        assert_eq!(c3.duration, None);
        assert_eq!(c3.view_count, None);
        let c4 = got.iter().find(|r| r.rank == 5).unwrap();
        assert_eq!(c4.channel, "");
        // a1 appears once: the second a1 (youtu.be) was deduped.
        assert_eq!(got.iter().filter(|r| r.url.ends_with("v=a1")).count(), 1);
    }

    #[test]
    fn video_id_and_normalize_match_python() {
        assert_eq!(
            video_id_of("https://youtu.be/xyz?t=3").as_deref(),
            Some("xyz")
        );
        assert_eq!(
            video_id_of("https://www.youtube.com/watch?feature=x&v=ab%20c+d").as_deref(),
            Some("ab c d")
        );
        assert_eq!(video_id_of("https://www.youtube.com/watch?x=1"), None);
        assert_eq!(video_id_of("https://example.com/watch?v=q"), None);
        assert_eq!(video_id_of(""), None);
        assert_eq!(
            video_id_of("https://www.youtube.com/shorts/abc123").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            video_id_of("https://www.youtube.com/embed/abc123").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            video_id_of("https://www.youtube.com/live/abc123").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            video_id_of("https://youtu.be/abc123/").as_deref(),
            Some("abc123")
        );
        assert_eq!(video_id_of("https://notyoutube.com/watch?v=abc123"), None);
        assert_eq!(normalize_url(""), None);
        assert_eq!(
            normalize_url("abc").as_deref(),
            Some("https://www.youtube.com/watch?v=abc")
        );
        assert_eq!(normalize_url("http://x").as_deref(), Some("http://x"));
    }
}
