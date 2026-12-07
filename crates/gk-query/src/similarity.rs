//! Fuzzy title similarity as Python `youtube/search.py` `_similarity`: `_norm` both strings, then
//! `difflib.SequenceMatcher(None, a, b).ratio()`. This is a port of difflib's matching-block search
//! (longest block, then recurse on both sides) with its autojunk rule for `b` of 200 or more chars.

use std::collections::HashMap;

/// Python `_norm`: lowercase, every run of characters outside `a-z0-9` becomes one space, trimmed.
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

/// Python `SequenceMatcher(None, a, b).ratio()` on code points: `2*M/(len a + len b)`, where M is the
/// total size of the matching blocks. Both inputs are non-empty here (the caller checks).
pub fn ratio(a: &[char], b: &[char]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matched_chars(a, b) as f64 / total as f64
}

/// Python `_similarity`: 0.0 when either normalized string is empty, else the difflib ratio.
pub fn similarity(a: &str, b: &str) -> f64 {
    let a: Vec<char> = norm(a).chars().collect();
    let b: Vec<char> = norm(b).chars().collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    ratio(&a, &b)
}

/// `b2j`: positions of each element of `b`, ascending. With autojunk and `b` of 200 or more
/// elements, an element that appears more than `n // 100 + 1` times is popular and left out.
fn b2j_map(b: &[char]) -> HashMap<char, Vec<usize>> {
    let mut map: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, &c) in b.iter().enumerate() {
        map.entry(c).or_default().push(j);
    }
    let n = b.len();
    if n >= 200 {
        let ntest = n / 100 + 1;
        map.retain(|_, v| v.len() <= ntest);
    }
    map
}

/// difflib `find_longest_match` with no junk: the earliest-starting longest block of `a[alo..ahi]`
/// and `b[blo..bhi]`, as `(i, j, k)`. Ties keep the earliest `i`, then the earliest `j`.
fn longest_match(
    a: &[char],
    b: &[char],
    b2j: &HashMap<char, Vec<usize>>,
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len: HashMap<usize, usize> = HashMap::new();
    for (i, &ai) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut newj2len: HashMap<usize, usize> = HashMap::new();
        if let Some(js) = b2j.get(&ai) {
            for &j in js {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let k = if j == 0 {
                    0
                } else {
                    j2len.get(&(j - 1)).copied().unwrap_or(0)
                } + 1;
                newj2len.insert(j, k);
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len = newj2len;
    }
    // difflib then grows the block over equal elements on both sides, even popular ones that are
    // not in b2j (with no junk, this is the only way a zero-length start can grow past autojunk).
    while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
        besti -= 1;
        bestj -= 1;
        bestsize += 1;
    }
    while besti + bestsize < ahi
        && bestj + bestsize < bhi
        && a[besti + bestsize] == b[bestj + bestsize]
    {
        bestsize += 1;
    }
    (besti, bestj, bestsize)
}

/// Total size of difflib's matching blocks between `a` and `b`.
fn matched_chars(a: &[char], b: &[char]) -> usize {
    let b2j = b2j_map(b);
    let mut total = 0usize;
    let mut queue = vec![(0usize, a.len(), 0usize, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest_match(a, b, &b2j, alo, ahi, blo, bhi);
        if k == 0 {
            continue;
        }
        total += k;
        if alo < i && blo < j {
            queue.push((alo, i, blo, j));
        }
        if i + k < ahi && j + k < bhi {
            queue.push((i + k, ahi, j + k, bhi));
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_matches_python_norm() {
        assert_eq!(
            norm("Radiohead - Karma Police (COVER)"),
            "radiohead karma police cover"
        );
        assert_eq!(norm("  --Café_Tacvba!! "), "caf tacvba");
        assert_eq!(norm("!!!"), "");
    }

    #[test]
    fn similarity_matches_python_difflib_ratio() {
        // Values from Python: youtube/search.py _similarity with yt_dlp stubbed out.
        let cases: [(&str, &str, f64); 6] = [
            ("Radiohead - Karma Police", "Radiohead - Karma Police", 1.0),
            (
                "karma police",
                "Karma Police (Official Audio)",
                0.6153846153846154,
            ),
            (
                "Radiohead Karma Police",
                "radiohead karma",
                0.8108108108108109,
            ),
            ("abc", "xyz", 0.0),
            // b is 284 chars after norm (autojunk on): popular characters drop out of b2j.
            (
                &"Karma Police the quick brown fox jumps over the lazy dog ".repeat(5),
                &"karma police jumps over the lazy dog the quick brown fox ".repeat(5),
                0.045774647887323945,
            ),
            (
                "Radiohead - Karma Police (Official Video) [4K Remaster] Radiohead - Karma Police",
                "radiohead karma police",
                0.46808510638297873,
            ),
        ];
        for (a, b, want) in cases {
            let got = similarity(a, b);
            assert!(
                (got - want).abs() < 1e-12,
                "{a:?} {b:?}: got {got}, want {want}"
            );
        }
        assert_eq!(similarity("", "x"), 0.0);
    }
}
