//! The amc command-line grammar: `amc` tokens to an `AmcRequest`, the `l` length ops, and the
//! band, channel, stream and speed parsers. Pure: no audio, no I/O. Shared by the CLI bin and by the
//! oracle's golden comparison (`tests/`), which needs it reachable from a library target.

use std::path::PathBuf;

/// What the amc line asked for: the `seed <n>` token, the grain length from the `l` tokens and
/// the whole-track speed from `s` and the per-grain speed from `ss`. `length_ops` is empty when no
/// `l` token was given (the default base applies, see `resolve_length`); `speed` and `grain_speed`
/// are `None` when no `s` or `ss` token was given (1.0).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AmcRequest {
    pub seed: Option<u64>,
    pub length_ops: Vec<LengthOp>,
    pub speed: Option<f64>,
    pub grain_speed: Option<f64>,
    /// Band filter of the `c <low> <high>` token (Python `band_pass_filer`, Hz). `None` is no band.
    pub band: Option<(f64, f64)>,
    /// `c <low>,<high>;2:<low>,<high>` (Python cutter band list): one entry per channel, in order. `2:` reads
    /// `src2`. Set only by this form; the TUI `c <low> <high>` form stays in `band`.
    pub channels: Option<Vec<gk_mix::channels::Channel>>,
    /// `src2 <path>` (Python `src2`): the second source that `2:` channels read.
    pub src2: Option<PathBuf>,
    /// `m q` (quantized euclid mixer): `true` selects it; the rest of the `q` fields default to k=3, n=8, fill.
    pub quantized: bool,
    /// `m poly` (polyrhythm mixer): `true` selects it.
    pub poly: bool,
    /// `pr <spec>`: the poly streams (Python `streams`, `ratio[@length]` segments joined by `;`). `None`
    /// is the default 4 against 3. Banded segments (`:low-high`) are not ported yet.
    pub streams: Option<Vec<gk_mix::poly_plan::PolyStream>>,
    /// `m lib` (library mixer): `true` selects it. `lib sim|con` sets `lib_contrast` (default similarity),
    /// `lk <n>` sets `lib_clusters` (default 6).
    pub lib: bool,
    pub lib_contrast: Option<bool>,
    pub lib_clusters: Option<i64>,
    /// `ek <n>` (euclid hits, default 3) and `en <n>` (euclid steps, default 8); only with `m q`.
    pub euclid_k: Option<i64>,
    pub euclid_n: Option<i64>,
    /// `pat <name|spec>`, `cyc <beats>`, `rot <n>`, `acc <spec>` (Python `pattern`, `cycle_beats`, `rotation`,
    /// `accents`): a hit/rest pattern for `m q` in place of the euclid. `acc` also applies to the euclid
    /// E(k, n) when no `pat` is given. Only with `m q`.
    pub pattern: Option<String>,
    pub cycle_beats: Option<f64>,
    pub rotation: i64,
    pub accents: Option<String>,
    /// `fill` / `nofill` (gap-fill of the rest slots, default on); only with `m q`.
    pub fill: Option<bool>,
    /// `fg <dB>` (Python `fill_gain_db`, -60..0, default -6): the level of the fill grains below the hits.
    /// Used only with `m q`; `None` is the default.
    pub fill_gain_db: Option<f64>,
    /// Bare `snap` (Python `snap=True`): each `rw` grain is stretched to its slot (pitch kept).
    pub snap: bool,
    /// `env <0-50>`: the grain envelope, percent of the grain length on each edge (Python `env_pct`).
    pub env_pct: Option<f64>,
    /// `rv <0-1>`: the chance each grain is reversed (Python `reverse_prob`).
    pub reverse_prob: Option<f64>,
    /// `w <n>`: window divider (Python `window_divider`, TUI range 1-10; default 4). Only with `m rw`.
    pub window_divider: Option<usize>,
    /// `tl <seconds>|src` (Python `target_ms`): caps the `m rw` output at this length; `src` is the source
    /// length. The other mixers already canvas at the source length, so `tl` does nothing there (as Python).
    pub target_length: Option<TargetLength>,
    /// `sw <0-100>`: swing percent (Python `swing`). Only `m q` places grains with it; default 0 (straight).
    pub swing: Option<f64>,
}

