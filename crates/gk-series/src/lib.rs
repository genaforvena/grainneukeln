//! Series runs for the grainneukeln Rust port: `[a,b,c]` lists and `[start:stop:step]` ranges in
//! an amc command, expanded into one plain token list per cartesian combination.
//!
//! Port of `automixer/series.py` (`parse_series_token`, `expand_amc_series`). Pure Rust, no
//! dependencies. The golden cases are in `tests/reference/series_golden.json` (oracle's); the same
//! cases are pinned in this crate's tests. Only the parsing is ported here, so a token that the
//! parser accepts expands exactly as Python's does.

use std::fmt;

/// A malformed series token (Python `SeriesError`). The message is the one Python would print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesError(pub String);

impl fmt::Display for SeriesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SeriesError {}

/// Params a series may sweep (Python `SERIES_PARAMS`).
pub const SERIES_PARAMS: &[&str] = &[
    "l", "s", "ss", "w", "m", "ek", "en", "sw", "fg", "lk", "lib", "pat", "cyc", "rot", "env",
    "rv", "seed",
];

/// Params the amc parser reads but a series cannot sweep (Python `NON_SWEEPABLE_PARAMS`).
pub const NON_SWEEPABLE_PARAMS: &[&str] = &["c", "pr", "acc", "src2"];

/// Python `_RANGE_RE` on an already stripped body: `num:num:num`, where a num is an optional
/// minus, digits, and an optional fraction. Returns the three numbers.
fn match_range(body: &str) -> Option<(f64, f64, f64)> {
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut nums = [0f64; 3];
    for (i, p) in parts.iter().enumerate() {
        let p = p.trim();
        if !is_num(p) {
            return None;
        }
        nums[i] = p.parse::<f64>().ok()?;
    }
    Some((nums[0], nums[1], nums[2]))
}

fn is_num(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    digits(int) && frac.is_none_or(digits)
}

/// Python `_fmt_num`: whole numbers print without a fraction (`2.0` -> `2`), others as the
/// shortest round-trip float (`2.5` -> `2.5`).
fn fmt_num(v: f64) -> String {
    if v == v.trunc() {
        format!("{}", v as i64)
    } else {
        format!("{v:?}")
    }
}

/// Python `_expand_range_body`: inclusive endpoints, step sign forced to the direction, and an
/// epsilon on the bound so float steps keep the endpoint.
fn expand_range(body: &str) -> Result<Vec<String>, SeriesError> {
    let (start, stop, mut step) = match_range(body.trim()).ok_or_else(|| {
        SeriesError(format!(
            "Not a numeric range (need start:stop:step): {body:?}"
        ))
    })?;
    if step == 0.0 {
        return Err(SeriesError(format!("Range step cannot be 0: {body:?}")));
    }
    if (stop < start && step > 0.0) || (stop > start && step < 0.0) {
        step = -step;
    }
    let eps = step.abs() * 1e-6;
    let mut vals = Vec::new();
    let mut v = start;
    if step > 0.0 {
        while v <= stop + eps {
            vals.push(fmt_num(v));
            v += step;
        }
    } else {
        while v >= stop - eps {
            vals.push(fmt_num(v));
            v += step;
        }
    }
    if vals.is_empty() {
        return Err(SeriesError(format!("Range is empty: {body:?}")));
    }
    Ok(vals)
}

