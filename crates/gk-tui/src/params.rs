//! The params panel's model (Python `tui/widgets/params_panel.py`): the sample-length entry (`/N`, `*N` or a bare
//! number of ms) and the validation of the seven fields on Apply. Pure: no widgets, so a headless test can drive it.
//!
//! Python behaviour kept on purpose:
//! - `/N` and `*N` transform the CURRENT value; the base is whatever the field held, not the beat.
//! - `round` is Python's round-half-to-even (`f64::round_ties_even`), so `/3` of 500 is 167 and `/2` of 5 is 2.
//! - Apply is partial: every field that validates is written, every field that does not is kept and reported.
//!
//! Python `float()` and `int()` digit underscores (`"1_000"`) are accepted, as in Python (`py_digits`).

/// The sample-length entry: `/N` and `*N` transform `current`, a bare number is absolute ms. Grain length is >= 1 ms.
pub fn resolve_length(raw: &str, current: i64) -> Result<i64, String> {
    if let Some((op, num)) = parse_op(raw) {
        if num == 0.0 {
            return Err("Sample length: cannot */÷ by 0".to_string());
        }
        let val = if op == '/' {
            current as f64 / num
        } else {
            current as f64 * num
        };
        return rounded_ms(val).ok_or_else(|| not_a_number_length(raw));
    }
    match py_digits(raw.trim()).parse::<f64>() {
        Ok(v) if v.is_finite() => rounded_ms(v).ok_or_else(|| not_a_number_length(raw)),
        _ => Err(not_a_number_length(raw)),
    }
}

/// Python `_OP_RE = ^\s*([*/])\s*(\d+(?:\.\d+)?)\s*$`, matched by hand.
fn parse_op(raw: &str) -> Option<(char, f64)> {
    let s = raw.trim();
    let mut chars = s.chars();
    let op = chars.next()?;
    if op != '/' && op != '*' {
        return None;
    }
    let num = chars.as_str().trim();
    let (int_part, frac_part) = match num.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (num, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(int_part) {
        return None;
    }
    if let Some(f) = frac_part {
        if !digits(f) {
            return None;
        }
    }
    num.parse::<f64>().ok().map(|n| (op, n))
}

/// Python `max(1, int(round(val)))`. A value that does not fit an i64 is refused rather than wrapped.
fn rounded_ms(val: f64) -> Option<i64> {
    if !val.is_finite() || val.abs() >= 9.0e18 {
        return None;
    }
    Some((val.round_ties_even() as i64).max(1))
}

fn not_a_number_length(raw: &str) -> String {
    format!("Sample length: not a number or /N, *N ({})", py_repr(raw))
}

/// The raw field values as the operator typed them, one per params input.
pub struct ParamsFields<'a> {
    pub speed: &'a str,
    pub sample_speed: &'a str,
    pub window_divider: &'a str,
    pub env_pct: &'a str,
    pub reverse_prob: &'a str,
    pub seed: &'a str,
    pub sample_length: &'a str,
}

/// The values the params panel writes into the session state.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamsValues {
    pub speed: f64,
    pub sample_speed: f64,
    pub window_divider: i64,
    pub sample_length_ms: i64,
    pub env_pct: f64,
    pub reverse_prob: f64,
    /// `None` is "unseeded": a blank seed is a legitimate value, not an error.
    pub seed: Option<i64>,
}

/// Python `apply_to_state()`: validate every field, write the ones that pass into `state`, and return the reasons
/// the others were refused. An empty list means the whole panel applied.
pub fn apply(state: &mut ParamsValues, fields: &ParamsFields) -> Vec<String> {
    let mut errors = Vec::new();
    let speed = float_field(fields.speed, 0.1, 10.0, "Speed", &mut errors);
    let sample_speed = float_field(fields.sample_speed, 0.1, 10.0, "Sample speed", &mut errors);
    let window_divider = int_field(fields.window_divider, 1, 10, "Window divider", &mut errors);
    let env_pct = float_field(fields.env_pct, 0.0, 50.0, "Envelope taper %", &mut errors);
    let reverse_prob = float_field(
        fields.reverse_prob,
        0.0,
        1.0,
        "Reverse probability",
        &mut errors,
    );

    let seed_raw = fields.seed.trim();
    let mut seed_ok = true;
    let mut seed = None;
    if !seed_raw.is_empty() {
        match py_digits(seed_raw).parse::<i64>() {
            Ok(v) => seed = Some(v),
            Err(_) => {
                errors.push(format!(
                    "Seed: not an integer ({}) — leave blank for unseeded",
                    py_repr(seed_raw)
                ));
                seed_ok = false;
            }
        }
    }

    let sample_length = match resolve_length(fields.sample_length, state.sample_length_ms) {
        Err(reason) => {
            errors.push(reason);
            None
        }
        Ok(v) if (1..=10_000_000).contains(&v) => Some(v),
        Ok(v) => {
            errors.push(format!("Sample length: {v} out of range 1-10000000"));
            None
        }
    };

    if let Some(v) = speed {
        state.speed = v;
    }
    if let Some(v) = sample_speed {
        state.sample_speed = v;
    }
    if let Some(v) = window_divider {
        state.window_divider = v;
    }
    if let Some(v) = env_pct {
        state.env_pct = v;
    }
    if let Some(v) = reverse_prob {
        state.reverse_prob = v;
    }
    if seed_ok {
        state.seed = seed;
    }
    if let Some(v) = sample_length {
        state.sample_length_ms = v;
    }
    errors
}