/// The `tl` argument: `src` (the source length) or a length in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TargetLength {
    Source,
    Seconds(f64),
}

/// One `l` token, applied in order to the grain length as Python `set_length` does: `<ms>` sets it,
/// `*N` multiplies it and `/N` divides it. Resolved against the base by `resolve_length`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthOp {
    Set(i64),
    Mul(i64),
    Div(i64),
}

fn parse_length_op(arg: &str) -> Result<LengthOp, String> {
    let bad =
        || format!("amc token l takes <ms>, *N or /N with a positive whole number, got {arg:?}");
    if let Some(n) = arg.strip_prefix('*') {
        match n.parse::<i64>() {
            Ok(n) if n >= 1 => Ok(LengthOp::Mul(n)),
            _ => Err(bad()),
        }
    } else if let Some(n) = arg.strip_prefix('/') {
        match n.parse::<i64>() {
            Ok(n) if n >= 1 => Ok(LengthOp::Div(n)),
            _ => Err(bad()),
        }
    } else {
        match arg.parse::<i64>() {
            Ok(n) if n >= 1 && arg.bytes().all(|b| b.is_ascii_digit()) => Ok(LengthOp::Set(n)),
            _ => Err(bad()),
        }
    }
}

/// Resolve the `l` ops in order. `base` is the default grain length (Python `sample_length`, the
/// beat period when the source has one) and is only computed when an op needs it. Rust keeps whole
/// ms, so a `/N` that does not divide the current length evenly is rejected rather than rounded
/// (Python keeps a float).
pub fn resolve_length(ops: &[LengthOp], base: impl Fn() -> i64) -> Result<f64, String> {
    // Python keeps the grain length as a float (`sample_length = sample_length / 7`), so `/N` is exact
    // division here; the mixer takes `int(length)` for the slot and the float for the source cut end.
    let mut current: Option<f64> = None;
    for op in ops {
        let cur = match (op, current) {
            (LengthOp::Set(n), _) => *n as f64,
            (_, Some(c)) => c,
            (_, None) => base() as f64,
        };
        current = Some(match *op {
            LengthOp::Set(n) => n as f64,
            LengthOp::Mul(n) => {
                let v = cur * n as f64;
                if !v.is_finite() {
                    return Err(format!("amc token l *{n} on {cur} ms overflows"));
                }
                v
            }
            LengthOp::Div(n) => cur / n as f64,
        });
    }
    Ok(current.unwrap_or_else(|| base() as f64))
}

/// The whole-ms slot length the mixers take for a resolved `l` length. Refuses a fraction until the
/// float cut end is wired through the grain plan (`docs/parity-matrix.md` row 66).
pub fn whole_ms(length: f64) -> Result<i64, String> {
    if length.fract() != 0.0 {
        return Err(format!(
            "amc length {length} ms is not a whole number of ms; the float slice end is not ported yet"
        ));
    }
    Ok(length as i64)
}

/// Parse an `s`/`ss` argument: a float in 0.1-10 inclusive, as Python `_num(float, ..., 0.1, 10.0)`.
/// NaN fails the range test, so it is rejected too.
fn parse_speed(key: &str, arg: &str) -> Result<f64, String> {
    let v: f64 = arg
        .parse()
        .map_err(|_| format!("amc token {key} takes a number 0.1-10, got {arg:?}"))?;
    if (0.1..=10.0).contains(&v) {
        Ok(v)
    } else {
        Err(format!(
            "amc token {key} takes a number 0.1-10, got {arg:?}"
        ))
    }
}

/// A slot string may be written with spaces and bars (`pat "x..x.x.. | x.x..x.."`, docs/PARAMETERS.md). The line
/// is split on whitespace, so the pieces after `pat` are glued back while they are slot glyphs and a bar is
/// involved. An unbarred slot string is left alone, so a number after it stays its own token.
fn join_barred_slots(tokens: Vec<&str>) -> Vec<String> {
    const GLYPHS: &str = "xX1#o.-_0|";
    let is_piece = |t: &str| !t.is_empty() && t.chars().all(|c| GLYPHS.contains(c));
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        i += 1;
        out.push(t.to_string());
        if t == "pat" && i < tokens.len() && is_piece(tokens[i]) {
            let mut spec = tokens[i].to_string();
            i += 1;
            while i < tokens.len()
                && is_piece(tokens[i])
                && (spec.contains('|') || tokens[i].contains('|'))
            {
                spec.push(' ');
                spec.push_str(tokens[i]);
                i += 1;
            }
            out.push(spec);
        }
    }
    out
}

