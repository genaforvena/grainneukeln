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