pub(crate) fn float_field(
    raw: &str,
    lo: f64,
    hi: f64,
    label: &str,
    errors: &mut Vec<String>,
) -> Option<f64> {
    match py_digits(raw.trim()).parse::<f64>() {
        Err(_) => {
            errors.push(format!("{label}: not a number ({})", py_repr(raw.trim())));
            None
        }
        Ok(v) if (lo..=hi).contains(&v) => Some(v),
        Ok(v) => {
            errors.push(format!(
                "{label}: {} out of range {}-{}",
                py_float(v),
                py_float(lo),
                py_float(hi)
            ));
            None
        }
    }
}

pub(crate) fn int_field(
    raw: &str,
    lo: i64,
    hi: i64,
    label: &str,
    errors: &mut Vec<String>,
) -> Option<i64> {
    match py_digits(raw.trim()).parse::<i64>() {
        Err(_) => {
            errors.push(format!("{label}: not an integer ({})", py_repr(raw.trim())));
            None
        }
        Ok(v) if (lo..=hi).contains(&v) => Some(v),
        Ok(v) => {
            errors.push(format!("{label}: {v} out of range {lo}-{hi}"));
            None
        }
    }
}

/// Python's `str(float)` for the values these messages show: `11.0`, `0.1`, `nan`, `inf`.
/// Python's `int()` and `float()` accept a `_` between two digits (`1_000`) and refuse it anywhere else. Returns the
/// text with those underscores removed, or the text unchanged when an underscore is misplaced, so it fails to parse.
pub(crate) fn py_digits(raw: &str) -> String {
    if !raw.contains('_') {
        return raw.to_string();
    }
    let chars: Vec<char> = raw.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if *c == '_' {
            let before = i > 0 && chars[i - 1].is_ascii_digit();
            let after = chars.get(i + 1).is_some_and(|n| n.is_ascii_digit());
            if !(before && after) {
                return raw.to_string();
            }
        }
    }
    raw.replace('_', "")
}

pub(crate) fn py_float(v: f64) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else if v.is_infinite() {
        let sign = if v > 0.0 { "" } else { "-" };
        format!("{sign}inf")
    } else {
        format!("{v:?}")
    }
}

/// Python's `repr(str)`: single quotes, unless the text holds a single quote and no double quote.
pub(crate) fn py_repr(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

/// The seven inputs as Python `refresh_from_state` writes them (`f"{x:g}"` for the floats, `str` for the ints, a
/// blank seed for unseeded). Python's compose shows floats with `str()` instead, so a fresh mount reads `12.0` where a
/// refresh reads `12`; both are kept as Python has them.
pub fn text_from_values(v: &ParamsValues) -> [String; 7] {
    [
        py_g(v.speed),
        py_g(v.sample_speed),
        v.window_divider.to_string(),
        v.sample_length_ms.to_string(),
        py_g(v.env_pct),
        py_g(v.reverse_prob),
        v.seed.map(|s| s.to_string()).unwrap_or_default(),
    ]
}

/// The inputs as Python's compose shows them on mount (`str(state.x)`): floats keep their `.0`, so a restored
/// `env_pct` of 12.0 reads `12.0` at launch and `12` only after a refresh (`text_from_values`).
pub fn mount_text_from_values(v: &ParamsValues) -> [String; 7] {
    [
        py_float(v.speed),
        py_float(v.sample_speed),
        v.window_divider.to_string(),
        v.sample_length_ms.to_string(),
        py_float(v.env_pct),
        py_float(v.reverse_prob),
        v.seed.map(|s| s.to_string()).unwrap_or_default(),
    ]
}

/// Python's `format(v, "g")`: six significant digits, trailing zeros dropped, scientific outside 1e-4..1e6.
pub(crate) fn py_g(v: f64) -> String {
    if !v.is_finite() {
        return py_float(v);
    }
    if v == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{v:.5e}");
    let (mant, exp) = sci.split_once('e').expect("{:e} always has an exponent");
    let exp: i32 = exp.parse().expect("{:e} exponent is an integer");
    if !(-4..6).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim_fraction(mant), exp.abs())
    } else {
        let decimals = (5 - exp) as usize;
        trim_fraction(&format!("{v:.decimals$}"))
    }
}

