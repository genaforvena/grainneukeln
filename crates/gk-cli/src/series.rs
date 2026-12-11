//! Series runs for the amc line (Python `automixer/series.py`): a bracketed value sweeps one amc
//! parameter over a list (`[100,200,300]`) or an inclusive numeric range (`[100:300:50]`), and the
//! line expands to one render per cartesian combination. The expander is pure: it turns the amc
//! command line into plain amc lines, and each line then runs through the single-render path, so a
//! series render is byte-identical to the single render with the same resolved values.
//!
//! Limits of this port: the command line is split on whitespace before it reaches here, so a
//! bracket body cannot contain spaces (`[100,200]` works, `[100, 200]` does not). Only the keys the
//! Rust amc parser reads can be rendered; a swept key it does not read fails with its usual
//! UNSUPPORTED message on the first combination.

/// Keys a series may sweep (Python `SERIES_PARAMS`).
pub const SERIES_PARAMS: &[&str] = &[
    "l", "s", "ss", "w", "m", "ek", "en", "sw", "fg", "lk", "lib", "pat", "cyc", "rot", "env",
    "rv", "seed",
];

/// Keys read by the amc parser whose value is itself a list, so a bracket after them is an error
/// (Python `NON_SWEEPABLE_PARAMS`).
pub const NON_SWEEPABLE_PARAMS: &[&str] = &["c", "pr", "acc", "src2"];

/// One expanded amc line and the label that names it in the output file (`None` when the line is
/// not a series, so its output name is unchanged).
#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    pub label: Option<String>,
    pub line: String,
}

fn is_bracketed(tok: &str) -> bool {
    tok.len() >= 2 && tok.starts_with('[') && tok.ends_with(']')
}

