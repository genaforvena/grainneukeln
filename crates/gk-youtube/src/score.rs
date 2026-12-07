//! Ranking of yt-dlp search entries for the "artist + track → official upload" intent: the scoring half
//! of Python `youtube/search.py` (`_norm`, `_similarity`, the per-axis scores, `_entry_score`,
//! `rank_entries`, `format_result_line`). Pure Rust. The `yt_dlp` network call (`search`) is not here.

use crate::difflib;
use crate::{format_duration, format_views, normalize_url, parse_query, video_id_of};

/// Python `NEGATIVE_KEYWORDS`: each match pushes a result down unless the query asks for it.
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

/// One yt-dlp search entry, the fields `rank_entries` reads. Absent or empty strings are `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub url: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub channel: Option<String>,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub view_count: Option<u64>,
}

/// One ranked result, the Python dict of `rank_entries`.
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

/// Python `_norm`: lowercase, every run of non-`[a-z0-9]` becomes one space, then strip. ASCII output.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for c in s.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        } else {
            pending_space = true;
        }
    }
    out
}

/// Python `_similarity`: 0..1 closeness of two strings after `norm`. Empty on either side gives 0.
pub fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (norm(a), norm(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    difflib::ratio(a.as_bytes(), b.as_bytes())
}

fn nonempty(s: &Option<String>) -> &str {
    s.as_deref().unwrap_or("")
}

/// Python `_title_score`: the title against `"{artist} - {title}"` and against `title` alone (x0.75).
pub fn title_score(entry_title: &str, artist: Option<&str>, title: Option<&str>) -> f64 {
    let title = match title {
        Some(t) if !t.is_empty() => t,
        _ => return 0.4,
    };
    let canonical = match artist {
        Some(a) if !a.is_empty() => format!("{a} - {title}"),
        _ => title.to_string(),
    };
    let direct = similarity(entry_title, &canonical);
    let title_only = similarity(entry_title, title);
    direct.max(0.75 * title_only)
}

/// Python `_channel_score`: is this the artist's own channel (Topic, VEVO, exact, token, substring)?
pub fn channel_score(entry: &Entry, artist: Option<&str>) -> f64 {
    let artist = match artist {
        Some(a) if !a.is_empty() => a,
        _ => return 0.0,
    };
    let chan = norm(nonempty(&entry.channel));
    let upl = norm(nonempty(&entry.uploader));
    let a = norm(artist);
    let a_nospace = a.replace(' ', "");

    if chan.ends_with(" topic") && chan.starts_with(&format!("{a} ")) {
        return 1.0;
    }
    if chan == format!("{a} topic") {
        return 1.0;
    }
    if chan.ends_with("vevo") && chan.starts_with(&a_nospace) {
        return 0.95;
    }
    if upl.ends_with("vevo") && upl.starts_with(&a_nospace) {
        return 0.95;
    }
    if chan == a || upl == a {
        return 0.9;
    }
    // `if a:` in the Python: an empty normalized artist skips the token and substring checks.
    if !a.is_empty() {
        let tokens: Vec<&str> = chan
            .split_whitespace()
            .chain(upl.split_whitespace())
            .collect();
        if tokens.iter().any(|t| *t == a) {
            return 0.55;
        }
        if chan.contains(&a) || upl.contains(&a) {
            return 0.35;
        }
    }
    0.0
}

/// Python `_duration_score`: favour the 2:00–6:00 band, demote previews, mixes and compilations.
pub fn duration_score(duration: Option<f64>) -> f64 {
    let d = match duration {
        None => return 0.3,
        Some(d) => d,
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

/// Word-character runs of `text` (Python `\w+`, approximated by alphanumerics and `_`).
fn word_runs(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// Python `_variant_adjustment`: a signed adjustment for variant words in the title. Positive when the
/// query asks for the same variant, negative when the title carries an unrequested one.
pub fn variant_adjustment(entry_title: &str, query: &str) -> f64 {
    if entry_title.is_empty() {
        return 0.0;
    }
    let title_lc = entry_title.to_lowercase();
    let query_lc = norm(query);
    let query_padded = format!(" {query_lc} ");

    let mut matched: Vec<&str> = Vec::new();
    for w in word_runs(&title_lc) {
        if let Some(k) = NEGATIVE_KEYWORDS
            .iter()
            .find(|k| !k.contains(' ') && **k == w)
        {
            if !matched.contains(k) {
                matched.push(k);
            }
        }
    }
    for kw in NEGATIVE_KEYWORDS.iter().filter(|k| k.contains(' ')) {
        if title_lc.contains(kw) && !matched.contains(kw) {
            matched.push(kw);
        }
    }

    let mut adj = 0.0;
    for word in matched {
        // Multi-word negatives match the normalized query with single spaces (`\s+` in the Python).
        let in_query = query_padded.contains(&format!(" {word} "));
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

/// Python `_entry_score`: the weighted composite. Only the relative order of scores matters.
pub fn entry_score(
    entry: &Entry,
    artist: Option<&str>,
    title: Option<&str>,
    query: &str,
    orig_rank: usize,
) -> f64 {
    let et = nonempty(&entry.title);
    let title_s = title_score(et, artist, title);
    let chan_s = channel_score(entry, artist);
    let dur_s = duration_score(entry.duration);
    let var_s = variant_adjustment(et, query);
    let vc = entry.view_count.unwrap_or(0);
    let view_s = ((vc + 1) as f64).log10() / 10.0;
    let rank_s = 1.0 / (1.0 + orig_rank as f64 * 0.1);
    2.5 * title_s + 2.0 * chan_s + 0.5 * dur_s + var_s + 0.3 * view_s + 0.2 * rank_s
}

/// Python `rank_entries`: dedupe by video id, score, and sort by score descending. The sort is stable,
/// so equal scores keep YouTube's order.
pub fn rank_entries(entries: &[Option<Entry>], query: &str) -> Vec<Ranked> {
    let (artist, title) = parse_query(query);
    let mut out: Vec<Ranked> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (rank, e) in entries.iter().enumerate() {
        let e = match e {
            Some(e) => e,
            None => continue,
        };
        let raw = [&e.url, &e.id]
            .into_iter()
            .find_map(|f| f.as_deref().filter(|s| !s.is_empty()));
        let url = match raw.and_then(normalize_url) {
            Some(u) => u,
            None => continue,
        };
        let vid = video_id_of(&url).unwrap_or_else(|| url.clone());
        if seen.contains(&vid) {
            continue;
        }
        seen.push(vid);
        let title_out = match e.title.as_deref().filter(|s| !s.is_empty()) {
            Some(t) => t.to_string(),
            None => "(no title)".to_string(),
        };
        let channel = [&e.channel, &e.uploader]
            .into_iter()
            .find_map(|f| f.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string();
        out.push(Ranked {
            url,
            title: title_out,
            channel,
            duration: e.duration,
            view_count: e.view_count,
            score: entry_score(e, artist.as_deref(), title.as_deref(), query, rank),
            rank,
        });
    }
    out.sort_by(|x, y| {
        y.score
            .partial_cmp(&x.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// Python `format_result_line`: the title, then `channel · m:ss · views views`. `idx` gives a `{:>2}. `
/// prefix when present.
pub fn format_result_line(r: &Ranked, idx: Option<usize>) -> String {
    let n = match idx {
        Some(i) => format!("{i:>2}. "),
        None => String::new(),
    };
    let dur = format_duration(r.duration);
    let views = format_views(r.view_count);
    format!(
        "{n}{}\n      {} · {dur} · {views} views",
        r.title, r.channel
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f64, want: f64) -> bool {
        (got - want).abs() < 1e-9
    }

    #[test]
    fn similarity_pins_autojunk_python_values() {
        // python3 -I: youtube.search._similarity on these two strings (b is over 200 chars, so autojunk).
        let a = "abcdefghij".repeat(30) + "xyz";
        let b = "abcdefghij".repeat(25) + &"qrstuvwxyz".repeat(4);
        assert!(close(similarity(&a, &b), 0.8431703204047217));
    }

    #[test]
    fn variant_adjustment_matches_python() {
        assert!(close(
            variant_adjustment("Karma Police (Live at X) remix", "karma police live"),
            0.7
        ));
        assert!(close(
            variant_adjustment("Karma Police - Lyrics video", "karma police"),
            -0.8
        ));
        assert!(close(
            variant_adjustment("Sped up version, 8D audio", "radiohead"),
            -0.6
        ));
        assert_eq!(variant_adjustment("", "x"), 0.0);
    }

    #[test]
    fn rank_entries_matches_python_order_and_scores() {
        let ents = vec![
            Some(Entry {
                title: Some("Radiohead - Karma Police".into()),
                channel: Some("Radiohead".into()),
                duration: Some(262.0),
                view_count: Some(5_000_000),
                url: Some("https://www.youtube.com/watch?v=aaa".into()),
                ..Default::default()
            }),
            Some(Entry {
                title: Some("Karma Police (Cover)".into()),
                channel: Some("Some guy".into()),
                duration: Some(200.0),
                view_count: Some(1200),
                url: Some("bbb".into()),
                ..Default::default()
            }),
            Some(Entry {
                title: Some("Karma Police".into()),
                channel: Some("Radiohead - Topic".into()),
                id: Some("ccc".into()),
                ..Default::default()
            }),
            // Duplicate video id: dropped.
            Some(Entry {
                title: Some("Karma Police".into()),
                channel: Some("Radiohead - Topic".into()),
                id: Some("ccc".into()),
                ..Default::default()
            }),
        ];
        let got = rank_entries(&ents, "Radiohead - Karma Police");
        let urls: Vec<&str> = got.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://www.youtube.com/watch?v=aaa",
                "https://www.youtube.com/watch?v=ccc",
                "https://www.youtube.com/watch?v=bbb"
            ]
        );
        assert!(close(got[0].score, 5.200969102735847));
        assert!(close(got[1].score, 4.191666666666667));
        assert!(close(got[2].score, 1.774204472040269));
        assert_eq!(got[1].rank, 2);
        assert_eq!(got[1].channel, "Radiohead - Topic");
    }
}