/// Parse the amc command line for M1. Accepted: `amc` alone, `amc m rw` (the M1 mixer, stated
/// explicitly), then any run of the `seed <n>` and `l <ms>|*N|/N` tokens. Every other amc token
/// (`s`, `m q`, `c`, ...) is outside M1 and is rejected by name, so the parity-matrix row that is
/// still `todo` is visible in the error. `seed <n>` sets the seed the same as `--seed`.
pub fn parse_amc_line(line: &str) -> Result<AmcRequest, String> {
    let mut tokens = line.split_whitespace();
    match tokens.next() {
        Some("amc") => {}
        _ => {
            return Err(format!(
                "command string {line:?} does not start with \"amc\""
            ))
        }
    }
    // The mixer is a state token (Python `m rw|q|poly|lib`), so its place in the line is free: it is taken
    // out wherever it stands and the remaining tokens are read in order.
    let owned = join_barred_slots(tokens.collect());
    let mut rest: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut req = AmcRequest::default();
    if let Some(at) = rest
        .windows(2)
        .position(|w| w[0] == "m" && matches!(w[1], "rw" | "q" | "poly" | "lib"))
    {
        let mut take = 2;
        match rest[at + 1] {
            "q" => req.quantized = true,
            "poly" => req.poly = true,
            "lib" => {
                req.lib = true;
                // `m lib con` / `m lib sim` (Python `lib con|sim` after the mode): its argument is taken with
                // the mode, so it is not read as a stray token. Other tokens after `m lib` stay in order.
                if let Some(&sub @ ("sim" | "similarity" | "con" | "contrast")) = rest.get(at + 2) {
                    req.lib_contrast = Some(matches!(sub, "con" | "contrast"));
                    take = 3;
                }
            }
            _ => {}
        }
        rest.drain(at..at + take);
    }
    // A valid mode was taken out above, so any `m` left here names a mode that does not exist.
    if let Some(bad) = rest.windows(2).find(|w| w[0] == "m") {
        return Err(format!(
            "amc mode {:?} is not a mixer mode: use m rw, m q, m poly or m lib (see docs/PARAMETERS.md)",
            bad[1]
        ));
    }
    let mut tail: &[&str] = &rest;
    loop {
        if let ["c", "raw", after @ ..] = tail {
            // Python `c raw` (tui/amc.py parse_bands): one bypass band 0..15000, the same as no `c` at all.
            req.band = None;
            tail = after;
            continue;
        }
        if let ["c", spec, after @ ..] = tail {
            if spec.contains(',') || spec.contains(';') {
                req.channels = Some(parse_channels(spec)?);
                tail = after;
                continue;
            }
        }
        if let ["src2", path, after @ ..] = tail {
            req.src2 = Some(PathBuf::from(path));
            tail = after;
            continue;
        }
        if let ["c", low, high, after @ ..] = tail {
            req.band = Some((parse_hz("c", low)?, parse_hz("c", high)?));
            tail = after;
            continue;
        }
        if let ["snap", after @ ..] = tail {
            req.snap = true;
            tail = after;
            continue;
        }
        if let ["nosnap", after @ ..] = tail {
            // Python `nosnap` (state snap = False): the default, so it only cancels an earlier `snap`.
            req.snap = false;
            tail = after;
            continue;
        }
        if let [flag @ ("fill" | "nofill"), after @ ..] = tail {
            req.fill = Some(*flag == "fill");
            tail = after;
            continue;
        }
        let [key, arg, after @ ..] = tail else { break };
        match *key {
            "env" => {
                let v: f64 = arg
                    .parse()
                    .map_err(|_| format!("amc token env takes a number 0-50, got {arg:?}"))?;
                if !(0.0..=50.0).contains(&v) {
                    return Err(format!("amc token env takes a number 0-50, got {arg:?}"));
                }
                req.env_pct = Some(v);
            }
            "tl" => {
                req.target_length = Some(if *arg == "src" {
                    TargetLength::Source
                } else {
                    let v: f64 = arg.parse().ok().filter(|v: &f64| *v > 0.0 && v.is_finite()).ok_or_else(|| {
                        format!("amc token tl takes seconds > 0 or src, got {arg:?}")
                    })?;
                    TargetLength::Seconds(v)
                });
            }
            "w" => {
                let v = arg.parse::<usize>().ok().filter(|v| *v >= 1).ok_or_else(|| {
                    format!("amc token w takes a whole number >= 1, got {arg:?}")
                })?;
                req.window_divider = Some(v);
            }
            "fg" => {
                let v: f64 = arg
                    .parse()
                    .map_err(|_| format!("amc token fg takes a number -60-0, got {arg:?}"))?;
                if !(-60.0..=0.0).contains(&v) {
                    return Err(format!("amc token fg takes a number -60-0, got {arg:?}"));
                }
                req.fill_gain_db = Some(v);
            }
            "sw" => {
                let v: f64 = arg
                    .parse()
                    .map_err(|_| format!("amc token sw takes a number 0-100, got {arg:?}"))?;
                if !(0.0..=100.0).contains(&v) {
                    return Err(format!("amc token sw takes a number 0-100, got {arg:?}"));
                }
                req.swing = Some(v);
            }
            "rv" => {
                let v: f64 = arg
                    .parse()
                    .map_err(|_| format!("amc token rv takes a number 0-1, got {arg:?}"))?;
                if !(0.0..=1.0).contains(&v) {
                    return Err(format!("amc token rv takes a number 0-1, got {arg:?}"));
                }
                req.reverse_prob = Some(v);
            }
            "pr" => req.streams = Some(parse_streams(arg)?),
            "seed" => {
                req.seed = Some(arg.parse::<u64>().map_err(|_| {
                    format!("amc token seed takes a whole number, got {arg:?}")
                })?);
            }
            "l" => {
                req.length_ops.push(parse_length_op(arg)?);
            }
            "lib" => {
                req.lib_contrast = Some(match *arg {
                    "sim" | "similarity" => false,
                    "con" | "contrast" => true,
                    _ => return Err(format!("amc token lib takes sim or con, got {arg:?}")),
                });
            }
            "lk" => {
                let v = arg.parse::<i64>().ok().filter(|v| (1..=64).contains(v)).ok_or_else(|| {
                    format!("amc token lk takes a whole number 1-64, got {arg:?}")
                })?;
                req.lib_clusters = Some(v);
            }
            "s" => req.speed = Some(parse_speed(key, arg)?),
            "ss" => req.grain_speed = Some(parse_speed(key, arg)?),
            "ek" | "en" => {
                let v = arg.parse::<i64>().ok().filter(|v| *v >= 1).ok_or_else(|| {
                    format!("amc token {key} takes a whole number >= 1, got {arg:?}")
                })?;
                if *key == "ek" {
                    req.euclid_k = Some(v);
                } else {
                    req.euclid_n = Some(v);
                }
            }
            "pat" => req.pattern = Some(arg.to_string()),
            "cyc" => {
                let v = arg.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite()).ok_or_else(|| {
                    format!("amc token cyc takes a number of beats > 0, got {arg:?}")
                })?;
                req.cycle_beats = Some(v);
            }
            "rot" => {
                req.rotation = arg.parse::<i64>().map_err(|_| {
                    format!("amc token rot takes a whole number, got {arg:?}")
                })?;
            }
            "acc" => req.accents = Some(arg.to_string()),
            // Python's config_automix reads no `d` token: it is accepted and ignored, so the line renders
            // exactly as the same line without it (docs/parity-matrix.md, pattern grammar row).
            "d" => {}
            other => {
                return Err(format!(
                    "amc token {other:?} is not in M1 scope (M1 accepts \"amc\", \"amc m rw\", \"seed <n>\", \"l <ms>|*N|/N\", \"c <low> <high>\" and \"ss\"; see docs/parity-matrix.md)"
                ))
            }
        }
        tail = after;
    }
    if let [key] = tail {
        return Err(format!("amc token {key:?} is missing its argument"));
    }
    if req.streams.is_some() && !req.poly {
        return Err("amc token pr is only for \"amc m poly\"".to_string());
    }
    if req.poly && (req.euclid_k.is_some() || req.euclid_n.is_some() || req.fill.is_some()) {
        return Err("amc tokens ek, en, fill and nofill are not for \"amc m poly\"".to_string());
    }
    if !req.lib && (req.lib_contrast.is_some() || req.lib_clusters.is_some()) {
        return Err("amc tokens lib and lk are only for \"amc m lib\"".to_string());
    }
    if !req.quantized && (req.euclid_k.is_some() || req.euclid_n.is_some() || req.fill.is_some()) {
        return Err("amc tokens ek, en, fill and nofill are only for \"amc m q\"".to_string());
    }
    let has_pattern_tokens = req.pattern.is_some()
        || req.cycle_beats.is_some()
        || req.rotation != 0
        || req.accents.is_some();
    if !req.quantized && has_pattern_tokens {
        return Err("amc tokens pat, cyc, rot and acc are only for \"amc m q\"".to_string());
    }
    // `cyc`, `rot` and `acc` without `pat` act on the current E(k,n) (Python cutter
    // `resolve_pattern(euclidean(ek, en), cyc, rot, acc)`; golden rot_render_golden.json).
    if req.pattern.is_some() && (req.euclid_k.is_some() || req.euclid_n.is_some()) {
        return Err("amc tokens ek and en cannot be combined with pat".to_string());
    }
    Ok(req)
}