/// A `start:stop:step` number: digits with an optional sign and decimal point, nothing else.
fn parse_range_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let ok = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
        && s.chars().any(|c| c.is_ascii_digit());
    if !ok {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Python `_fmt_num`: `2.0` → `2`, `2.5` → `2.5`.
fn fmt_num(v: f64) -> String {
    if v == v.trunc() {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Python `_expand_range_body`: inclusive endpoints, the step sign follows the direction, zero step
/// is rejected.
fn expand_range(body: &str) -> Result<Vec<String>, String> {
    let parts: Vec<&str> = body.split(':').collect();
    let (start, stop, mut step) = match parts.as_slice() {
        [a, b, c] => match (
            parse_range_number(a),
            parse_range_number(b),
            parse_range_number(c),
        ) {
            (Some(a), Some(b), Some(c)) => (a, b, c),
            _ => {
                return Err(format!(
                    "Not a numeric range (need start:stop:step): {body:?}"
                ))
            }
        },
        _ => {
            return Err(format!(
                "Not a numeric range (need start:stop:step): {body:?}"
            ))
        }
    };
    if step == 0.0 {
        return Err(format!("Range step cannot be 0: {body:?}"));
    }
    if stop < start && step > 0.0 || stop > start && step < 0.0 {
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
        return Err(format!("Range is empty: {body:?}"));
    }
    Ok(vals)
}

/// Python `parse_series_token`: `None` when the token is not bracketed, else the raw values.
pub fn parse_series_token(tok: &str) -> Result<Option<Vec<String>>, String> {
    if !is_bracketed(tok) {
        return Ok(None);
    }
    let body = tok[1..tok.len() - 1].trim();
    if body.is_empty() {
        return Err("Empty series token: []".to_string());
    }
    if body.matches(':').count() == 2 {
        return expand_range(body).map(Some);
    }
    let items: Vec<String> = body.split(',').map(|s| s.trim().to_string()).collect();
    if items.len() < 2 || items.iter().any(|s| s.is_empty()) {
        return Err(format!("Series list needs at least 2 values: {tok:?}"));
    }
    Ok(Some(items))
}

/// Python `expand_amc_series`: the token list with every bracketed sweepable value replaced by each
/// combination, the last swept key varying fastest. No bracket: one line, the input unchanged.
pub fn expand_tokens(tokens: &[&str]) -> Result<Vec<Vec<String>>, String> {
    // Skeleton: `Some(index into keys)` marks a swept slot, `None` a constant token.
    let mut keys: Vec<&str> = Vec::new();
    let mut values: Vec<Vec<String>> = Vec::new();
    let mut slots: Vec<Option<usize>> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if i > 0 && is_bracketed(tok) && NON_SWEEPABLE_PARAMS.contains(&tokens[i - 1]) {
            return Err(format!(
                "'{}' is read by the amc parser but is not sweepable, so the series {tok} cannot be expanded. Sweepable: {}",
                tokens[i - 1],
                SERIES_PARAMS.join(", ")
            ));
        }
        if SERIES_PARAMS.contains(&tok) && i + 1 < tokens.len() {
            if let Some(vals) = parse_series_token(tokens[i + 1])? {
                let idx = match keys.iter().position(|k| *k == tok) {
                    Some(idx) => {
                        values[idx] = vals;
                        idx
                    }
                    None => {
                        keys.push(tok);
                        values.push(vals);
                        keys.len() - 1
                    }
                };
                slots.push(None);
                slots.push(Some(idx));
                i += 2;
                continue;
            }
        }
        slots.push(None);
        i += 1;
    }
    if keys.is_empty() {
        return Ok(vec![tokens.iter().map(|s| s.to_string()).collect()]);
    }
    // Cartesian product, first key outermost.
    let mut combos: Vec<Vec<String>> = vec![Vec::new()];
    for vals in &values {
        let mut next = Vec::with_capacity(combos.len() * vals.len());
        for partial in &combos {
            for v in vals {
                let mut c = partial.clone();
                c.push(v.clone());
                next.push(c);
            }
        }
        combos = next;
    }
    Ok(combos
        .into_iter()
        .map(|combo| {
            tokens
                .iter()
                .zip(slots.iter())
                .map(|(tok, slot)| match slot {
                    Some(idx) => combo[*idx].clone(),
                    None => tok.to_string(),
                })
                .collect()
        })
        .collect())
}

/// Python `describe_combination`: `l120_w4_s0.9`, or `single` when no sweepable key is present.
pub fn describe_combination(tokens: &[String]) -> String {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if SERIES_PARAMS.contains(&tokens[i].as_str()) && i + 1 < tokens.len() {
            parts.push(format!("{}{}", tokens[i], tokens[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }
    if parts.is_empty() {
        "single".to_string()
    } else {
        parts.join("_")
    }
}

/// Expand an amc command line (`amc l [100,200] m rw`) into one combo per combination. A line with
/// no bracket gives one combo with no label.
pub fn expand_command_line(line: &str) -> Result<Vec<Combo>, String> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let expanded = expand_tokens(&tokens)?;
    if expanded.len() == 1 && !tokens.iter().any(|t| is_bracketed(t)) {
        return Ok(vec![Combo {
            label: None,
            line: line.to_string(),
        }]);
    }
    Ok(expanded
        .into_iter()
        .map(|toks| Combo {
            label: Some(describe_combination(&toks)),
            line: toks.join(" "),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn non_series_tokens_are_none() {
        for tok in ["120", "/2", "*3", "rw", "0.8", "amc", "0,250"] {
            assert_eq!(parse_series_token(tok), Ok(None), "{tok}");
        }
    }

    #[test]
    fn list_forms() {
        assert_eq!(
            parse_series_token("[100,200,300]"),
            Ok(Some(s(&["100", "200", "300"])))
        );
        assert_eq!(
            parse_series_token("[/2,/3,/4]"),
            Ok(Some(s(&["/2", "/3", "/4"])))
        );
        assert_eq!(
            parse_series_token("[rw,q,poly]"),
            Ok(Some(s(&["rw", "q", "poly"])))
        );
    }

    #[test]
    fn range_forms() {
        assert_eq!(
            parse_series_token("[100:300:50]"),
            Ok(Some(s(&["100", "150", "200", "250", "300"])))
        );
        assert_eq!(
            parse_series_token("[300:100:50]"),
            Ok(Some(s(&["300", "250", "200", "150", "100"])))
        );
        assert_eq!(
            parse_series_token("[0.8:1.2:0.2]"),
            Ok(Some(s(&["0.8", "1", "1.2"])))
        );
        assert_eq!(
            parse_series_token("[100:300:100]"),
            Ok(Some(s(&["100", "200", "300"])))
        );
    }

    #[test]
    fn malformed_series_are_errors() {
        assert!(parse_series_token("[]").is_err());
        assert!(parse_series_token("[100]").is_err());
        assert!(parse_series_token("[100:200:0]").is_err());
        assert!(parse_series_token("[1:5]").is_err());
        assert!(parse_series_token("[1e3:5:1]").is_err());
    }

    #[test]
    fn no_series_is_one_unlabelled_line() {
        let c = expand_command_line("amc l 120 w 8").unwrap();
        assert_eq!(
            c,
            vec![Combo {
                label: None,
                line: "amc l 120 w 8".into()
            }]
        );
    }

    #[test]
    fn single_param_list() {
        let c = expand_tokens(&["amc", "l", "[/2,/3,/4]"]).unwrap();
        assert_eq!(
            c,
            vec![
                s(&["amc", "l", "/2"]),
                s(&["amc", "l", "/3"]),
                s(&["amc", "l", "/4"]),
            ]
        );
    }

    #[test]
    fn cartesian_last_key_fastest() {
        let c = expand_tokens(&["amc", "s", "[0.8,1.0,1.2]", "ss", "[1.0,1.5]"]).unwrap();
        assert_eq!(c.len(), 6);
        assert_eq!(c[0], s(&["amc", "s", "0.8", "ss", "1.0"]));
        assert_eq!(c[1], s(&["amc", "s", "0.8", "ss", "1.5"]));
        assert_eq!(c[2], s(&["amc", "s", "1.0", "ss", "1.0"]));
        assert_eq!(c[5], s(&["amc", "s", "1.2", "ss", "1.5"]));
    }

    #[test]
    fn constants_stay_on_every_combination() {
        let c = expand_tokens(&["amc", "w", "4", "l", "[100,200]"]).unwrap();
        assert_eq!(
            c,
            vec![
                s(&["amc", "w", "4", "l", "100"]),
                s(&["amc", "w", "4", "l", "200"])
            ]
        );
    }

    #[test]
    fn three_params_make_eight() {
        let c = expand_tokens(&["amc", "l", "[1,2]", "w", "[3,4]", "s", "[5,6]"]).unwrap();
        assert_eq!(c.len(), 8);
    }

    #[test]
    fn unknown_key_with_bracket_passes_through() {
        let c = expand_tokens(&["amc", "z", "[1,2,3]"]).unwrap();
        assert_eq!(c, vec![s(&["amc", "z", "[1,2,3]"])]);
    }

    #[test]
    fn non_sweepable_key_with_bracket_is_error() {
        assert!(expand_tokens(&["amc", "c", "[0,250;0,300]"]).is_err());
        assert!(expand_tokens(&["amc", "pr", "[4;3,2]"]).is_err());
    }

    #[test]
    fn labels_name_each_combination() {
        let c = expand_command_line("amc l [120,250] seed [1,2]").unwrap();
        assert_eq!(c.len(), 4);
        assert_eq!(c[0].label.as_deref(), Some("l120_seed1"));
        assert_eq!(c[3].line, "amc l 250 seed 2");
        assert_eq!(c[3].label.as_deref(), Some("l250_seed2"));
    }

    #[test]
    fn describe_single_when_no_sweepable_key() {
        assert_eq!(describe_combination(&s(&["amc"])), "single");
        assert_eq!(
            describe_combination(&s(&["amc", "l", "120", "s", "0.9"])),
            "l120_s0.9"
        );
    }

    /// The CLI expander and the TUI's gk-series must agree on every combination, token for token, or a
    /// two-axis series would render different files from the TUI Run panel and the command line.
    #[test]
    fn two_axis_lines_expand_like_gk_series() {
        for line in [
            "amc m rw l [120,250] w [4,8] s [0.9,1.1] seed 3",
            "amc m q env [8,12] s [0.9,0.95] pat reel seed 3294",
            "amc m poly l [120,250,300] seed [1,2]",
        ] {
            let cli = expand_command_line(line).unwrap();
            let tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
            let tui = gk_series::expand_amc_series(&tokens).unwrap();
            let cli_tokens: Vec<Vec<String>> = cli
                .iter()
                .map(|c| c.line.split_whitespace().map(str::to_string).collect())
                .collect();
            assert_eq!(cli_tokens, tui, "{line}");
        }
    }
}