fn trim_fraction(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digit_underscores_follow_python_int_and_float() {
        assert_eq!(py_digits("1_000"), "1000");
        assert_eq!(py_digits("1_0.5_5"), "10.55");
        for bad in ["_1", "1_", "1__0", "1_.5", "1._5", "x_1"] {
            assert_eq!(py_digits(bad), bad, "{bad} must stay unparseable");
        }
        assert_eq!(
            float_field("1_000", 0.0, 2000.0, "Speed", &mut Vec::new()),
            Some(1000.0)
        );
        assert_eq!(
            int_field("1_0", 1, 64, "Euclid k", &mut Vec::new()),
            Some(10)
        );
    }

    #[test]
    fn mount_text_keeps_python_str_floats() {
        let v = ParamsValues {
            speed: 1.0,
            sample_speed: 1.5,
            window_divider: 6,
            sample_length_ms: 480,
            env_pct: 12.0,
            reverse_prob: 0.25,
            seed: None,
        };
        assert_eq!(
            mount_text_from_values(&v),
            ["1.0", "1.5", "6", "480", "12.0", "0.25", ""].map(String::from)
        );
    }

    #[test]
    fn refresh_text_matches_python_g_format() {
        let v = ParamsValues {
            speed: 12.0,
            sample_speed: 1.5,
            window_divider: 6,
            sample_length_ms: 480,
            env_pct: 8.0,
            reverse_prob: 0.25,
            seed: None,
        };
        assert_eq!(
            text_from_values(&v),
            ["12", "1.5", "6", "480", "8", "0.25", ""].map(String::from)
        );
        assert_eq!(
            text_from_values(&ParamsValues {
                seed: Some(-3),
                ..v
            })[6],
            "-3"
        );
        assert_eq!(py_g(0.00001), "1e-05");
        assert_eq!(py_g(1234567.0), "1.23457e+06");
        assert_eq!(py_g(0.1), "0.1");
        assert_eq!(py_g(100000.0), "100000");
    }

    fn state() -> ParamsValues {
        ParamsValues {
            speed: 1.0,
            sample_speed: 1.0,
            window_divider: 4,
            sample_length_ms: 500,
            env_pct: 8.0,
            reverse_prob: 0.0,
            seed: None,
        }
    }

    fn fields<'a>(sample_length: &'a str) -> ParamsFields<'a> {
        ParamsFields {
            speed: "1",
            sample_speed: "1",
            window_divider: "4",
            env_pct: "8",
            reverse_prob: "0",
            seed: "",
            sample_length,
        }
    }

    #[test]
    fn operators_transform_the_current_value_with_python_rounding() {
        // Python test_params_panel: /2 eighth, /3 triplet (166.67 rounds to 167), *2 half note.
        assert_eq!(resolve_length("/2", 500), Ok(250));
        assert_eq!(resolve_length("/3", 500), Ok(167));
        assert_eq!(resolve_length("*2", 500), Ok(1000));
        assert_eq!(resolve_length(" 320 ", 500), Ok(320));
        // Chainable: /2 then /2 is /4.
        let once = resolve_length("/2", 500).unwrap();
        assert_eq!(resolve_length("/2", once), Ok(125));
        // Round half to even, as Python's round(): 2.5 -> 2, 3.5 -> 4.
        assert_eq!(resolve_length("/2", 5), Ok(2));
        assert_eq!(resolve_length("*1.5", 3), Ok(4));
    }

    #[test]
    fn refused_entries_say_why_and_grain_length_stays_at_one_or_more() {
        assert_eq!(resolve_length("/1000", 500), Ok(1));
        assert_eq!(
            resolve_length("/0", 500),
            Err("Sample length: cannot */÷ by 0".to_string())
        );
        assert_eq!(
            resolve_length("beat", 500),
            Err("Sample length: not a number or /N, *N ('beat')".to_string())
        );
        assert!(resolve_length("inf", 500).is_err());
        assert!(resolve_length("nan", 500).is_err());
    }

    #[test]
    fn a_good_panel_applies_every_field() {
        let mut s = state();
        let mut f = fields("/2");
        f.speed = "1.5";
        f.window_divider = "6";
        f.seed = "42";
        assert_eq!(apply(&mut s, &f), Vec::<String>::new());
        assert_eq!(s.speed, 1.5);
        assert_eq!(s.window_divider, 6);
        assert_eq!(s.sample_length_ms, 250);
        assert_eq!(s.seed, Some(42));
    }

    #[test]
    fn env_and_reverse_fields_apply_to_state() {
        // Python tui/test_params_panel.py test_env_rv_apply_to_state: env "20" and reverse "0.6" are written.
        let mut s = state();
        let mut f = fields("500");
        f.env_pct = "20";
        f.reverse_prob = "0.6";
        assert_eq!(apply(&mut s, &f), Vec::<String>::new());
        assert_eq!(s.env_pct, 20.0);
        assert_eq!(s.reverse_prob, 0.6);
    }

    #[test]
    fn an_envelope_over_50_is_refused_and_not_written() {
        // Python tui/test_params_panel.py test_env_pct_out_of_range_reported_not_written: "80" is > 50.
        let mut s = state();
        let mut f = fields("320");
        f.env_pct = "80";
        let errors = apply(&mut s, &f);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_lowercase().contains("envelope"), "{errors:?}");
        assert_eq!(s.env_pct, 8.0, "refused envelope keeps the old value");
    }

    #[test]
    fn a_bad_field_is_reported_and_the_rest_still_apply() {
        let mut s = state();
        let mut f = fields("320");
        f.speed = "11";
        f.window_divider = "x";
        f.env_pct = "12";
        let errors = apply(&mut s, &f);
        assert_eq!(
            errors,
            vec![
                "Speed: 11.0 out of range 0.1-10.0".to_string(),
                "Window divider: not an integer ('x')".to_string(),
            ]
        );
        assert_eq!(s.speed, 1.0, "refused speed keeps the old value");
        assert_eq!(s.window_divider, 4, "refused divider keeps the old value");
        assert_eq!(s.env_pct, 12.0, "valid fields still apply");
        assert_eq!(s.sample_length_ms, 320);
    }

    #[test]
    fn reverse_probability_above_one_is_reported_and_not_written() {
        // Python test_params_panel test_reverse_prob_out_of_range_reported_not_written: 1.5 is refused, the default 0.0 stays.
        let mut s = state();
        let mut f = fields("500");
        f.reverse_prob = "1.5";
        let errors = apply(&mut s, &f);
        assert!(
            errors.iter().any(|e| e.contains("Reverse probability")),
            "got {errors:?}"
        );
        assert_eq!(s.reverse_prob, 0.0);
        f.reverse_prob = "1";
        assert!(apply(&mut s, &f).is_empty());
        assert_eq!(s.reverse_prob, 1.0);
    }

    #[test]
    fn a_blank_seed_is_unseeded_and_a_non_integer_seed_is_refused() {
        let mut s = state();
        s.seed = Some(7);
        assert!(apply(&mut s, &fields("500")).is_empty());
        assert_eq!(s.seed, None, "blank seed means unseeded, not an error");

        let mut f = fields("500");
        f.seed = "4.2";
        let mut s = state();
        s.seed = Some(7);
        assert_eq!(
            apply(&mut s, &f),
            vec!["Seed: not an integer ('4.2') — leave blank for unseeded".to_string()]
        );
        assert_eq!(s.seed, Some(7), "a refused seed keeps the old seed");
    }

    #[test]
    fn sample_length_range_is_checked_after_resolving() {
        let mut s = state();
        assert!(apply(&mut s, &fields("0.4")).is_empty());
        assert_eq!(
            s.sample_length_ms, 1,
            "0.4 rounds to 0 and then clamps to 1 ms, as Python's max(1, ...)"
        );

        let mut s = state();
        assert_eq!(
            apply(&mut s, &fields("10000001")),
            vec!["Sample length: 10000001 out of range 1-10000000".to_string()]
        );
        assert_eq!(
            s.sample_length_ms, 500,
            "a refused length keeps the old value"
        );
    }
}