/// Python `parse_stream_spec` for the `pr` token: `ratio[@length]` segments joined by `;`, e.g. `4;3`
/// or `3@120;2@80`, each optionally `:low-high` for its one band (Python `parse_stream_spec`).
fn parse_streams(spec: &str) -> Result<Vec<gk_mix::poly_plan::PolyStream>, String> {
    let bad = || format!("amc token pr takes ratio[@length] segments joined by ';', got {spec:?}");
    let mut streams = Vec::new();
    for seg in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (head, band) = seg.split_once(':').unwrap_or((seg, ""));
        // `:low-high` is the stream's one band (Python `parse_stream_spec`: `ChannelConfig(int(low), int(high))`).
        let band = if band.is_empty() {
            None
        } else {
            let (low, high) = band.split_once('-').ok_or_else(bad)?;
            let channels = parse_channels(&format!("{low},{high}")).map_err(|_| bad())?;
            channels.first().and_then(|c| c.band)
        };
        let (ratio, length) = head.split_once('@').unwrap_or((head, ""));
        let ratio = ratio.trim().parse::<i64>().map_err(|_| bad())?;
        let length_ms = if length.is_empty() {
            None
        } else {
            let l = length.trim().parse::<f64>().map_err(|_| bad())?;
            if !l.is_finite() {
                return Err(bad());
            }
            Some(l)
        };
        streams.push(gk_mix::poly_plan::PolyStream {
            ratio,
            length_ms,
            band,
        });
    }
    if streams.is_empty() {
        return Err(bad());
    }
    Ok(streams)
}