/// Python `_split_top_level(body, ",")`: split on commas outside brackets and parens, strip each
/// piece, keep empty inner pieces, drop an empty last piece.
fn split_top_level(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in body.chars() {
        match ch {
            '[' | '(' => {
                depth += 1;
                cur.push(ch);
            }
            ']' | ')' => {
                depth = (depth - 1).max(0);
                cur.push(ch);
            }
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let last = cur.trim().to_string();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

/// Python `parse_series_token`: `None` when `tok` is not bracketed, otherwise the raw value strings
/// of the series (a range is expanded to its numbers).
pub fn parse_series_token(tok: &str) -> Result<Option<Vec<String>>, SeriesError> {
    if !(tok.len() >= 2 && tok.starts_with('[') && tok.ends_with(']')) {
        return Ok(None);
    }
    let body = tok[1..tok.len() - 1].trim();
    if body.is_empty() {
        return Err(SeriesError("Empty series token: []".to_string()));
    }
    if body.matches(':').count() == 2 && match_range(body).is_some() {
        return expand_range(body).map(Some);
    }
    let items = split_top_level(body);
    if items.len() < 2 {
        return Err(SeriesError(format!(
            "Series list needs at least 2 values: {tok:?}"
        )));
    }
    Ok(Some(items))
}

/// A token of an expanded amc command line: a plain value, or a placeholder for the series value
/// of `key` (Python's `("__series__", key)`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Slot {
    Plain(String),
    Series(String),
}

/// Python `expand_amc_series`: one token list per combination of the bracketed params, the last
/// param varying fastest. A token list with no series is returned unchanged as the only entry.
pub fn expand_amc_series(tokens: &[String]) -> Result<Vec<Vec<String>>, SeriesError> {
    if tokens.is_empty() {
        return Ok(vec![tokens.to_vec()]);
    }
    let mut skeleton: Vec<Slot> = tokens.iter().cloned().map(Slot::Plain).collect();
    let mut series: Vec<(String, Vec<String>)> = Vec::new();
    let mut i = 0;
    while i < skeleton.len() {
        let key = match &skeleton[i] {
            Slot::Plain(k) => k.clone(),
            Slot::Series(_) => {
                i += 1;
                continue;
            }
        };
        if SERIES_PARAMS.contains(&key.as_str()) && i + 1 < skeleton.len() {
            if let Slot::Plain(v) = &skeleton[i + 1] {
                if let Some(vals) = parse_series_token(v)? {
                    set_series(&mut series, &key, vals);
                    skeleton[i + 1] = Slot::Series(key);
                    i += 2;
                    continue;
                }
            }
        }
        i += 1;
    }

    // Python's second pass: a bracketed value after a non-sweepable key is a loud error, and a
    // bracketed token anywhere is parsed (so a malformed one raises even when unrelated).
    for j in 0..skeleton.len() {
        let Slot::Plain(tok) = &skeleton[j] else {
            continue;
        };
        if parse_series_token(tok)?.is_none() || j == 0 {
            continue;
        }
        if let Slot::Plain(prev) = &skeleton[j - 1] {
            if NON_SWEEPABLE_PARAMS.contains(&prev.as_str()) {
                return Err(SeriesError(format!(
                    "'{prev}' is read by the amc parser but is not sweepable, so the series {tok} \
                     cannot be expanded. Sweepable: {}",
                    sorted_params()
                )));
            }
        }
    }
    if series.is_empty() {
        return Ok(vec![tokens.to_vec()]);
    }

    // Keys in the order their placeholders first appear.
    let mut keys: Vec<String> = Vec::new();
    for slot in &skeleton {
        if let Slot::Series(k) = slot {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    // Cartesian product, first key slowest (Python's nested loops over the combinations).
    let mut combos: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for key in &keys {
        let vals = &series
            .iter()
            .find(|(k, _)| k == key)
            .expect("key was registered")
            .1;
        let mut next = Vec::new();
        for partial in &combos {
            for v in vals {
                let mut c = partial.clone();
                c.push((key.clone(), v.clone()));
                next.push(c);
            }
        }
        combos = next;
    }
    let results = combos
        .iter()
        .map(|combo| {
            skeleton
                .iter()
                .map(|slot| match slot {
                    Slot::Plain(t) => t.clone(),
                    Slot::Series(k) => combo
                        .iter()
                        .find(|(ck, _)| ck == k)
                        .expect("every placeholder key is in the combination")
                        .1
                        .clone(),
                })
                .collect()
        })
        .collect();
    Ok(results)
}

/// Python `describe_combination`: a one-line label of an expanded token list, `key+value` for each
/// series-eligible param (the value token is consumed whatever it is, as Python does), joined by `_`;
/// `"single"` when none matches. Tokens are plain strings here: Python's tuple check only skips
/// unexpanded `__series__` markers, which `expand_amc_series` never leaves in a combination.
pub fn describe_combination(tokens: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if SERIES_PARAMS.contains(&tok) && i + 1 < tokens.len() {
            parts.push(format!("{}{}", tok, tokens[i + 1]));
            i += 2;
            continue;
        }
        i += 1;
    }
    if parts.is_empty() {
        "single".to_string()
    } else {
        parts.join("_")
    }
}

fn set_series(series: &mut Vec<(String, Vec<String>)>, key: &str, vals: Vec<String>) {
    match series.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = vals,
        None => series.push((key.to_string(), vals)),
    }
}

fn sorted_params() -> String {
    let mut v: Vec<&str> = SERIES_PARAMS.to_vec();
    v.sort_unstable();
    v.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    // Cases pinned from tests/reference/series_golden.json (parse_series_token).
    #[test]
    fn parse_ranges_and_lists_match_golden() {
        assert_eq!(
            parse_series_token("[100:300:50]").unwrap(),
            Some(strs(&["100", "150", "200", "250", "300"]))
        );
        assert_eq!(
            parse_series_token("[300:100:50]").unwrap(),
            Some(strs(&["300", "250", "200", "150", "100"]))
        );
        assert_eq!(
            parse_series_token("[0.8:1.2:0.2]").unwrap(),
            Some(strs(&["0.8", "1", "1.2"]))
        );
        assert_eq!(
            parse_series_token("[100:300:100]").unwrap(),
            Some(strs(&["100", "200", "300"]))
        );
        assert_eq!(
            parse_series_token("[rw,q,poly]").unwrap(),
            Some(strs(&["rw", "q", "poly"]))
        );
        assert_eq!(
            parse_series_token("[/2,/3,/4]").unwrap(),
            Some(strs(&["/2", "/3", "/4"]))
        );
        assert_eq!(
            parse_series_token("[ 100 , 200 , 300 ]").unwrap(),
            Some(strs(&["100", "200", "300"]))
        );
        assert_eq!(
            parse_series_token("[100,200,300]").unwrap(),
            Some(strs(&["100", "200", "300"]))
        );
    }

    #[test]
    fn parse_non_series_is_none() {
        assert_eq!(parse_series_token("120").unwrap(), None);
        assert_eq!(parse_series_token("rw").unwrap(), None);
        assert_eq!(parse_series_token("0,250").unwrap(), None);
    }

    #[test]
    fn parse_errors_match_golden() {
        assert!(parse_series_token("[]").is_err());
        assert!(parse_series_token("[100]").is_err());
        assert!(parse_series_token("[100:200:0]").is_err());
    }

    // Cases pinned from tests/reference/series_golden.json (expand_amc_series).
    #[test]
    fn expand_matches_golden() {
        assert_eq!(
            expand_amc_series(&toks("amc l 120 w 8")).unwrap(),
            vec![toks("amc l 120 w 8")]
        );
        assert_eq!(
            expand_amc_series(&toks("amc l [/2,/3,/4]")).unwrap(),
            vec![toks("amc l /2"), toks("amc l /3"), toks("amc l /4")]
        );
        assert_eq!(
            expand_amc_series(&toks("amc s [0.8,1.0,1.2] ss [1.0,1.5]")).unwrap(),
            vec![
                toks("amc s 0.8 ss 1.0"),
                toks("amc s 0.8 ss 1.5"),
                toks("amc s 1.0 ss 1.0"),
                toks("amc s 1.0 ss 1.5"),
                toks("amc s 1.2 ss 1.0"),
                toks("amc s 1.2 ss 1.5"),
            ]
        );
        assert_eq!(
            expand_amc_series(&toks("amc l [100:200:50]")).unwrap(),
            vec![toks("amc l 100"), toks("amc l 150"), toks("amc l 200")]
        );
        assert_eq!(
            expand_amc_series(&toks("amc w 4 l [100,200]")).unwrap(),
            vec![toks("amc w 4 l 100"), toks("amc w 4 l 200")]
        );
    }

    #[test]
    fn unsweepable_key_is_an_error() {
        assert!(expand_amc_series(&toks("amc c [100,200]")).is_err());
    }

    #[test]
    fn describe_combination_matches_python_labels() {
        // Outputs of automixer/series.py describe_combination, run with python3 -I on 2026-12-07.
        let cases: &[(&[&str], &str)] = &[
            (&["amc", "l", "120", "w", "4", "s", "0.9"], "l120_w4_s0.9"),
            (&["amc"], "single"),
            (&["amc", "m", "rw", "l", "250", "env", "8"], "mrw_l250_env8"),
            (&["l", "1/2"], "l1/2"),
            (
                &["amc", "seed", "3", "l", "250", "l", "*2"],
                "seed3_l250_l*2",
            ),
            (&["amc", "c", "raw", "w", "4"], "w4"),
            (&["amc", "l", "w", "4"], "lw"),
            (&["w", "1e3", "s", "0.5"], "w1e3_s0.5"),
            (&["amc", "l", "120", "sw", "2.0"], "l120_sw2.0"),
            (&["amc", "seed"], "single"),
            (&["l"], "single"),
        ];
        for (tokens, want) in cases {
            assert_eq!(
                describe_combination(&toks(&tokens.join(" "))),
                *want,
                "tokens {tokens:?}"
            );
        }
    }

    #[test]
    fn describe_combination_matches_oracle_golden() {
        // tests/reference/series_label_golden.tsv, written by make_series_label_reference.py
        // (oracle). Each line: space-separated tokens, a tab, the Python label. Exact equality.
        let golden = include_str!("../../../tests/reference/series_label_golden.tsv");
        let mut checked = 0;
        for line in golden.lines().filter(|l| !l.starts_with('#')) {
            let (tokens, want) = line.split_once('\t').expect("tab-separated golden line");
            let tokens: Vec<String> = if tokens.is_empty() {
                Vec::new()
            } else {
                tokens.split(' ').map(str::to_string).collect()
            };
            assert_eq!(describe_combination(&tokens), want, "tokens {tokens:?}");
            checked += 1;
        }
        assert_eq!(checked, 22, "golden case count changed");
    }

    #[test]
    fn unknown_key_passes_through() {
        // A typo'd key is not an error: nothing downstream reads it (Python test contract).
        assert_eq!(
            expand_amc_series(&toks("amc z [1,2,3]")).unwrap(),
            vec![toks("amc z [1,2,3]")]
        );
    }
}
