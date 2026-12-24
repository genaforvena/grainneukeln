//! `gk lib SOURCE OUT.wav [flags]`: the separate library-mixer tool (docs/language.md, "`gk lib`").
//! Grains are cut on the floored beat grid, measured on four axes, rank-calibrated, clustered and
//! sequenced with the `sim`/`con` Markov walk, then rendered slot by slot. The edit list is the
//! legacy three-column log (`--dump-grains`). Writes the WAV and MP3 beside it through the same
//! level-and-write path as `gk -e`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gk_audio::Audio;

const USAGE: &str = "usage: gk lib SOURCE OUT.wav [--policy sim|con] [--clusters K] [--seed N]\n                      [--slice LEN] [--env PCT] [--speed R] [--tempo R]\n                      [--backwards P] [--band LOW HIGH]... [--dump-grains PATH]";

pub const HELP: &str = "\
gk lib — measured, clustered, sequenced grain walk over a source (docs/language.md)

Usage:
  gk lib SOURCE OUT.wav [--policy sim|con] [--clusters K] [--seed N]
                        [--slice LEN] [--env PCT] [--speed R] [--tempo R]
                        [--backwards P] [--band LOW HIGH]... [--dump-grains PATH]

Defaults: --policy sim --clusters 6 --seed 0 --slice *1 --env 8 --speed 1.0 --tempo 1.0
          --backwards 0, no band, no grain log.
--slice takes 250, 250ms, /N or *N beats; one beat is the median grid interval (120 ms if none).
--env is 0..50; --clusters is >= 1; --policy also accepts similarity/contrast.
--band may repeat (positive LOW < HIGH); each flag adds one band layer to every grain slot.
--speed is the per-grain legacy `ss` tempo change (slot lengths change); --tempo is the
whole-track pitch-preserving change on the finished mix.
--dump-grains writes `place_ms source_ms reversed` on the pre-speed, pre-tempo slot grid.
--pick N chooses search result N (1-based, default 1) when SOURCE is a search query;
--low-memory is accepted for compatibility and changes nothing.";

/// Parsed flags; positionals are SOURCE and OUT.wav.
struct Args {
    source: String,
    out: String,
    policy_contrast: bool,
    clusters: usize,
    seed: u64,
    slice: Slice,
    slice_written: String,
    env: f64,
    speed: f64,
    tempo: f64,
    backwards: f64,
    bands: Vec<(f64, f64)>,
    dump: Option<PathBuf>,
    pick: Option<usize>,
    list_inputs: bool,
}

enum Slice {
    Ms(i64),
    Divide(f64),
    Times(f64),
}

impl Slice {
    fn length_ms(&self, beat_ms: i64) -> i64 {
        match *self {
            Slice::Ms(v) => v,
            Slice::Divide(n) => (beat_ms as f64 / n).round() as i64,
            Slice::Times(n) => (beat_ms as f64 * n).round() as i64,
        }
    }
}