/// The Python cutter band list `low,high;2:low,high` (`cutter/sample_cut_tool.py`): whole Hz edges, `2:` marks
/// a channel that reads `src2`. An edge of 0 becomes 1 Hz, as Python's `ChannelConfig` does.
pub fn parse_channels(spec: &str) -> Result<Vec<gk_mix::channels::Channel>, String> {
    let bad = || format!("amc token c takes <low>,<high> bands separated by \";\", got {spec:?}");
    let edge = |s: &str| -> Result<f64, String> {
        let v: i64 = s.trim().parse().map_err(|_| bad())?;
        if v < 0 {
            return Err(bad());
        }
        Ok(v.max(1) as f64)
    };
    spec.split(';')
        .map(|seg| {
            let (source2, body) = match seg.strip_prefix("2:") {
                Some(rest) => (true, rest),
                None => (false, seg),
            };
            let (low, high) = body.split_once(',').ok_or_else(bad)?;
            Ok(gk_mix::channels::Channel {
                band: Some((edge(low)?, edge(high)?)),
                source2,
            })
        })
        .collect()
}

/// A band edge in Hz for the `c` token: a positive finite number.
fn parse_hz(key: &str, arg: &str) -> Result<f64, String> {
    match arg.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
        _ => Err(format!(
            "amc token {key} takes a frequency in Hz, got {arg:?}"
        )),
    }
}

