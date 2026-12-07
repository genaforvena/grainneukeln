//! `difflib.SequenceMatcher(None, a, b).ratio()` for the normalized ASCII strings of `youtube/search.py`
//! (`_similarity`). A port of CPython's `SequenceMatcher` with `isjunk=None` and `autojunk=True`:
//! for `b` of 200 or more elements, any element occurring more than `len(b) // 100 + 1` times is
//! "popular" and is dropped from the index, but matches still extend across it. Input must be ASCII
//! (the output of the Python `_norm`), so bytes are the elements.

use std::collections::HashMap;

/// `2.0 * M / T`, where `M` is the number of matched elements over all matching blocks and `T` is
/// `len(a) + len(b)`. Both empty gives `1.0`, as in CPython.
pub fn ratio(a: &[u8], b: &[u8]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    let matches: usize = matching_blocks(a, b).iter().map(|&(_, _, k)| k).sum();
    2.0 * matches as f64 / total as f64
}

/// The `(i, j, size)` matching blocks of CPython's `get_matching_blocks`, in no particular order.
fn matching_blocks(a: &[u8], b: &[u8]) -> Vec<(usize, usize, usize)> {
    let b2j = build_b2j(b);
    let mut out = Vec::new();
    let mut queue = vec![(0, a.len(), 0, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = find_longest_match(a, b, &b2j, alo, ahi, blo, bhi);
        if k > 0 {
            out.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    out
}

/// Element -> ascending indices in `b`, with popular elements removed when `b` is long (autojunk).
fn build_b2j(b: &[u8]) -> HashMap<u8, Vec<usize>> {
    let mut b2j: HashMap<u8, Vec<usize>> = HashMap::new();
    for (i, &elt) in b.iter().enumerate() {
        b2j.entry(elt).or_default().push(i);
    }
    let n = b.len();
    if n >= 200 {
        let ntest = n / 100 + 1;
        b2j.retain(|_, idxs| idxs.len() <= ntest);
    }
    b2j
}

/// CPython `find_longest_match` with no junk: the longest match in `a[alo..ahi]` / `b[blo..bhi]`,
/// earliest in `a` then `b` on ties, extended over equal neighbours (including popular elements).
fn find_longest_match(
    a: &[u8],
    b: &[u8],
    b2j: &HashMap<u8, Vec<usize>>,
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len: HashMap<usize, usize> = HashMap::new();
    for (i, elt) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut newj2len: HashMap<usize, usize> = HashMap::new();
        if let Some(js) = b2j.get(elt) {
            for &j in js {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let k = j2len.get(&j.wrapping_sub(1)).copied().unwrap_or(0) + 1;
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
    // Extend backwards and forwards over equal elements (no junk, so every element qualifies).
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

#[cfg(test)]
mod tests {
    use super::ratio;

    #[test]
    fn identical_and_disjoint() {
        assert_eq!(ratio(b"abc", b"abc"), 1.0);
        assert_eq!(ratio(b"abc", b"xyz"), 0.0);
        assert_eq!(ratio(b"", b""), 1.0);
    }

    #[test]
    fn matches_python_difflib_small() {
        // python3 -I -c "from difflib import SequenceMatcher as S; print(S(None,'abcd efgh','abcdx efgh').ratio())"
        let r = ratio(b"abcd efgh", b"abcdx efgh");
        assert!((r - 0.9473684210526315).abs() < 1e-12, "got {r}");
    }
}