fn parse_args(words: &[String]) -> Result<Args, String> {
    let mut policy: Option<(bool, String)> = None;
    let mut clusters: Option<(usize, String)> = None;
    let mut seed: Option<(u64, String)> = None;
    let mut slice: Option<Slice> = None;
    let mut slice_written: Option<String> = None;
    let mut env: Option<(f64, String)> = None;
    let mut speed: Option<(f64, String)> = None;
    let mut tempo: Option<(f64, String)> = None;
    let mut backwards: Option<(f64, String)> = None;
    let mut bands: Vec<(f64, f64)> = Vec::new();
    let mut dump: Option<PathBuf> = None;
    let mut pick: Option<(usize, String)> = None;
    let mut list_inputs = false;
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    let value = |i: &mut usize, flag: &str, inline: Option<&str>| -> Result<String, String> {
        if let Some(v) = inline {
            return Ok(v.to_string());
        }
        *i += 1;
        words
            .get(*i)
            .cloned()
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    let mut detached_hint: Option<(&'static str, String)> = None;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (w, None),
        };
        match name {
            "--" if inline.is_none() => {
                positional.extend(words[i + 1..].iter().cloned());
                break;
            }
            "--policy" => {
                if policy.is_some() {
                    return Err("--policy given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let con = match v.as_str() {
                    "sim" | "similarity" => false,
                    "con" | "contrast" => true,
                    "" => {
                        return Err(
                            "--policy needs sim|con (or similarity|contrast) (e.g. --policy sim)"
                                .to_string(),
                        )
                    }
                    _ => {
                        return Err(format!(
                            "--policy takes sim or con (or similarity/contrast), got '{v}' (e.g. --policy sim)"
                        ))
                    }
                };
                policy = Some((con, v));
            }
            "--clusters" => {
                if clusters.is_some() {
                    return Err("--clusters given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let k: i64 = match v.parse() {
                    Ok(k) => k,
                    Err(_) => {
                        if non_finite_number(&v).is_some() {
                            return Err(format!(
                                "--clusters must be a finite whole number >= 1, got '{v}' (e.g. --clusters 6)"
                            ));
                        }
                        if let Ok(f) = v.parse::<f64>() {
                            if f < 1.0 {
                                return Err(format!(
                                    "--clusters must be >= 1, not '{v}' (e.g. --clusters 6)"
                                ));
                            }
                            if f.fract() != 0.0 || f < 9223372036854775808.0 {
                                return Err(format!(
                                    "--clusters must be a whole number >= 1, got '{v}' (e.g. --clusters 6)"
                                ));
                            }
                            return Err(format!(
                                "--clusters is too large, not '{v}' (e.g. --clusters 6)"
                            ));
                        }
                        match crate::integer_word_negative(&v) {
                            Some(true) => {
                                return Err(format!(
                                    "--clusters must be >= 1, not '{v}' (e.g. --clusters 6)"
                                ))
                            }
                            Some(false) => {
                                return Err(format!(
                                    "--clusters is too large, not '{v}' (e.g. --clusters 6)"
                                ))
                            }
                            None => {
                                return Err(format!(
                                    "--clusters must be a whole number >= 1, got '{v}' (e.g. --clusters 6)"
                                ))
                            }
                        }
                    }
                };
                if k < 1 {
                    return Err(format!(
                        "--clusters must be >= 1, not '{v}' (e.g. --clusters 6)"
                    ));
                }
                clusters = Some((k as usize, v));
            }
            "--seed" => {
                if seed.is_some() {
                    return Err("--seed given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let n: u64 = match v.parse() {
                    Ok(n) => n,
                    Err(_) => {
                        if non_finite_number(&v).is_some() {
                            return Err(format!(
                                "--seed must be a finite non-negative whole number, got '{v}' (e.g. --seed 7)"
                            ));
                        }
                        return Err(match crate::integer_word_negative(&v) {
                            Some(true) => format!(
                                "--seed must be a non-negative whole number, not '{v}' (e.g. --seed 7)"
                            ),
                            Some(false) => {
                                format!("--seed is too large, not '{v}' (e.g. --seed 7)")
                            }
                            None if v.parse::<f64>().ok().is_some_and(|f| f < 0.0) => {
                                format!(
                                    "--seed must be a non-negative whole number, not '{v}' (e.g. --seed 7)"
                                )
                            }
                            None => format!(
                                "--seed must be a non-negative whole number, got '{v}' (e.g. --seed 7)"
                            ),
                        });
                    }
                };
                seed = Some((n, v));
            }
            "--slice" => {
                if slice.is_some() {
                    return Err("--slice given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let parsed = if let Some(d) = v.strip_prefix('/') {
                    parse_relative_slice(d, '/')?
                } else if let Some(m) = v.strip_prefix('*') {
                    parse_relative_slice(m, '*')?
                } else {
                    let core = v.strip_suffix("ms").unwrap_or(&v);
                    let n: i64 = match core.parse() {
                        Ok(n) => n,
                        Err(_) => match crate::integer_word_negative(core) {
                            Some(true) => {
                                return Err(format!(
                                    "--slice length must be above 0, not {core} (e.g. --slice 250)"
                                ))
                            }
                            // Like the script's `slice`: a positive all-digit length too large
                            // for i64 is a huge slice that clamps to the source, not a bad form.
                            Some(false) => i64::MAX,
                            None => {
                                // Same reason wording as the script's `slice`
                                // (docs/language.md): a non-finite or fractional/non-numeric
                                // length is named as such, not with the generic form note.
                                if let Ok(f) = core.parse::<f64>() {
                                    if !f.is_finite() {
                                        return Err(format!(
                                            "--slice length must be a finite whole number of ms, got '{core}' (e.g. --slice 250)"
                                        ));
                                    }
                                    if f <= 0.0 {
                                        return Err(format!(
                                            "--slice length must be above 0, not {core} (e.g. --slice 250)"
                                        ));
                                    }
                                }
                                return Err(format!(
                                    "--slice length must be a whole number of ms, got '{core}' (e.g. --slice 250)"
                                ));
                            }
                        },
                    };
                    if n <= 0 {
                        return Err(format!(
                            "--slice length must be above 0, not {core} (e.g. --slice 250)"
                        ));
                    }
                    Slice::Ms(n)
                };
                // A bare `ms` after the length cannot be a positional: arranged before SOURCE
                // and OUT it makes three positionals, so the hint is deferred until the
                // positionals are counted (whether the flags came before or after them).
                if matches!(parsed, Slice::Ms(_))
                    && !v.ends_with("ms")
                    && words.get(i + 1).is_some_and(|w| w == "ms")
                    && detached_hint.is_none()
                {
                    detached_hint = Some((
                        "ms",
                        format!(
                            "write the 'ms' suffix attached: --slice {v}ms (not --slice {v} ms)"
                        ),
                    ));
                }
                slice = Some(parsed);
                slice_written = Some(v);
            }
            "--env" => {
                if env.is_some() {
                    return Err("--env given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let word = v.strip_suffix('%').unwrap_or(&v);
                if word.is_empty() {
                    return Err("--env needs a percentage 0-50 (try --env 8)".to_string());
                }
                let p = if let Ok(n) = word.parse::<i64>() {
                    if !(0..=50).contains(&n) {
                        return Err(format!("--env is 0-50; you wrote {n} (try --env 8)"));
                    }
                    n as f64
                } else if let Ok(number) = word.parse::<f64>() {
                    if !number.is_finite() {
                        return Err(format!(
                            "--env must be a finite whole number 0-50, got '{word}' (try --env 8)"
                        ));
                    }
                    if (0.0..=50.0).contains(&number) {
                        return Err(format!(
                            "--env takes a whole number 0-50, got '{word}' (try --env 8)"
                        ));
                    }
                    return Err(format!("--env is 0-50; you wrote {word} (try --env 8)"));
                } else {
                    return Err(format!(
                        "--env takes a whole number 0-50, got '{word}' (try --env 8)"
                    ));
                };
                if !v.ends_with('%')
                    && words.get(i + 1).is_some_and(|w| w == "%")
                    && detached_hint.is_none()
                {
                    detached_hint = Some((
                        "%",
                        format!("write the '%' suffix attached: --env {v}% (not --env {v} %)"),
                    ));
                }
                env = Some((p, v));
            }
            "--speed" => {
                if speed.is_some() {
                    return Err("--speed given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let r: f64 = match v.parse() {
                    Ok(r) => r,
                    Err(_) => {
                        return Err(format!(
                            "--speed takes one positive ratio, got '{v}' (e.g. --speed 0.9)"
                        ))
                    }
                };
                if !r.is_finite() {
                    return Err(format!(
                        "--speed must be a finite value > 0, got '{v}' (e.g. --speed 0.9)"
                    ));
                }
                if r <= 0.0 {
                    return Err(format!(
                        "--speed must be above 0, got {v} (e.g. --speed 0.9)"
                    ));
                }
                speed = Some((r, v));
            }
            "--tempo" => {
                if tempo.is_some() {
                    return Err("--tempo given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let r: f64 = match v.parse() {
                    Ok(r) => r,
                    Err(_) => {
                        return Err(format!(
                            "--tempo takes one positive ratio, got '{v}' (e.g. --tempo 1.2)"
                        ))
                    }
                };
                if !r.is_finite() {
                    return Err(format!(
                        "--tempo must be a finite value > 0, got '{v}' (e.g. --tempo 1.2)"
                    ));
                }
                if r <= 0.0 {
                    return Err(format!(
                        "--tempo must be above 0, got {v} (e.g. --tempo 1.2)"
                    ));
                }
                tempo = Some((r, v));
            }
            "--backwards" => {
                if backwards.is_some() {
                    return Err("--backwards given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let p: f64 = match v.parse() {
                    Ok(p) => p,
                    Err(_) => {
                        return Err(format!(
                            "--backwards takes a probability 0..1, got '{v}' (e.g. --backwards 0.5)"
                        ))
                    }
                };
                if !p.is_finite() {
                    return Err(format!(
                        "--backwards must be a finite probability 0..1, got '{v}' (e.g. --backwards 0.5)"
                    ));
                }
                if !(0.0..=1.0).contains(&p) {
                    return Err(format!(
                        "--backwards must be a probability 0..1, got {v} (e.g. --backwards 0.5)"
                    ));
                }
                backwards = Some((p, v));
            }
            "--band" => {
                let low = value(&mut i, "--band", inline).map_err(|_| {
                    "--band takes two frequencies in Hz with low < high (e.g. --band 200 3000)"
                        .to_string()
                })?;
                i += 1;
                let high = words.get(i).cloned().ok_or_else(|| {
                    "--band takes two frequencies in Hz with low < high (e.g. --band 200 3000)"
                        .to_string()
                })?;
                let (lo, hi) = parse_band_words(&low, &high)?;
                // With SOURCE and OUT already given, a bare word after the two frequencies cannot
                // be a positional: name it as the band's extra word like the script's `band`,
                // rather than as a generic word after OUT.
                if positional.len() >= 2 {
                    if let Some(extra) = words.get(i + 1) {
                        if !extra.starts_with('-') || extra == "-" {
                            return Err(format!(
                                "--band takes two frequencies in Hz with low < high, got extra word '{extra}' (e.g. --band 200 3000)"
                            ));
                        }
                    }
                }
                bands.push((lo, hi));
            }
            "--list-inputs" => {
                if inline.is_some() {
                    return Err("--list-inputs takes no value".to_string());
                }
                list_inputs = true;
            }
            "--low-memory" => {
                if inline.is_some() {
                    return Err("--low-memory takes no value".to_string());
                }
            }
            "--play" => {
                if inline.is_some() {
                    return Err("--play takes no value".to_string());
                }
                return Err("--play only applies to gk repl".to_string());
            }
            "--pick" => {
                if pick.is_some() {
                    return Err("--pick given twice".to_string());
                }
                let v = value(&mut i, name, inline)?;
                let n = crate::parse_pick(&v)?;
                pick = Some((n, v));
            }
            "--dump-grains" => {
                if dump.is_some() {
                    return Err("--dump-grains given twice: write one grain log per gk".to_string());
                }
                let v = value(&mut i, name, inline)?;
                if v.is_empty() {
                    return Err("--dump-grains needs a PATH".to_string());
                }
                dump = Some(PathBuf::from(v));
            }
            _ if w.starts_with("--") || (w.starts_with('-') && w != "-") => {
                return Err(format!("unknown flag {w}\n{USAGE}"));
            }
            _ => positional.push(w.to_string()),
        }
        i += 1;
    }
    // The bare suffix word is always pushed into `positional`, in any slot: a flag before
    // SOURCE/OUT, after SOURCE (bare lands in OUT), or with SOURCE/OUT missing. It can never be
    // a real positional here, so name the attached form regardless of where it ended up.
    if let Some((_bare, hint)) = detached_hint {
        return Err(hint);
    }
    let (source, out) = match positional.as_slice() {
        [source, out] => (source.clone(), out.clone()),
        // `--list-inputs` may be given with no positionals or with the full SOURCE/OUT pair, but
        // words past OUT are still extra (docs/language.md: `gk lib SOURCE OUT extra` is refused
        // with exit 2) and a lone SOURCE is refused like `gk lib` itself.
        [_, _, extras @ ..] => {
            return Err(crate::lang::extra_words(
                "OUT",
                "gk lib takes one SOURCE and one OUT.wav",
                extras,
            ))
        }
        [only] if crate::lang::script_as_source(only) => {
            return Err(format!(
                "gk lib takes SOURCE OUT.wav, not a script: '{only}' is a script (OUT.wav is missing).\n  \
                 gk lib clusters and walks one source; to run the script, use:\n  \
                 {} SOURCE OUT.wav",
                crate::lang::script_run_command(only)
            ))
        }
        [] if list_inputs => (String::new(), String::new()),
        [] => return Err(USAGE.to_string()),
        [only] => {
            return Err(format!(
                "gk lib SOURCE is missing OUT.wav: name the audio output file after SOURCE:\n  \
                 gk lib {} out.wav",
                crate::shell_arg(only)
            ))
        }
    };
    if !list_inputs && crate::lang::script_as_source(&source) {
        return Err(format!(
            "gk lib takes SOURCE OUT.wav, not a script: '{source}' is a script.\n  \
             gk lib clusters and walks one source; to run the script, use:\n  \
             {} SOURCE {}",
            crate::lang::script_run_command(&source),
            crate::shell_arg(&out)
        ));
    }
    if !list_inputs {
        if source.trim().is_empty() {
            return Err("SOURCE is empty: give an audio file, a URL or search words".to_string());
        }
        if out.is_empty() {
            return Err("OUT is empty: give a file or folder name, like out.wav".to_string());
        }
    }
    Ok(Args {
        source,
        out,
        policy_contrast: policy.map(|p| p.0).unwrap_or(false),
        clusters: clusters.map(|c| c.0).unwrap_or(6),
        seed: seed.map(|s| s.0).unwrap_or(0),
        slice: slice.unwrap_or(Slice::Times(1.0)),
        slice_written: slice_written.unwrap_or_else(|| "*1".to_string()),
        env: env.map(|e| e.0).unwrap_or(8.0),
        speed: speed.map(|s| s.0).unwrap_or(1.0),
        tempo: tempo.map(|t| t.0).unwrap_or(1.0),
        backwards: backwards.map(|b| b.0).unwrap_or(0.0),
        bands,
        dump,
        pick: pick.map(|p| p.0),
        list_inputs,
    })
}

/// Parse the N of `--slice /N` or `--slice *N` the way the script's `slice` does: a positive
/// whole-number word (an i64 above 0, or a positive all-digit word too large for i64, which for
/// `*N` is a huge slice and for `/N` is shorter than 1 ms). Names the offending word with the
/// script's reason instead of accepting a fractional or exponent word.
fn parse_relative_slice(word: &str, op: char) -> Result<Slice, String> {
    let form = format!("--slice {op}N");
    let example = format!("--slice {op}4");
    let n = match word.parse::<i64>() {
        Ok(n) if n > 0 => n,
        Ok(n) => {
            return Err(format!("{form} needs N above 0, not {n} (try {example})"));
        }
        Err(_) => {
            if let Ok(f) = word.parse::<f64>() {
                if !f.is_finite() {
                    return Err(format!(
                        "{form} needs N as a positive finite whole number, got '{word}' (try {example})"
                    ));
                }
            }
            match crate::integer_word_negative(word) {
                Some(true) => {
                    return Err(format!(
                        "{form} needs N above 0, not {word} (try {example})"
                    ));
                }
                Some(false) if op == '/' => {
                    return Err(format!(
                        "{form} is shorter than 1 ms, you wrote /{word} (try {example}); use a larger slice"
                    ));
                }
                Some(false) => i64::MAX,
                None => {
                    return Err(format!(
                        "{form} needs N as a positive whole number, not '{word}' (try {example})"
                    ));
                }
            }
        }
    };
    Ok(if op == '/' {
        Slice::Divide(n as f64)
    } else {
        Slice::Times(n as f64)
    })
}

/// A word that parses as a floating-point number but is not finite (`1e400`, `nan`, `inf`):
/// a range or overflow mistake, not a malformed word; same check as the script's notes.
fn non_finite_number(word: &str) -> Option<&str> {
    word.parse::<f64>()
        .ok()
        .filter(|v| !v.is_finite())
        .map(|_| word)
}

/// Check `--band LOW HIGH` the way the script's `band` operator does, naming the offending word
/// (both when neither is a number) and the `low < high` edge. Non-finite values (`NaN`, `inf`) are
/// named as such instead of falling into the ordering test.
fn parse_band_words(low: &str, high: &str) -> Result<(f64, f64), String> {
    let (low_parse, high_parse) = (low.parse::<f64>(), high.parse::<f64>());
    if low_parse.is_err() && high_parse.is_err() {
        return Err(format!(
            "--band frequencies must be numbers, got '{low}' and '{high}' (e.g. --band 200 3000)"
        ));
    }
    if low_parse.is_err() {
        return Err(format!(
            "--band frequencies must be numbers, got '{low}' (e.g. --band 200 3000)"
        ));
    }
    let lo = low_parse.unwrap_or_default();
    if !lo.is_finite() {
        return Err(format!(
            "--band must be two finite frequencies in Hz with low < high, got '{low}' (e.g. --band 200 3000)"
        ));
    }
    if lo <= 0.0 {
        return Err(format!(
            "--band frequencies must be above 0 Hz, got {low} (e.g. --band 200 3000)"
        ));
    }
    if high_parse.is_err() {
        return Err(format!(
            "--band frequencies must be numbers, got '{high}' (e.g. --band 200 3000)"
        ));
    }
    let hi = high_parse.unwrap_or_default();
    if !hi.is_finite() {
        return Err(format!(
            "--band must be two finite frequencies in Hz with low < high, got '{high}' (e.g. --band 200 3000)"
        ));
    }
    if hi <= 0.0 {
        return Err(format!(
            "--band frequencies must be above 0 Hz, got {high} (e.g. --band 200 3000)"
        ));
    }
    if lo >= hi {
        return Err(format!(
            "--band needs low < high, got {low} {high} (e.g. --band 200 3000)"
        ));
    }
    Ok((lo, hi))
}

fn pydub_len_ms(frames: usize, rate: u32) -> i64 {
    (1000.0 * frames as f64 / f64::from(rate)).round_ties_even() as i64
}

/// Whole-track pitch-preserving tempo change on the finished mix (`--tempo`): the mix is
/// quantised to the int16 grid first, as the Python mix already is.
fn apply_tempo(mut mix: Audio, tempo: f64) -> Result<Audio, String> {
    if tempo == 1.0 {
        return Ok(mix);
    }
    for v in mix.samples.iter_mut() {
        *v = (v.clamp(-1.0, 1.0) * 32768.0)
            .floor()
            .clamp(-32768.0, 32767.0)
            / 32768.0;
    }
    gk_stretch::change_tempo(&mix, tempo)
        .map_err(|e| format!("UNKNOWN: whole-track tempo {tempo} failed: {e}"))
}

/// Refuse a `--speed` whose per-grain stretch work, or a `--tempo` whose whole-track output, would
/// run past the script's work and render limits. `change_tempo` sizes its buffers from the ratio, so
/// a tiny value (`1e-300`, `0.000001`) otherwise asks for an impossible allocation and aborts.
fn check_stretch_limits(
    rate: u32,
    slot_frames: usize,
    grains: usize,
    speed: f64,
    tempo: f64,
) -> Result<(), String> {
    let mix_frames = if speed == 1.0 {
        slot_frames * grains
    } else {
        let per = (slot_frames as f64 / speed).round_ties_even().max(0.0);
        if per < 1.0 {
            return Err(format!(
                "speed is too large: each {slot_frames}-frame grain would round to 0 frames at {rate} Hz; use a smaller speed"
            ));
        }
        let total = per * grains as f64;
        if !total.is_finite() || total > gk_eval::MAX_STRETCH_FRAMES as f64 {
            let shown = if !total.is_finite() || total >= usize::MAX as f64 {
                usize::MAX
            } else {
                total as usize
            };
            return Err(format!(
                "speed is too small: the stretched grains total {shown} frames ({} s at {rate} Hz), past the {}-frame stretch-work limit; use a larger speed",
                shown / rate as usize,
                gk_eval::MAX_STRETCH_FRAMES
            ));
        }
        total as usize
    };
    if tempo != 1.0 {
        let out = mix_frames as f64 / tempo;
        if mix_frames > 0 && out.round_ties_even() < 1.0 {
            return Err(format!(
                "tempo is too large: the finished mix ({mix_frames} frames) would round to 0 frames at {rate} Hz; use a smaller tempo"
            ));
        }
        if !out.is_finite() || out > gk_eval::MAX_RENDER_FRAMES as f64 {
            let shown = if !out.is_finite() || out >= usize::MAX as f64 {
                usize::MAX
            } else {
                out as usize
            };
            return Err(format!(
                "tempo is too small: the finished mix would be {shown} frames ({} s at {rate} Hz), past the {}-frame limit; use a larger tempo",
                shown / rate as usize,
                gk_eval::MAX_RENDER_FRAMES
            ));
        }
    }
    Ok(())
}

/// Whether `-h`/`--help` is a flag before an option-position `--`, skipping words consumed as
/// values by earlier options (mirrors `parse_args`): `--dump-grains --help` names a PATH, not help.
fn help_requested(words: &[String]) -> bool {
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let (name, inline) = match w.split_once('=') {
            Some((n, _)) => (n, true),
            None => (w, false),
        };
        match name {
            "--" if !inline => return false,
            "-h" | "--help" if !inline => return true,
            "--policy" | "--clusters" | "--seed" | "--slice" | "--env" | "--speed" | "--tempo"
            | "--backwards" | "--dump-grains" | "--pick"
                if !inline =>
            {
                i += 1;
            }
            "--band" if !inline => i += 2,
            "--band" => i += 1,
            _ => {}
        }
        i += 1;
    }
    false
}

pub fn run(words: &[String]) -> ExitCode {
    // A help word before `--` asks for the lib usage, even after a global option (`gk --low-memory
    // lib --help`, `gk lib --low-memory --help`); `gk lib -- --help` puts `--help` after `--`, where
    // every word is a literal positional path (same rule as `gk -e`, `gk run` and `gk repl`).
    if help_requested(words) {
        crate::outln!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let mut args = match parse_args(words) {
        Ok(a) => a,
        Err(msg) => {
            crate::errln!("{msg}");
            return ExitCode::from(2);
        }
    };
    args.source = crate::lang::expand_tilde(&args.source);
    args.out = crate::lang::expand_tilde(&args.out);
    args.dump = args
        .dump
        .map(|d| PathBuf::from(crate::lang::expand_tilde(&d.to_string_lossy())));
    if args.list_inputs {
        return crate::list_inputs_exit();
    }
    if let Err((code, msg)) = crate::lang::preflight_out(&args.out) {
        crate::errln!("{msg}");
        return ExitCode::from(code);
    }
    // Refuse a doomed grain log before resolving the source (a YouTube search/download) or
    // rendering the whole mix; the same structural and writability checks as `-e`/`run`.
    if let Some(d) = &args.dump {
        if let Err((code, msg)) = crate::lang::preflight_grain_log(d) {
            crate::errln!("{msg}");
            return ExitCode::from(code);
        }
    }
    // A grain log naming the render's own WAV/MP3 can only fail after resolving SOURCE and
    // rendering; refuse it from the paths alone, before a URL download or search runs.
    if let Err(msg) =
        crate::lang::check_script_output_conflicts(None, &args.out, args.dump.as_deref())
    {
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    // Resolve against the actual output file so an existing-folder OUT gets its URL download in
    // OUT/downloads/ beside the render, not a sibling downloads/ folder above it.
    let (wav_path, mp3_path) = crate::lang::output_paths(Path::new(&args.out));
    let resolved = match crate::source::resolve(&args.source, &wav_path, args.pick) {
        Ok(p) => p,
        Err(msg) => {
            if !msg.is_empty() {
                crate::errln!("{msg}");
            }
            return ExitCode::from(2);
        }
    };
    for target in [&wav_path, &mp3_path] {
        if crate::lang::same_file(&resolved, target) {
            crate::errln!(
                "refusing to overwrite the source {}: OUT {} would write {}; choose a different output name",
                resolved.display(),
                args.out,
                target.display()
            );
            return ExitCode::from(2);
        }
    }
    if let Some(d) = &args.dump {
        if crate::lang::same_file(&resolved, d) {
            crate::errln!(
                "refusing to overwrite the source {}: --dump-grains {} is the source; choose another path",
                resolved.display(),
                d.display()
            );
            return ExitCode::from(2);
        }
    }
    let source = match gk_audio::read_source(&resolved) {
        Ok(a) => a,
        Err(e) => {
            crate::errln!("cannot read source {}: {}", resolved.display(), e.plain());
            return ExitCode::from(2);
        }
    };
    if source.frames() == 0 {
        crate::errln!(
            "the source has no audio (0 frames), so there is nothing to mix; nothing written"
        );
        return ExitCode::from(2);
    }
    let rate = source.sample_rate;
    let total_ms = pydub_len_ms(source.frames(), rate);
    if total_ms == 0 {
        // A 1-frame source has audio, but under half a millisecond it rounds to 0 ms like an empty
        // one; do not pad it into a 1 ms grain with a misleading `source (0 ms)` note.
        crate::errln!(
            "the source is shorter than 0.5 ms ({} frame{} at {} Hz), so there is nothing to mix; nothing written",
            source.frames(),
            if source.frames() == 1 { "" } else { "s" },
            rate
        );
        return ExitCode::from(2);
    }
    let (_tempo, frames) = {
        let mono = gk_onset::mono(&source.samples, source.channels);
        let env = gk_onset::beat_onset_envelope(&mono, rate);
        gk_onset::beat_track(&env, rate, gk_onset::TIGHTNESS, true)
    };
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    let beats_ms = gk_grid::grid_ms(&beats_ms, total_ms as f64);
    let beat_ms = {
        let b = gk_grains::beat_interval(&beats_ms);
        if b == 0 {
            120
        } else {
            b
        }
    };
    let requested_len_ms = args.slice.length_ms(beat_ms);
    if requested_len_ms <= 0 {
        let op = if args.slice_written.starts_with('/') {
            '/'
        } else {
            '*'
        };
        crate::errln!(
            "--slice {op}N is shorter than 1 ms, you wrote {} (try --slice {op}4); use a larger slice",
            args.slice_written
        );
        return ExitCode::from(2);
    }
    // Match the script's `slice`: a grain longer than the source plays to the source's end.
    // Without the clamp a huge --slice plans a buffer of that length (`999999999999` asks for
    // exabytes and aborts the process).
    let grain_len_ms = requested_len_ms.min(total_ms);
    if requested_len_ms > total_ms {
        crate::errln!(
            "note: --slice {} is longer than the source ({total_ms} ms); it plays to the source's end",
            args.slice_written
        );
    }
    // A grain shorter than one sample at a low sample rate (e.g. a 1 ms slice at 400 Hz) would
    // render zero frames while the run still exits 0 with an empty WAV/MP3; refuse it instead,
    // like a slice that rounds to 0 ms.
    let slot_frames = gk_mix::ms_to_frames(grain_len_ms, rate);
    if slot_frames == 0 {
        crate::errln!(
            "--slice {} is {grain_len_ms} ms, shorter than one frame at {rate} Hz ({} ms); use a larger slice",
            args.slice_written,
            1000.0 / rate as f64
        );
        return ExitCode::from(2);
    }
    let positions = gk_mix::lib_plan::grain_positions(&beats_ms, total_ms, grain_len_ms);
    if positions.len() < 4usize.max(args.clusters) {
        crate::errln!(
            "note: degraded run: {} grains on the grid, fewer than max(4, {})",
            positions.len(),
            args.clusters
        );
    }
    let norm = gk_mix::lib_plan::library_features(&source, &positions, grain_len_ms);
    let steps = ((total_ms as f64 / grain_len_ms as f64).round_ties_even() as usize).max(1);
    let seq = gk_mix::lib_plan::lib_sequence(
        &norm,
        args.clusters,
        args.policy_contrast,
        args.seed,
        steps,
    );
    let reverses = gk_mix::lib_plan::reverse_draws(seq.len(), args.backwards, args.seed);
    let edits: Vec<gk_grains::Edit> =
        gk_mix::lib_plan::lib_edits(&positions, grain_len_ms, &seq, &reverses)
            .into_iter()
            .map(|e| gk_grains::Edit {
                env_pct: args.env.round_ties_even() as i64,
                speed_milli: (args.speed * 1000.0).round_ties_even() as i64,
                ..e
            })
            .collect();
    if let Err(msg) = check_stretch_limits(rate, slot_frames, edits.len(), args.speed, args.tempo) {
        crate::errln!("{msg}");
        return ExitCode::from(2);
    }
    let band_layers: Vec<Option<(f64, f64)>> = if args.bands.is_empty() {
        vec![None]
    } else {
        args.bands.iter().map(|&b| Some(b)).collect()
    };
    let audio = match gk_mix::lib_plan::render_lib(
        &source,
        &edits,
        grain_len_ms,
        args.env,
        &band_layers,
        args.speed,
    ) {
        Ok(a) => a,
        Err(e) => {
            crate::errln!("band filter: {e}");
            return ExitCode::from(2);
        }
    };
    let audio = match apply_tempo(audio, args.tempo) {
        Ok(a) => a,
        Err(msg) => {
            crate::errln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let log = args.dump.as_ref().map(|_| {
        let mut log = String::new();
        for e in &edits {
            log.push_str(&format!(
                "{} {} {}\n",
                e.place_ms,
                e.source_ms,
                u8::from(e.reversed)
            ));
        }
        log
    });
    match crate::lang::write_wav_mp3_and_dump(
        Path::new(&args.out),
        audio,
        edits.len(),
        args.dump.as_deref().zip(log),
    ) {
        Ok((_, summary)) => {
            crate::outln!("{summary}");
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            if !msg.is_empty() {
                crate::errln!("{msg}");
            }
            ExitCode::from(code)
        }
    }
}