#[cfg(test)]
mod pattern_token_tests {
    use super::{parse_amc_line, AmcRequest};

    #[test]
    fn pat_cyc_rot_parse_with_m_q() {
        let r = parse_amc_line("amc m q pat clave32 rot 4 cyc 2 seed 7").expect("parses");
        assert_eq!(r.pattern.as_deref(), Some("clave32"));
        assert_eq!(r.cycle_beats, Some(2.0));
        assert_eq!(r.rotation, 4);
    }

    #[test]
    fn barred_slot_string_with_spaces_parses_as_one_pattern() {
        // The docs/PARAMETERS.md example: the spaced form is the same pattern as the unspaced one.
        let spaced = parse_amc_line("amc m q pat x..x.x.. | x.x..x.. cyc 4").expect("parses");
        let joined = parse_amc_line("amc m q pat x..x.x..|x.x..x.. cyc 4").expect("parses");
        // Spaces and bars are ignored by the slot reader, so the two spellings must read the same slots.
        let slots = |r: &AmcRequest| r.pattern.as_ref().map(|s| s.replace([' ', '|'], ""));
        assert_eq!(slots(&spaced), slots(&joined));
        assert_eq!(slots(&spaced).as_deref(), Some("x..x.x..x.x..x.."));
        assert_eq!(spaced.cycle_beats, joined.cycle_beats);
        // An unbarred slot string still stops at the next token, and a named pattern is untouched.
        let plain = parse_amc_line("amc m q pat x..x..x. 2").is_err();
        assert!(
            plain,
            "a stray number after an unbarred slot string is still rejected"
        );
        assert!(parse_amc_line("amc m q pat bembe cyc 4").is_ok());
    }

    #[test]
    fn pattern_tokens_need_m_q_and_pat() {
        assert!(parse_amc_line("amc pat clave32").is_err());
        assert!(parse_amc_line("amc m q pat clave32 ek 3").is_err());
        assert!(parse_amc_line("amc m q pat clave32 cyc 0").is_err());
    }

    #[test]
    fn d_token_is_an_explicit_no_op() {
        // Python config_automix never reads `d` (oracle, porter #282/#283): the line parses to the same
        // request as the line without it, so it renders identically.
        let with_d = parse_amc_line("amc m q pat clave32 rot 4 d 49 seed 24204").expect("parses");
        let without_d = parse_amc_line("amc m q pat clave32 rot 4 seed 24204").expect("parses");
        assert_eq!(with_d, without_d);
    }

    #[test]
    fn acc_parses_on_the_euclid_path_without_pat() {
        // Python accepts `acc` on the E(k, n) fill path (oracle golden fill_acc_render_golden.json).
        let r = parse_amc_line("amc m q ek 3 en 8 fill acc -4,0 seed 24204").expect("parses");
        assert_eq!(r.accents.as_deref(), Some("-4,0"));
        assert!(r.pattern.is_none());
        // `rot` without `pat` rotates E(k,n) (golden rot_render_golden.json): it parses.
        let r = parse_amc_line("amc m q rot 2 seed 7").expect("parses");
        assert_eq!(r.rotation, 2);
        assert!(r.pattern.is_none());
    }

    #[test]
    fn cyc_parses_on_the_euclid_path_without_pat() {
        // Python accepts `cyc` on the E(k, n) path (oracle golden cyc_render_golden.json).
        let r = parse_amc_line("amc m q ek 3 en 8 cyc 4 seed 24204").expect("parses");
        assert_eq!(r.cycle_beats, Some(4.0));
        assert!(r.pattern.is_none());
    }

    #[test]
    fn unknown_mixer_mode_names_the_valid_modes() {
        let err = parse_amc_line("amc m qq seed 1").expect_err("qq is not a mode");
        assert!(
            err.contains("\"qq\"") && err.contains("m rw, m q, m poly or m lib"),
            "{err}"
        );
        assert!(!err.contains("M1 scope"), "{err}");
    }
}
