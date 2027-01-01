//! gk script parser (L3 skeleton, see docs/language.md).
//!
//! A script is statements separated by `|` or newlines. `#` starts a comment to the end of
//! the line. A `|` inside double quotes does not separate statements. Each statement is
//! `operator arguments`. Unknown operators are dropped with a note; the rest still runs.
//! `grid N` creates the list (one grain per window of N beats, constant beat only) and placement
//! operators (`euclid`, `pat`) replace it, using gk-mix's verified placement. Under the identity source (no
//! `pick` yet) a grain's `source_ms` is its own slot time; `slice` sets each grain's length and taper;
//! `pick onset` (given the onset list), `pick random` (seeded by `seed`, default 0), `backwards`, `speed`
//! (`ss` alias), `snap`, `stretch`, `poly`, `mix`, `mute`, `band`, `gain` and `mirror` are written.

pub mod pattern;
pub mod quantize;

/// Frames for `ms` at `rate` Hz, floored. The renderer (gk-eval) places every grain with this.
pub fn ms_to_frames(ms: i64, rate: u32) -> usize {
    if ms <= 0 {
        return 0;
    }
    ((ms as u128 * rate as u128) / 1000) as usize
}

/// Length in ms one grain of `length_ms` takes after the per-grain stretch by `speed`, as the
/// reference measures the chunk: the slot's frames become `round(frames / speed)` (librosa's output
/// length) and the length is pydub's `round(1000 * frames / rate)`. Unity keeps `length_ms`.
pub fn stretched_grain_ms(length_ms: i64, rate: u32, speed: f64) -> i64 {
    if speed == 1.0 {
        return length_ms;
    }
    let frames = ms_to_frames(length_ms, rate) as f64;
    let out_frames = (frames / speed).round_ties_even();
    (1000.0 * out_frames / f64::from(rate)).round_ties_even() as i64
}

/// One grain of an edit list: where it lands on the output, where it is cut from the source, and
/// whether it plays backwards. This is what `--dump-grains` logs for the grid modes. `source_ms` is
/// `None` only where no source position is bound yet; placements bind it under the identity source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edit {
    pub place_ms: i64,
    pub source_ms: Option<i64>,
    pub reversed: bool,
    /// Grain length (ms) and edge taper (% of the grain) in effect when the statement ran.
    pub len_ms: i64,
    pub env_pct: i64,
    /// Filled placements reserve this much output time and require a complete source cut.
    pub fill_ms: Option<i64>,
    /// Per-grain playback speed in thousandths (1000 = 1.0, pitch kept), set by `speed` (`ss` alias).
    pub speed_milli: i64,
    /// Accent gain in dB from `pat ... acc K1,K2,...` (0 = no accent), picked by the grain's slot
    /// index and cycled over the map, as the amc `acc` does.
    pub accent_db: f64,
    /// Per-grain linear amplitude factor before the mix sum (1.0 = unity), set by `gain`.
    pub gain: f64,
    /// Per-grain band override set by a ranged `band`: outer `None` = use the render-wide band,
    /// `Some(None)` = explicit `band raw` (no band), `Some(Some(band))` = explicit band.
    pub band: Option<Option<Band>>,
}

/// The `slice` setting: grain length and edge taper for the grids and placements that follow it.
/// Default is one beat and an 8 % taper (docs/language.md, "slice").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grain {
    pub len_ms: i64,
    pub env_pct: i64,
}

impl Grain {
    /// The default setting at one beat of `beat_ms`.
    pub fn default_for(beat_ms: f64) -> Grain {
        Grain {
            len_ms: beat_ms.round() as i64,
            env_pct: 8,
        }
    }
}

/// Parse the words of a `slice` statement: `LEN [env PCT]`, LEN in ms (`250`, `250ms`), or `/N`
/// and `*N` of one beat. Returns `None` (the setting is kept) for anything malformed or for a
/// length that is not positive; `env` must be 0..=50, the amc range (`env 0` turns the taper off).
pub fn parse_slice(args: &[String], beat_ms: f64) -> Option<Grain> {
    parse_slice_length(args, beat_ms).map(|(grain, _)| grain)
}

fn parse_slice_length(args: &[String], unit_ms: f64) -> Option<(Grain, f64)> {
    let len_word = args.first()?;
    let length = if let Some(d) = len_word.strip_prefix('/') {
        let n = slice_whole_number(d)?;
        unit_ms / n as f64
    } else if let Some(m) = len_word.strip_prefix('*') {
        let n = slice_whole_number(m)?;
        unit_ms * n as f64
    } else {
        let word = len_word.strip_suffix("ms").unwrap_or(len_word);
        slice_whole_number(word)? as f64
    };
    let len_ms = length.round() as i64;
    if !length.is_finite() || len_ms <= 0 {
        return None;
    }
    let env_pct = match args.get(1..) {
        None | Some([]) => 8,
        Some([kw, pct]) if kw == "env" => {
            let p: i64 = pct.strip_suffix('%').unwrap_or(pct).parse().ok()?;
            if !(0..=50).contains(&p) {
                return None;
            }
            p
        }
        Some(_) => return None,
    };
    Some((Grain { len_ms, env_pct }, length))
}

/// A positive whole-word `slice` number: an i64 above 0, or an all-digit word too large for i64
/// (taken as i64::MAX, so a giant length clamps to the source like any other long slice).
fn slice_whole_number(word: &str) -> Option<i64> {
    match word.parse::<i64>() {
        Ok(v) => (v > 0).then_some(v),
        Err(_) if integer_word_sign(word) == Some(false) => Some(i64::MAX),
        Err(_) => None,
    }
}

/// The `band` setting: the one band-pass every rendered grain goes through (Hz), as amc's
/// `c LOW HIGH`. `None` is no band (`c raw`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub low: f64,
    pub high: f64,
}

/// Parse the words of a `band` statement: `LOW HIGH` in Hz, two positive finite numbers with
/// `LOW < HIGH` (the same edges amc's `c` takes). `raw` on its own turns the band off. Anything
/// else is `None` (the band is kept).
pub fn parse_band(args: &[String]) -> Option<Option<Band>> {
    match args {
        [word] if word == "raw" => Some(None),
        [low, high] => {
            let edge = |w: &str| w.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
            let (low, high) = (edge(low)?, edge(high)?);
            (low < high).then_some(Some(Band { low, high }))
        }
        _ => None,
    }
}

/// Output times (ms, rounded) of the hits of `E(k, n)` tiled over `total_ms`: the placement that the
/// `euclid k n` statement gives. `beat_ms` is one beat and the cycle is one beat, as in `m q`.
/// Source is the identity (docs/language.md, "Evaluation order"): each hit reads the source at its
/// own slot time, so `source_ms` equals the pre-stretch `place_ms`. Degenerate arguments give no
/// hits (never an error): see gk-mix `euclidean` and `grid_slots`. `None` when the tiled hits would
/// pass [`PAT_MAX_SLOTS`], so a dense pattern over a long source is refused instead of allocated.
pub fn euclid_places(
    k: i64,
    n: i64,
    beat_ms: f64,
    total_ms: f64,
    grain: Grain,
) -> Option<Vec<Edit>> {
    let pattern = crate::quantize::euclidean(k, n);
    if pattern.is_empty()
        || !(beat_ms.is_finite() && beat_ms > 0.0)
        || !(total_ms.is_finite() && total_ms > 0.0)
    {
        return Some(Vec::new());
    }
    let n_len = pattern.len();
    let slot_ms = beat_ms / n_len as f64;
    if !(slot_ms.is_finite() && slot_ms > 0.0) {
        return Some(Vec::new());
    }
    let num_slots_f = crate::quantize::slots_started_before_end(total_ms, slot_ms);
    let hits_per_cycle = pattern.iter().filter(|&&b| b != 0).count();
    if hits_per_cycle == 0 || num_slots_f <= 0.0 {
        return Some(Vec::new());
    }
    if !num_slots_f.is_finite() || num_slots_f > PAT_MAX_SLOTS as f64 * n_len as f64 {
        return None;
    }
    let num_slots = num_slots_f as usize;
    let full_cycles = num_slots / n_len;
    let rem = num_slots % n_len;
    let hits = full_cycles * hits_per_cycle + pattern[..rem].iter().filter(|&&b| b != 0).count();
    if hits > PAT_MAX_SLOTS {
        return None;
    }
    Some(slot_edits(
        crate::quantize::grid_slots_started_before_end(beat_ms, &pattern, total_ms, 1.0),
        grain,
    ))
}

/// Largest stream count a `poly` statement accepts. Placement cost grows with the count (one grain
/// per hit per beat: `poly 1000000 against 3` on a 1.5 s clip took a second and 166 MB, and a
/// billion never finished), so a larger count is refused with a note, as `euclid`'s steps are.
pub const POLY_MAX_HITS: i64 = 1024;

/// Largest number of streams one `poly` statement accepts. Each stream adds up to its count of
/// hits per beat, so a thousand copies of `1024` (`poly 1024 against 1024 against …`) allocated
/// 274 MB and ran for a second on a two-second clip; a larger count is refused with a note.
pub const POLY_MAX_STREAMS: usize = 64;

/// The streams of `poly A against B against …`: each stream is a positive count, the words between
/// them are `against`.
fn poly_words(args: &[String]) -> Option<Vec<i64>> {
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return None;
    }
    let mut counts = Vec::new();
    for (i, w) in args.iter().enumerate() {
        if i % 2 == 1 {
            if w != "against" {
                return None;
            }
        } else {
            if counts.len() == POLY_MAX_STREAMS {
                return None;
            }
            let c: i64 = w.parse().ok()?;
            if c <= 0 || c > POLY_MAX_HITS {
                return None;
            }
            counts.push(c);
        }
    }
    Some(counts)
}

/// The least common multiple of the stream counts, the cycle's slot divisor. `None` when the
/// product overflows a whole number: seven large streams (`1024 against 1023 against …`) used to
/// panic in debug and wrap to a negative divisor in release. Each count is at most [`POLY_MAX_HITS`].
fn poly_lcm(counts: &[i64]) -> Option<i64> {
    counts.iter().try_fold(1i64, |acc, &c| lcm(acc, c))
}

/// The streams of `poly` when their combined cycle is representable: each stream is a positive
/// count, the words between them are `against`, each count is at most [`POLY_MAX_HITS`], and
/// their lcm fits. Anything else gives `None`.
fn poly_counts(args: &[String]) -> Option<Vec<i64>> {
    let counts = poly_words(args)?;
    poly_lcm(&counts).map(|_| counts)
}

/// The placement of `poly A against B …`: each stream divides every beat evenly into its count of hits,
/// and the streams are merged. Where streams land on the same time (the beat itself, for every stream)
/// one grain is placed, so the overlap does not double its volume. The cycle is one beat, as in `euclid`.
/// `None` when the raw placed slots would pass [`PAT_MAX_SLOTS`]: the streams of `1024` on a long
/// source otherwise grow with the source length (`64` streams x `1024` x 2400 beats on a 20-minute
/// clip is 157 million slots, gigabytes before the merge), so the statement is refused with a note.
pub fn poly_places(counts: &[i64], beat_ms: f64, total_ms: f64, grain: Grain) -> Option<Vec<Edit>> {
    if !(beat_ms.is_finite() && beat_ms > 0.0) || !(total_ms.is_finite() && total_ms > 0.0) {
        return Some(Vec::new());
    }
    // Place each stream on the cycle's slot grid: slot `index` is the canonical beat-domain
    // `(index * beats / lcm) * beat_ms` used by `mirror`, `mute`, `pat` and `grid`. Counting
    // beats by repeated `start += beat_ms` drifted: on a 604.3 ms beat, 35 additions gave
    // 21150.499999999985 (rounding to 21150) where 35 * 604.3 is 21150.5 (21151), and 40
    // additions stayed just under the source end and placed a grain at 24172 ms.
    let l = poly_lcm(counts)?;
    let slot_ms = beat_ms / l as f64;
    if !(slot_ms.is_finite() && slot_ms > 0.0) {
        return Some(Vec::new());
    }
    let num_cycles = crate::quantize::slots_started_before_end(total_ms, beat_ms);
    if !num_cycles.is_finite() || num_cycles > PAT_MAX_SLOTS as f64 {
        return None;
    }
    let num_cycles = num_cycles as i64;
    let mut slots = Vec::new();
    for &c in counts {
        let per_hit = l / c;
        for cycle in 0..num_cycles {
            for j in 0..c {
                // A stream's beat start (j = 0) is exactly `cycle * beat_ms`, the same product
                // `grid` uses, and an off-beat slot is `(index / lcm) * beat_ms` (not
                // `(cycle + j * per_hit / lcm) * beat_ms`, which drifts at .5-ms ties).
                let index = cycle as i128 * l as i128 + (j * per_hit) as i128;
                let t = crate::quantize::slot_time_beats_ms(beat_ms, 1.0, l as f64, index as f64);
                if t < total_ms - 1e-9 {
                    if slots.len() == PAT_MAX_SLOTS {
                        return None;
                    }
                    slots.push(t);
                }
            }
        }
    }
    let mut edits = slot_edits(slots, grain);
    edits.sort_by_key(|e| e.place_ms);
    edits.dedup_by_key(|e| e.place_ms);
    Some(edits)
}

/// One grain per slot time (ms, rounded), read at its own time under the identity source.
fn slot_edits(slots: Vec<f64>, grain: Grain) -> Vec<Edit> {
    slots
        .into_iter()
        .map(|t| slot_edit(t.round() as i64, grain))
        .collect()
}

/// The unaccented grain for a rounded millisecond placement.
fn slot_edit(ms: i64, grain: Grain) -> Edit {
    Edit {
        place_ms: ms,
        source_ms: Some(ms),
        reversed: false,
        len_ms: grain.len_ms,
        env_pct: grain.env_pct,
        fill_ms: None,
        speed_milli: 1000,
        accent_db: 0.0,
        gain: 1.0,
        band: None,
    }
}

/// The placement of `pat SPEC [cyc C] [rot N] [acc K,...]`: the hits of a library name, a slot
/// string or `+g,g,g` over `total_ms`, one cycle per `cyc` beats (the library's own cycle when
/// none is given). Each hit carries its accent (dB) in `Edit::accent_db`. Malformed specs give
/// `None` (the list is left alone), never an error.
pub fn pat_places(
    spec: &str,
    cyc: Option<f64>,
    rot: i64,
    acc: Option<&str>,
    beat_ms: f64,
    total_ms: f64,
    grain: Grain,
) -> Option<Vec<Edit>> {
    pat_grid(spec, cyc, rot, acc, beat_ms, total_ms, grain).map(|(edits, _)| edits)
}

/// The most slots a `pat` placement may cover the source with (one per slot of the smallest cycle):
/// a tiny cycle (`pat x cyc 0.0001`) would otherwise ask for millions of grains and take minutes
/// to render. 65536 is far past any musical use (a 24 s source at 1024 slots per beat is ~45k).
pub const PAT_MAX_SLOTS: usize = 1 << 16;

/// As `pat_places`, and the pattern's cycle (the list's `mirror` unit). `rot N` rotates the cycle
/// left by N slots before the hits are placed (negative goes right), as the amc `rot` does. `None`
/// when the pattern does not resolve or would place more than [`PAT_MAX_SLOTS`] slots.
fn pat_grid(
    spec: &str,
    cyc: Option<f64>,
    rot: i64,
    acc: Option<&str>,
    beat_ms: f64,
    total_ms: f64,
    grain: Grain,
) -> Option<(Vec<Edit>, Cycle)> {
    let (pattern, cycle_beats, accents) =
        crate::pattern::resolve_pattern(spec, cyc, rot, acc).ok()?;
    let cycle_ms = beat_ms * cycle_beats;
    let slot_ms = cycle_ms / pattern.len() as f64;
    if !(slot_ms.is_finite() && slot_ms > 0.0)
        || crate::quantize::slots_started_before_end(total_ms, slot_ms) > PAT_MAX_SLOTS as f64
    {
        return None;
    }
    let hit_slots = crate::quantize::grid_hit_slots_started_before_end(
        beat_ms,
        &pattern,
        total_ms,
        cycle_beats,
    );
    // The accent of a hit is its slot index (cycled over the map), the same index the amc
    // `render_q_edits_i16_src2` reads. Use the unrounded slot index: with a slot shorter than 1 ms
    // (or one that rounds across a boundary) `place_ms / slot_ms` picks the wrong entry.
    let map = accents.as_deref().filter(|m| !m.is_empty());
    let edits: Vec<Edit> = hit_slots
        .into_iter()
        .map(|(slot, t)| {
            let mut e = slot_edit(t.round() as i64, grain);
            if let Some(map) = map {
                e.accent_db = map[(slot % pattern.len()) % map.len()];
            }
            e
        })
        .collect();
    let cycle = Cycle {
        cycle_ms,
        slot_ms: cycle_ms / pattern.len() as f64,
        cycle_beats: Some(cycle_beats),
        beat_ms,
    };
    Some((edits, cycle))
}

/// The arguments of `pat`: `SPEC`, then any of `cyc C` (C a positive number, checked by `pat_places`)
/// and `rot N` (a whole number), each at most once, in either order. Anything else is `None`.
fn pat_args(args: &[String]) -> Option<(&str, Option<f64>, i64, Option<String>)> {
    let (spec, rest) = args.split_first()?;
    let (mut cyc, mut rot, mut acc) = (None, None, None);
    let mut words = rest.iter().peekable();
    while let Some(word) = words.next() {
        match word.as_str() {
            "cyc" if cyc.is_none() => {
                let value = words.next()?;
                cyc = Some(value.parse::<f64>().ok().filter(|v| v.is_finite())?);
            }
            "rot" if rot.is_none() => {
                let value = words.next()?;
                rot = Some(value.parse::<i64>().ok()?);
            }
            "acc" if acc.is_none() => {
                // `acc 3, -3` splits on the space after the comma; take following words up to
                // the next option and let `parse_accents` decide whether the list is valid.
                // A quoted list (`acc "0, -6"`) is one word and means the same as the bare form.
                let mut map = unquote_word(words.next()?).to_string();
                while words.peek().is_some_and(|w| {
                    !matches!(w.as_str(), "cyc" | "rot" | "acc") && !OPERATORS.contains(&w.as_str())
                }) {
                    map.push(' ');
                    map.push_str(unquote_word(words.next().unwrap()));
                }
                acc = Some(map);
            }
            _ => return None,
        }
    }
    Some((pat_spec(spec), cyc, rot.unwrap_or(0), acc))
}

/// Why [`pat_args`] rejected the arguments, for the note: names the option that lacks a value or
/// is not understood instead of only saying the options exist. Called only on the failure path.
fn pat_option_problem(args: &[String]) -> Option<String> {
    let (_spec, rest) = args.split_first()?;
    let (mut cyc, mut rot, mut acc) = (false, false, false);
    let mut words = rest.iter().peekable();
    // The numeric option that just took its value, so a second number can be named as an extra
    // value instead of a mysterious unknown option (`pat tresillo rot 1 2`).
    let mut last_number_option: Option<&'static str> = None;
    while let Some(word) = words.next() {
        match word.as_str() {
            "cyc" | "rot" | "acc" => {
                let seen = match word.as_str() {
                    "cyc" => &mut cyc,
                    "rot" => &mut rot,
                    _ => &mut acc,
                };
                if *seen {
                    return Some(format!("'{}' given more than once", word));
                }
                *seen = true;
                if word == "acc" {
                    let Some(first) = words.next() else {
                        return Some("'acc' needs a value (acc K1,K2,...)".to_string());
                    };
                    if matches!(first.as_str(), "cyc" | "rot" | "acc") {
                        return Some("'acc' needs a value (acc K1,K2,...)".to_string());
                    }
                    let mut map = unquote_word(first).to_string();
                    while words.peek().is_some_and(|w| {
                        !matches!(w.as_str(), "cyc" | "rot" | "acc")
                            && !OPERATORS.contains(&w.as_str())
                    }) {
                        map.push(' ');
                        map.push_str(unquote_word(words.next().unwrap()));
                    }
                    if let Err(e) = crate::pattern::parse_accents(&map) {
                        return Some(e);
                    }
                } else {
                    let Some(value) = words.next() else {
                        let shape = if word == "cyc" { "cyc C" } else { "rot N" };
                        return Some(format!("'{}' needs a value ({shape})", word));
                    };
                    // `pat tresillo cyc rot 1`: the option word is the next option, so cyc has
                    // no value; don't blame the option word as a bad number.
                    if matches!(value.as_str(), "cyc" | "rot" | "acc") {
                        let shape = if word == "cyc" { "cyc C" } else { "rot N" };
                        return Some(format!("'{}' needs a value ({shape})", word));
                    }
                    if word == "cyc" {
                        match value.parse::<f64>() {
                            Ok(v) if !v.is_finite() => {
                                return Some(format!(
                                    "'cyc' must be a finite value > 0, got '{value}'"
                                ));
                            }
                            Ok(v) if v <= 0.0 => {
                                return Some(format!(
                                    "cyc must be a finite value > 0, got {value}"
                                ));
                            }
                            Ok(_) => {}
                            Err(_) => {
                                return Some(format!("'cyc' takes a number, got '{value}'"));
                            }
                        }
                    } else if value.parse::<i64>().is_err() {
                        if let Some(negative) = integer_word_sign(value) {
                            let side = if negative { "too small" } else { "too large" };
                            return Some(format!("'rot' is {side}, got '{value}'"));
                        }
                        if non_finite_number(value).is_some() {
                            return Some(format!(
                                "'rot' must be a finite whole number, got '{value}'"
                            ));
                        }
                        return Some(format!("'rot' takes a whole number, got '{value}'"));
                    }
                }
                last_number_option = match word.as_str() {
                    "cyc" => Some("cyc"),
                    "rot" => Some("rot"),
                    _ => None,
                };
            }
            other => {
                if let Some(option) = last_number_option {
                    if other.parse::<f64>().is_ok() {
                        return Some(format!(
                            "'{option}' takes one value, got extra word '{other}'"
                        ));
                    }
                }
                if OPERATORS.contains(&other) {
                    // `pat tresillo cyc 2 mute 1`: the operator was glued after the options.
                    if let Some(at) = args.iter().rposition(|w| w == other) {
                        return Some(format!(
                            "unknown pat option '{other}'; '{other}' is an operator, put it after '|': 'pat {} | {}'",
                            args[..at].join(" "),
                            args[at..].join(" ")
                        ));
                    }
                }
                return Some(format!("unknown pat option '{other}'"));
            }
        }
    }
    None
}

/// A slot string may be written quoted (`pat "x..x"`, as the docs show) or bare; `words` keeps the
/// quotes, so take them off here. Quoted and bare forms mean the same pattern.
fn pat_spec(word: &str) -> &str {
    unquote_word(word)
}

/// Strip one pair of surrounding double quotes that `words` kept (`"x..x"`, `"0, -6"`).
fn unquote_word(word: &str) -> &str {
    word.strip_prefix('"')
        .and_then(|w| w.strip_suffix('"'))
        .unwrap_or(word)
}

/// Whether a `"`-opened word's final `"` is its real closing quote: an odd run of backslashes
/// before the final `"` escapes it (`"grid 1\"` has no closing quote), an even run does not
/// (`"grid 1\\"`), and an unescaped `"` earlier closes the string so the final one opens a new
/// one (`"grid 1"x"` has no closing quote).
fn quoted_closed(word: &str) -> bool {
    let mut chars = word.chars();
    if chars.next() != Some('"') {
        return false;
    }
    let mut escaped = false;
    let mut chars = chars.peekable();
    while let Some(c) = chars.next() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return chars.peek().is_none();
        }
    }
    false
}

/// Whether a `pat` statement names a pattern that resolves (the same test `pat_grid` applies).
fn pat_resolves(args: &[String]) -> bool {
    pat_args(args).is_some_and(|(spec, cyc, rot, acc)| {
        crate::pattern::resolve_pattern(spec, cyc, rot, acc.as_deref()).is_ok()
    })
}

/// Grains of `grid N` over a constant beat: one grain at the start of each window of `N` beats,
/// read at its own time (identity source). Its length and taper are the `slice` setting in effect
/// (default one beat, docs/language.md, "grid N"). `N` defaults to 2 when absent; a non-positive or malformed `N`
/// gives no grains, never an error. `None` when the count would pass [`PAT_MAX_SLOTS`], so a long source
/// or a tiny detected beat is refused with a note instead of allocated.
pub fn grid_starts(
    n: Option<&str>,
    beat_ms: f64,
    total_ms: f64,
    grain: Grain,
) -> Option<Vec<Edit>> {
    let beats = match n {
        None => 2,
        Some(word) => match word.parse::<i64>() {
            Ok(v) if v > 0 => v,
            _ => return Some(Vec::new()),
        },
    };
    let window = beats as f64 * beat_ms;
    if !window.is_finite() || window <= 0.0 {
        return Some(Vec::new());
    }
    let count = (total_ms / window).ceil();
    if !count.is_finite() || count > PAT_MAX_SLOTS as f64 {
        return None;
    }
    let mut edits = Vec::new();
    let mut i: i64 = 0;
    loop {
        // Beat-domain product, so a window start stays on `k * beat_ms` (the `grid 1` product)
        // and rounds the same way at a .5-ms tie on a fractional beat.
        let t = (i as f64 * beats as f64) * beat_ms;
        if t >= total_ms {
            break;
        }
        let ms = t.round() as i64;
        edits.push(Edit {
            place_ms: ms,
            source_ms: Some(ms),
            reversed: false,
            len_ms: grain.len_ms,
            env_pct: grain.env_pct,
            fill_ms: None,
            speed_milli: 1000,
            accent_db: 0.0,
            gain: 1.0,
            band: None,
        });
        i += 1;
    }
    Some(edits)
}

/// Pack each window with evenly spaced cuts no longer than the requested grain.
/// A grain longer than the window sets the spacing itself.
fn filled_grid(
    window_beats: f64,
    beat_ms: f64,
    length_ms: f64,
    total_ms: f64,
    grain: Grain,
) -> Option<(Vec<Edit>, Cycle)> {
    let raw_window = window_beats * beat_ms;
    let extended = length_ms > raw_window;
    let window_ms = raw_window.max(length_ms);
    let per_window = (window_ms / length_ms - 1e-9).ceil().max(1.0);
    let slot_ms = window_ms / per_window;
    let slot_time = |index: f64| {
        if extended {
            crate::quantize::slot_time_ms(window_ms, per_window, index)
        } else {
            crate::quantize::slot_time_beats_ms(beat_ms, window_beats, per_window, index)
        }
    };
    let count = (total_ms / slot_ms).ceil();
    if !count.is_finite() || count > PAT_MAX_SLOTS as f64 {
        return None;
    }
    let edits = (0..count as usize)
        .filter_map(|index| {
            let place_ms = slot_time(index as f64).round() as i64;
            let end_ms = slot_time((index + 1) as f64).min(total_ms).round() as i64;
            (end_ms > place_ms).then_some(Edit {
                place_ms,
                source_ms: Some(place_ms),
                reversed: false,
                len_ms: end_ms - place_ms,
                env_pct: grain.env_pct,
                fill_ms: Some(end_ms - place_ms),
                speed_milli: 1000,
                accent_db: 0.0,
                gain: 1.0,
                band: None,
            })
        })
        .collect();
    Some((
        edits,
        Cycle {
            cycle_ms: window_ms,
            slot_ms,
            cycle_beats: (!extended).then_some(window_beats),
            beat_ms,
        },
    ))
}

/// Edits of a parsed script over one beat and a total length, in statement order. `grid N` creates
/// the list; `euclid K N` replaces it with its hits (docs/language.md, "Evaluation order"). Other
/// operators are ignored until their evaluator lands. A `grid` or `euclid` whose arguments do not
/// parse leaves the list as it is; a parsed but degenerate one (no hits) empties it. Never an error.
/// The result is sorted by output time.
pub fn evaluate(script: &Script, beat_ms: f64, total_ms: f64) -> Vec<Edit> {
    evaluate_with_onsets(script, beat_ms, total_ms, &[])
}

/// As `evaluate`, with the source's onset positions (ms, sorted) that `pick onset` reads. The caller
/// runs the detector (`gk-onset`) on the source; with no onsets `pick onset` leaves the grains alone
/// and says so in a note (dropped if a later placement replaces the list).
pub fn evaluate_with_onsets(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
) -> Vec<Edit> {
    evaluate_with_notes(script, beat_ms, total_ms, onsets).0
}

/// As `evaluate_with_onsets`, and the notes the run itself raises (a `mute` beat past its window, a
/// `mute` with no window before it): one note per statement that ran but could not do all it says.
pub fn evaluate_with_notes(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
) -> (Vec<Edit>, Vec<String>) {
    evaluate_with_band(script, beat_ms, total_ms, onsets).0
}

/// As `evaluate_with_notes`, ignoring every range clause instead of resolving it. The synthetic
/// pre-check for a script that cannot place grains has no real track length or beat grid, so
/// range notes from it would be false (`outside the track`, a range snapped to nothing); the
/// non-range notes (an unknown operator inside a `mix`, a transform before any placement) are
/// still raised.
pub fn evaluate_with_notes_ignoring_ranges(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
) -> (Vec<Edit>, Vec<String>) {
    evaluate_with_band_ranges(script, beat_ms, total_ms, onsets, false).0
}

/// A stretch factor shown in a note: plain decimal for ordinary sizes, scientific notation for
/// extremes, so `stretch 1e300` names `1e300` instead of a 301-digit literal.
fn format_factor(v: f64) -> String {
    if v != 0.0 && (v.abs() >= 1e12 || v.abs() < 1e-9) {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

/// As `evaluate_with_notes`, and the band the script set (`band LOW HIGH`; `band raw` turns it off):
/// the renderer applies it to each grain, since a band is not part of an edit's position.
pub fn evaluate_with_band(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
) -> ((Vec<Edit>, Vec<String>), Option<Band>) {
    evaluate_with_band_ranges(script, beat_ms, total_ms, onsets, true)
}

fn evaluate_with_band_ranges(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
    resolve_ranges: bool,
) -> ((Vec<Edit>, Vec<String>), Option<Band>) {
    let mut mix = MixSettings {
        stretch: 1.0,
        band: None,
    };
    let mut notes = Vec::new();
    let (mut list, _) = run(
        script,
        beat_ms,
        total_ms,
        onsets,
        RunStart {
            seed: 0,
            grain: Grain::default_for(beat_ms),
            length_ms: beat_ms,
            in_mix: false,
            resolve_ranges,
        },
        &mut mix,
        &mut notes,
    );
    // Whole-mix `stretch`: applied once, after every placement is rounded (docs/language.md).
    let piled = list
        .iter()
        .filter(|e| e.place_ms > 0 && (e.place_ms as f64 / mix.stretch).round() as i64 == 0)
        .count();
    for e in list.iter_mut() {
        let place = (e.place_ms as f64 / mix.stretch).round() as i64;
        if let Some(span) = e.fill_ms {
            let end = (e.place_ms.saturating_add(span) as f64 / mix.stretch).round() as i64;
            e.fill_ms = Some(end.saturating_sub(place));
        }
        e.place_ms = place;
    }
    if piled > 0 {
        let (word, verb) = if piled == 1 {
            ("grain", "starts")
        } else {
            ("grains", "start")
        };
        notes.push(format!(
            "stretch {}: {piled} {word} now {verb} at 0 ms; the grains pile up (a smaller factor keeps them apart)",
            format_factor(mix.stretch)
        ));
    } else if list.is_empty()
        && total_ms.round() > 0.0
        && (total_ms / mix.stretch).round() as i64 == 0
    {
        // No placement (or no grains): the pile-up count above has nothing to count, but the
        // factor still collapses every possible start time in this source to 0 ms, so name it
        // instead of showing only the missing-placement refusal (novice PROGRAM #2677).
        // A source whose own rounded length is 0 ms (under ~0.5 ms) is not blamed on the factor
        // (oracle edge on #2677: an 8-sample 0.36 ms WAV with `stretch 1` said "stretch 1").
        notes.push(format!(
            "stretch {}: every start time in this {} ms source lands on 0 ms; the grains pile up (a smaller factor keeps them apart)",
            format_factor(mix.stretch),
            total_ms.round() as i64
        ));
    }
    // Cap the notes the run itself raises, after every index-based edit above is done: a script
    // of many valid statements that do nothing (`mirror|mirror|...`) would otherwise build one
    // note per statement (2.4 million notes for 16 MiB) and flood stderr. `cap_notes` also folds
    // in a capped inner-mix summary so the total stays one summary.
    cap_notes(&mut notes);
    ((list, notes), mix.band)
}

/// The settings a script sets for the whole render rather than for one edit: `stretch` (the
/// whole-mix speed factor) and `band` (the one band-pass). A `mix` shares them with its parent.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MixSettings {
    pub stretch: f64,
    pub band: Option<Band>,
}

/// The state a (sub)script starts from: the RNG seed and the `slice` setting in effect. A `mix`
/// layer inherits the enclosing `slice` length and taper and the seed at the point it is written.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RunStart {
    seed: u64,
    grain: Grain,
    length_ms: f64,
    /// True inside a `mix` quote: a slice-only inner script adds nothing instead of filling the
    /// implicit two-beat grid (the oracle's (b) answer, 2026-12-22: a mix adds the quoted script's
    /// placements; slice is not a placement).
    in_mix: bool,
    /// Whether range clauses resolve against the track. False in the synthetic pre-check for a
    /// script that cannot place, where the track length and beat grid are not the real ones.
    resolve_ranges: bool,
}

/// A grain transform (`pick`, `backwards`, `speed`, `gain`, `mirror`, `snap`) changes only the
/// grains already placed. Before any placement there is nothing to change, so say so instead of
/// silently dropping the statement. A placement that ran but placed no grains (e.g. `euclid 0 8`)
/// is already named by the refusal, so only a transform with no earlier placement gets this note.
fn note_transform_before_placement(
    notes: &mut Vec<String>,
    placement_before: bool,
    number: usize,
    written: &str,
) {
    if !placement_before {
        notes.push(format!(
            "'{written}' (statement {number}): no grains placed yet, so it changes nothing; put it after a placement (grid, euclid, pat, poly or mix)"
        ));
    }
}

/// `mirror` and `snap` read the window of the last placement, and `mix` does not set one. A
/// script whose only placement is inside `mix` has grains but no window, so these used to be
/// silent no-ops; say why they changed nothing and where the placement belongs.
fn note_no_window_for_transform(
    notes: &mut Vec<String>,
    cycle: Option<Cycle>,
    list: &[Edit],
    number: usize,
    written: &str,
) {
    if cycle.is_none() && !list.is_empty() {
        notes.push(format!(
            "'{written}' (statement {}): no window outside mix, so it changes nothing; put a placement (grid, euclid, pat or poly) before it, or write it inside the mix quotes",
            number
        ));
    }
}

/// Whether a grain belongs to a resolved range by its start time (`[A, B)`, half-open).
fn in_resolved_range(place_ms: i64, range: ResolvedRange) -> bool {
    range.start_ms <= place_ms && place_ms < range.end_ms
}

/// How many grains in the list currently start inside the range.
fn ranged_selected_count(list: &[Edit], range: ResolvedRange) -> usize {
    list.iter()
        .filter(|e| in_resolved_range(e.place_ms, range))
        .count()
}

/// A ranged transform that selects no grains changes nothing; say why instead of leaving the
/// statement silent (docs/language.md, "Ranges").
fn note_ranged_transform_no_grains(script: &Script, s: &Stmt, notes: &mut Vec<String>) {
    let at = if script.is_file {
        format!("'{}' (statement {}, line {})", s.written, s.number, s.line)
    } else {
        format!("'{}' (statement {})", s.written, s.number)
    };
    notes.push(format!(
        "{at}: no grains start in that range, so it changes nothing"
    ));
}

/// A ranged placement that removes the lone grain an un-ranged long-window grid described makes
/// that note stale; drop it with its tracked indices.
fn clear_grid_overflow_note(
    notes: &mut Vec<String>,
    overflow: &mut Option<usize>,
    clamped: &mut [usize],
    pick_onset: &mut [usize],
    bare: &mut Option<usize>,
) {
    let Some(idx) = overflow.take() else { return };
    if notes.get(idx).is_some() {
        notes.remove(idx);
        shift_after(clamped, idx);
        shift_after(pick_onset, idx);
        if let Some(b) = bare.as_mut() {
            if *b > idx {
                *b -= 1;
            }
        }
    }
}

/// Paint a ranged placement's full grain sequence into the edit list: remove existing grains
/// whose start falls in `[range.start_ms, range.end_ms)`, insert the placement's grains there
/// (remapping their source into `from` when the statement has a material window), and keep the
/// list sorted (stable, so existing and new ties keep insertion order). Returns whether any
/// grain of the placement was kept.
fn apply_ranged_placement(
    list: &mut Vec<Edit>,
    edits: Vec<Edit>,
    range: ResolvedRange,
    from: Option<ResolvedRange>,
) -> bool {
    list.retain(|e| !in_resolved_range(e.place_ms, range));
    let mut added = false;
    for mut edit in edits {
        if in_resolved_range(edit.place_ms, range) {
            if let Some(f) = from {
                remap_source(&mut edit, range, f);
            }
            list.push(edit);
            added = true;
        }
    }
    list.sort_by_key(|e| e.place_ms);
    added
}

/// Map a kept grain's source start into a `from C..D` material window. A non-filled grain wraps
/// modulo `D - C` and its tail may ring past `D`; a filled grain is deterministic inside the
/// largest pool that keeps its cut inside `from` (`max(1, (D - C) - len_ms + 1)`, one start when
/// `from` is shorter than the grain), so `from` takes no RNG draw.
fn remap_source(edit: &mut Edit, range: ResolvedRange, from: ResolvedRange) {
    let offset = edit.place_ms - range.start_ms;
    let window = from.end_ms - from.start_ms;
    let wrapped = if edit.fill_ms.is_some() {
        let pool = (window - edit.len_ms + 1).max(1);
        offset.rem_euclid(pool)
    } else {
        offset.rem_euclid(window.max(1))
    };
    edit.source_ms = Some(from.start_ms + wrapped);
}

/// The script's statements in order. `start.seed` is the seed the stream starts from (0 for a
/// script, the enclosing script's seed for a `mix`), and a `seed` statement changes it. `mix`
/// collects the whole-mix settings of every `stretch` and `band` statement (a `mix` shares them,
/// so they are whole-mix too).
fn run(
    script: &Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
    start: RunStart,
    mix: &mut MixSettings,
    notes: &mut Vec<String>,
) -> (Vec<Edit>, SeedFate) {
    let resolve_ranges = start.resolve_ranges;
    let mut list: Vec<Edit> = Vec::new();
    let mut grain = start.grain;
    let mut length_ms = start.length_ms;
    let seed0 = start.seed;
    let implicit_fill = !start.in_mix
        && !script.statements.iter().any(|statement| {
            matches!(
                statement.op.as_str(),
                "grid" | "euclid" | "pat" | "poly" | "mix"
            )
        });
    let mut seed_value = seed0;
    let mut rng: u64 = seed0;
    let mut cycle: Option<Cycle> = None;
    // The statement that owns the current list, for the slice-after placement note: the last
    // non-mix placement that set the list, or `mix` when it is the only placement. Naming the
    // first placement blamed grid after pat had replaced its list.
    let mut list_owner: Option<&'static str> = None;
    // Statement number of the last non-grid placement that produced the current list, so a
    // valid `grid` can say whose grains it replaces — but only while that list is non-empty
    // (a `mute` or zero-hit `euclid` may already have emptied it).
    let mut list_placement: Option<usize> = None;
    // A grid overflow note describes the grains that grid placed. If a later `pat`, `euclid` or
    // `poly` replaces that list, the note is rewritten to name the replacement (no stale
    // "1 grain" beside the real grain count; novice PROGRAM #2868); another `grid` drops it
    // silently like any grid replacing a grid.
    let mut grid_overflow_note: Option<usize> = None;
    // A bare `grid` says what its default is; if a later placement replaces its list, rewrite
    // that note to say the grid has no effect instead of advising "write 'grid 1'" (novice #2793).
    // Remember whether the bare grid was `grid fill` so the note and rewrite name `grid 2 fill`.
    let mut bare_grid_note: Option<usize> = None;
    let mut bare_grid_fill = false;
    // A `slice` written after a placement only matters if a later placement actually places
    // grains. A later statement that looks like a placement but places none (`mix "bogus 3"`,
    // `mix ""`, `grid 0` dropped at parse) does not consume the slice, so the position note must
    // still print. Remember each slice's (position note, clamped note) until a later placement
    // places grains: then emit any clamped note; if none does, emit the position note.
    let mut pending_slices: Vec<(String, Option<String>)> = Vec::new();
    // Indices in `notes` of "slice is longer than the source; it plays to the source's end"
    // notes for this run. If the run ends with no grains (a zero-hit euclid, a mute that takes
    // every grain), nothing plays to the source's end, so those notes are dropped.
    let mut clamped_notes: Vec<usize> = Vec::new();
    // Indices in `notes` of "no onsets were detected..." notes from `pick onset`. A later
    // placement replaces the list those grains belonged to, so drop the note with the list
    // (`grid 2 | pick onset | grid 3` stays silent, as documented).
    let mut pick_onset_notes: Vec<usize> = Vec::new();
    // A `seed` is only useful if some later operator that takes the seed runs. A later operator
    // that is syntactically present but does nothing (an empty `mix`, a placement that placed no
    // grains) does not count as one after it, so the seed warning is deferred until the end, when
    // each placement's result is known.
    let mut pending_seeds: Vec<(usize, String)> = Vec::new();
    let mut fruitful = vec![false; script.statements.len()];
    // Whether a `pick random`/`backwards` statement actually drew from the RNG: on an empty list
    // (or a source with no whole ms for `pick random`) it takes no draw, so a seed before it is
    // still unused and must warn instead of being kept quiet by the statement's mere presence.
    let mut drew = vec![false; script.statements.len()];
    // How this script consumes the seed it was handed (the enclosing seed for a `mix` layer):
    // record whether a real draw ran before the first inner `seed` statement and whether any
    // inner `seed` appeared, so a syntactically present draw on an empty list does not count.
    let mut mix_fates: Vec<Option<SeedFate>> = vec![None; script.statements.len()];
    let mut first_seed_seen = false;
    let mut drew_before_seed = false;
    // The first draw that found no grains (empty list or no source length), for the seed note
    // when this script is a `mix` layer whose inner draw did not use the enclosing seed.
    let mut drawless_draw: Option<String> = None;
    // Whether a placement operator (`GRID_PLACEMENTS`) appeared before the current statement.
    // Computed once while walking the statements so notes do not rescan the whole prefix per
    // statement (a 1 MiB script of `mirror|` repeated was quadratic and took over a minute).
    let mut placement_before = false;
    for (i, s) in script.statements.iter().enumerate() {
        if i > 0 && GRID_PLACEMENTS.contains(&script.statements[i - 1].op.as_str()) {
            placement_before = true;
        }
        // Resolve the statement's range before running it. A bad range drops the whole statement
        // and never falls back to the whole track. A resolved `from C..D` material window rides
        // with its `@ A..B` range.
        let (ranged, from_range): (Option<ResolvedRange>, Option<ResolvedRange>) =
            if !resolve_ranges {
                (None, None)
            } else if let Some(range) = s.range.as_ref() {
                let drop_note = |reason: &str, notes: &mut Vec<String>| {
                    let at = if script.is_file {
                        format!("'{}' (statement {}, line {})", s.written, s.number, s.line)
                    } else {
                        format!("'{}' (statement {})", s.written, s.number)
                    };
                    notes.push(format!("{at}: {reason} (dropped)"));
                };
                // A bad `from` has its own beat-independent reason; surface it before the `@`
                // range's missing-grid error hides it. An error in `@` itself still comes first.
                if (!beat_ms.is_finite() || beat_ms <= 0.0)
                    && beat_independent_range_error(range, total_ms).is_none()
                {
                    if let Some(from) = s.from.as_ref() {
                        if let Some(err) = beat_independent_range_error(from, total_ms) {
                            drop_note(&err, notes);
                            continue;
                        }
                    }
                }
                match resolve_range(range, beat_ms, total_ms) {
                    Err(e) => {
                        drop_note(&e, notes);
                        continue;
                    }
                    Ok(resolved) => {
                        let from_resolved = if let Some(from) = s.from.as_ref() {
                            match resolve_range(from, beat_ms, total_ms) {
                                Err(e) => {
                                    drop_note(&e, notes);
                                    continue;
                                }
                                Ok(f) => Some(f),
                            }
                        } else {
                            None
                        };
                        let supported = matches!(
                            s.op.as_str(),
                            "grid"
                                | "euclid"
                                | "pat"
                                | "poly"
                                | "mix"
                                | "pick"
                                | "backwards"
                                | "speed"
                                | "ss"
                                | "snap"
                                | "gain"
                                | "mute"
                                | "mirror"
                                | "slice"
                                | "band"
                        );
                        if !supported {
                            drop_note("ranges are not implemented yet", notes);
                            continue;
                        }
                        (Some(resolved), from_resolved)
                    }
                }
            } else if s.from.is_some() {
                let at = if script.is_file {
                    format!("'{}' (statement {}, line {})", s.written, s.number, s.line)
                } else {
                    format!("'{}' (statement {})", s.written, s.number)
                };
                notes.push(format!(
                "{at}: from needs a range before it (write grid 1 @ 0..25 from 50..75) (dropped)"
            ));
                continue;
            } else {
                (None, None)
            };
        match s.op.as_str() {
            "seed" => {
                if let Some(v) = s.args.first().and_then(|w| w.parse::<u64>().ok()) {
                    rng = v;
                    seed_value = v;
                    first_seed_seen = true;
                    // A seed with no useful operator after it changes no take: a beginner reads
                    // `seed 7` as "use seed 7 here", so say where it has to go. The note is
                    // emitted at the end so a later `mix` that adds no grains or a placement that
                    // places no grains does not suppress it.
                    pending_seeds.push((i, v.to_string()));
                }
            }
            "mix" => {
                if let Some(sub) = mix_script(&s.args) {
                    let mut inner_notes = Vec::new();
                    // The inner script runs on a copy: a mix refused by the merged-grain cap must
                    // not leak its whole-mix `stretch` or `band` into the outer render, nor count
                    // as using the enclosing seed, because its list is unchanged.
                    let mut inner_mix = *mix;
                    let (inner, inner_fate) = run(
                        &sub,
                        beat_ms,
                        total_ms,
                        onsets,
                        RunStart {
                            seed: seed_value,
                            grain,
                            length_ms,
                            in_mix: true,
                            resolve_ranges,
                        },
                        &mut inner_mix,
                        &mut inner_notes,
                    );
                    // `mix @ A..B` runs the inner script whole, then merges only the layer's
                    // grains that start in the range; the inner stream and draws are unchanged.
                    let inner_placed = !inner.is_empty();
                    let inner: Vec<Edit> = match ranged {
                        Some(range) => inner
                            .into_iter()
                            .filter(|e| range.start_ms <= e.place_ms && e.place_ms < range.end_ms)
                            .collect(),
                        None => inner,
                    };
                    // A union shares the placed-grain cap: without it, many mix statements pile
                    // up past 65536 edits (each placement alone is capped) and render without bound.
                    if list.len() + inner.len() > PAT_MAX_SLOTS {
                        // The refusal discards the inner list, but a dropped statement inside
                        // the quoted script is still the user's mistake and is noted like any
                        // other; runtime notes about the discarded list are dropped with it.
                        notes.extend(
                            sub.notes
                                .iter()
                                .map(|n| format!("statement {}'s inner mix: {n}", s.number)),
                        );
                        notes.push(format!(
                            "'mix' (statement {}): more than {PAT_MAX_SLOTS} grains in the merged list; the list is unchanged",
                            s.number
                        ));
                        continue;
                    }
                    let added = !inner.is_empty();
                    let settings_changed = inner_mix != *mix;
                    let inner_quiet = sub.notes.is_empty() && inner_notes.is_empty();
                    *mix = inner_mix;
                    mix_fates[i] = Some(inner_fate);
                    // The inner script's own notes (a dropped statement) say `(statement N)` with the
                    // inner numbering; prefix the outer mix's position or the note points at the
                    // wrong outer statement (novice PROGRAM #2630: inner 'bogus 3' statement 2, outer
                    // mix is statement 3). Notes raised while evaluating the inner script get the
                    // same prefix, so every inner note is located the same way.
                    // Inner parse and evaluation notes meet the same way as at top level: in the
                    // inner script's written statement order (stable, unnumbered notes last).
                    let mut inner_all: Vec<String> = sub
                        .notes
                        .iter()
                        .chain(inner_notes.iter())
                        .cloned()
                        .collect();
                    inner_all.sort_by_key(|n| note_statement_number(n).unwrap_or(usize::MAX));
                    notes.extend(
                        inner_all
                            .iter()
                            .map(|n| format!("statement {}'s inner mix: {n}", s.number)),
                    );
                    // A mix that adds no grains and changes no whole-mix setting is a silent
                    // no-op like a transform before a placement. Say so, unless the inner script
                    // already explained it (a dropped statement, a failed draw) or only set the
                    // whole-mix `stretch`/`band`.
                    if !added && !inner_placed && inner_quiet && !settings_changed {
                        let at = if script.is_file {
                            format!("'{}' (statement {}, line {})", s.written, s.number, s.line)
                        } else {
                            format!("'{}' (statement {})", s.written, s.number)
                        };
                        let why = if sub.statements.is_empty() {
                            "the quoted script is empty"
                        } else {
                            "the quoted script placed no grains"
                        };
                        notes.push(format!(
                            "{at}: {why}, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")"
                        ));
                    }
                    list.extend(inner);
                    if added {
                        fruitful[i] = true;
                        list_placement = Some(s.number);
                        if list_owner.is_none() {
                            list_owner = Some("mix");
                        }
                        consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                    }
                }
            }
            "slice" => {
                let relative = s
                    .args
                    .first()
                    .is_some_and(|word| word.starts_with(['/', '*']));
                let chained = relative && i > 0 && script.statements[i - 1].op == "slice";
                let unit = if chained { length_ms } else { beat_ms };
                // A placement before this slice fixed the grains' length: the new setting only
                // reaches placements after it, so say so (`slice` silently did nothing).
                if let Some((mut g, length)) = parse_slice_length(&s.args, unit) {
                    // A grain longer than the source plays to the source's end: clamp it here, so
                    // the note is true and nothing downstream plans a buffer past the source for
                    // a grain that could only ever read `total_ms` of it (a 5 000 000 ms slice
                    // took a minute and 1.3 GiB to render 24 s of audio).
                    let length = length.min(total_ms);
                    let clamped = g.len_ms as f64 > total_ms;
                    // Round up: at 44100 Hz a 20.5 ms source is 904 frames and a 20 ms grain is 882,
                    // so the truncated length would cut the source's last frame.
                    g.len_ms = g.len_ms.min(total_ms.ceil() as i64).max(1);
                    // A clamped slice after the last placement reaches no grain: printing "it plays
                    // to the source's end" beside "it does not change grid's grains" contradicts
                    // itself (novice PROGRAM #2718). Say only the position note.
                    let clamped_note = clamped.then(|| {
                        format!(
                            "'slice {}': slice is longer than the source ({} ms); it plays to the source's end",
                            s.args.join(" "),
                            total_ms.floor() as i64
                        )
                    });
                    if let Some(range) = ranged {
                        // A ranged `slice` is a transform on grains already placed, not a
                        // setting: it never changes the length for later placements and never
                        // triggers the implicit two-beat filled grid.
                        if ranged_selected_count(&list, range) == 0 {
                            note_ranged_transform_no_grains(script, s, notes);
                        } else {
                            if let Some(note) = clamped_note {
                                clamped_notes.push(notes.len());
                                notes.push(note);
                            }
                            let env_written = s.args.get(1).is_some_and(|w| w == "env");
                            for e in list.iter_mut() {
                                if !in_resolved_range(e.place_ms, range) {
                                    continue;
                                }
                                e.len_ms = g.len_ms;
                                if env_written {
                                    e.env_pct = g.env_pct;
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(note) = &clamped_note {
                        if !placement_before {
                            clamped_notes.push(notes.len());
                            notes.push(note.clone());
                        }
                    }
                    // `grid 2 | slice 400` renders exactly `grid 2`: the placement already made
                    // its grains. A seed after every operator warns too; a beginner expects it.
                    // A placement after the slice consumes it (the slice sets that placement's
                    // length), so `grid 1 | slice 100 | grid 2` renders like `slice 100 | grid 2`
                    // and is not a misplaced setting; the earlier grid is replaced silently.
                    if placement_before {
                        let owner = list_owner.unwrap_or("grid");
                        let position = format!(
                            "'slice {}' (statement {}) comes after {owner}, so it does not change {owner}'s grains; put slice before {owner} to change them",
                            s.args.join(" "),
                            s.number
                        );
                        pending_slices.push((position, clamped_note));
                    }
                    if chained && s.args.len() == 1 {
                        g.env_pct = grain.env_pct;
                    }
                    grain = g;
                    length_ms = length;
                } else if let Some(word) = s.args.first().filter(|w| w.starts_with(['/', '*'])) {
                    // The parser validated the words with a dummy 1000 ms unit, so a statement
                    // that survived parsing can still resolve under 1 ms at the real beat (e.g.
                    // `slice /1500` at 510 ms: 0.34 ms rounds to 0). Say why it does nothing
                    // instead of silently keeping the old length, as a parse-time drop would.
                    let op = word.chars().next().unwrap_or('/');
                    let at = if script.is_file {
                        format!("'{}' (statement {}, line {})", s.written, s.number, s.line)
                    } else {
                        format!("'{}' (statement {})", s.written, s.number)
                    };
                    notes.push(format!(
                        "{at}: slice {op}N is shorter than 1 ms, you wrote {word} (try slice {op}4); the slice is unchanged (dropped)"
                    ));
                    continue;
                }
                if implicit_fill
                    && script
                        .statements
                        .get(i + 1)
                        .is_none_or(|next| next.op != "slice")
                {
                    if let Some((edits, clock)) =
                        filled_grid(2.0, beat_ms, length_ms, total_ms, grain)
                    {
                        list = edits;
                        cycle = Some(clock);
                    } else if beat_ms.is_finite() && beat_ms > 0.0 && length_ms > 0.0 {
                        notes.push(format!(
                            "filled grid exceeds {PAT_MAX_SLOTS} grains; use a longer slice"
                        ));
                    }
                }
            }
            "grid" => {
                if let Some((n, fill)) = grid_args(&s.args) {
                    let bare = n.is_none();
                    let beats = n.and_then(|w| w.parse::<f64>().ok()).unwrap_or(2.0);
                    // Say what a bare `grid` means: the docs default was a real point of confusion (novice PROGRAM #2548).
                    // `grid fill` with no number is `grid 2 fill`, not `grid 2`: say which statement it is.
                    let push_bare =
                        |notes: &mut Vec<String>,
                         bare_grid_note: &mut Option<usize>,
                         bare_grid_fill: &mut bool| {
                            notes.push(bare_grid_note_text(fill));
                            *bare_grid_note = Some(notes.len() - 1);
                            *bare_grid_fill = fill;
                        };
                    if fill {
                        if let Some((edits, clock)) =
                            filled_grid(beats, beat_ms, length_ms, total_ms, grain)
                        {
                            if let Some(range) = ranged {
                                if range.start_ms == 0
                                    && grid_overflow_note.is_some()
                                    && list.iter().any(|e| e.place_ms == 0)
                                {
                                    clear_grid_overflow_note(
                                        notes,
                                        &mut grid_overflow_note,
                                        &mut clamped_notes,
                                        &mut pick_onset_notes,
                                        &mut bare_grid_note,
                                    );
                                }
                                let added =
                                    apply_ranged_placement(&mut list, edits, range, from_range);
                                if bare {
                                    push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                                }
                                list_placement = None;
                                list_owner = Some("grid");
                                if added {
                                    fruitful[i] = true;
                                    consume_slice_notes(
                                        &mut pending_slices,
                                        notes,
                                        &mut clamped_notes,
                                    );
                                }
                                cycle = Some(clock);
                                continue;
                            }
                            note_grid_replaced(
                                notes,
                                &mut grid_overflow_note,
                                &mut bare_grid_note,
                                bare_grid_fill,
                                &mut clamped_notes,
                                &mut pick_onset_notes,
                                "grid",
                            );
                            if bare {
                                push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                            }
                            note_grid_replaces_placement(notes, script, s, &list, list_placement);
                            list = edits;
                            list_placement = None;
                            list_owner = Some("grid");
                            if !list.is_empty() {
                                fruitful[i] = true;
                                consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                            }
                            cycle = Some(clock);
                        } else {
                            if bare {
                                push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                            }
                            if beats.is_finite()
                                && beats > 0.0
                                && beat_ms.is_finite()
                                && beat_ms > 0.0
                                && length_ms > 0.0
                            {
                                notes.push(format!("filled grid exceeds {PAT_MAX_SLOTS} grains; use a longer slice"));
                            }
                        }
                        continue;
                    }
                    let Some(edits) = grid_starts(n, beat_ms, total_ms, grain) else {
                        if bare {
                            push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                        }
                        notes.push(format!(
                            "'grid {}': more than {PAT_MAX_SLOTS} grains over this source; the list is unchanged",
                            if s.args.is_empty() { "2".to_string() } else { s.args.join(" ") }
                        ));
                        continue;
                    };
                    if let Some(range) = ranged {
                        if range.start_ms == 0
                            && grid_overflow_note.is_some()
                            && list.iter().any(|e| e.place_ms == 0)
                        {
                            clear_grid_overflow_note(
                                notes,
                                &mut grid_overflow_note,
                                &mut clamped_notes,
                                &mut pick_onset_notes,
                                &mut bare_grid_note,
                            );
                        }
                        // The long-window note describes this grid's own single grain, not the
                        // whole list (which may still hold surviving grains outside the range).
                        let lone_grain = edits.len() == 1;
                        let added = apply_ranged_placement(&mut list, edits, range, from_range);
                        if bare {
                            push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                        }
                        list_placement = None;
                        list_owner = Some("grid");
                        if added {
                            fruitful[i] = true;
                            consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                        }
                        if added && lone_grain && beats * beat_ms >= total_ms {
                            notes.push(format!(
                                "grid {}: the window is longer than the source; 1 grain",
                                if s.args.is_empty() {
                                    "2".to_string()
                                } else {
                                    s.args.join(" ")
                                }
                            ));
                            grid_overflow_note = Some(notes.len() - 1);
                        }
                        cycle = Some(Cycle {
                            cycle_ms: beats * beat_ms,
                            slot_ms: beats * beat_ms,
                            cycle_beats: Some(beats),
                            beat_ms,
                        });
                        continue;
                    }
                    note_grid_replaced(
                        notes,
                        &mut grid_overflow_note,
                        &mut bare_grid_note,
                        bare_grid_fill,
                        &mut clamped_notes,
                        &mut pick_onset_notes,
                        "grid",
                    );
                    if bare {
                        push_bare(notes, &mut bare_grid_note, &mut bare_grid_fill);
                    }
                    note_grid_replaces_placement(notes, script, s, &list, list_placement);
                    list = edits;
                    list_placement = None;
                    list_owner = Some("grid");
                    if !list.is_empty() {
                        fruitful[i] = true;
                        consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                    }
                    // One window longer than the source gives one grain at 0 ms: say so, the bytes are the same.
                    // The note is only kept if this list is still the one that plays (a later placement
                    // replaces the list and clears it above).
                    if list.len() == 1 && beats * beat_ms >= total_ms {
                        notes.push(format!(
                            "grid {}: the window is longer than the source; 1 grain",
                            if s.args.is_empty() {
                                "2".to_string()
                            } else {
                                s.args.join(" ")
                            }
                        ));
                        grid_overflow_note = Some(notes.len() - 1);
                    }
                    cycle = Some(Cycle {
                        cycle_ms: beats * beat_ms,
                        slot_ms: beats * beat_ms,
                        cycle_beats: Some(beats),
                        beat_ms,
                    });
                }
            }
            "euclid" => {
                let k = s.args.first().and_then(|w| w.parse::<i64>().ok());
                let n = s.args.get(1).and_then(|w| w.parse::<i64>().ok());
                if let (Some(k), Some(n)) = (k, n) {
                    match euclid_places(k, n, beat_ms, total_ms, grain) {
                        Some(edits) => {
                            if let Some(range) = ranged {
                                if range.start_ms == 0
                                    && grid_overflow_note.is_some()
                                    && list.iter().any(|e| e.place_ms == 0)
                                {
                                    clear_grid_overflow_note(
                                        notes,
                                        &mut grid_overflow_note,
                                        &mut clamped_notes,
                                        &mut pick_onset_notes,
                                        &mut bare_grid_note,
                                    );
                                }
                                let added = apply_ranged_placement(&mut list, edits, range, from_range);
                                list_placement = Some(s.number);
                                list_owner = Some("euclid");
                                if added {
                                    fruitful[i] = true;
                                    consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                                }
                                if n > 0 {
                                    cycle = Some(Cycle {
                                        cycle_ms: beat_ms,
                                        slot_ms: beat_ms / n as f64,
                                        cycle_beats: Some(1.0),
                                        beat_ms,
                                    });
                                }
                                continue;
                            }
                            note_grid_replaced(
                                notes,
                                &mut grid_overflow_note,
                                &mut bare_grid_note,
                                bare_grid_fill,
                                &mut clamped_notes,
                                &mut pick_onset_notes,
                                "euclid",
                            );
                            list = edits;
                            list_placement = Some(s.number);
                            list_owner = Some("euclid");
                            if !list.is_empty() {
                                fruitful[i] = true;
                                consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                            }
                            if n > 0 {
                                cycle = Some(Cycle {
                                    cycle_ms: beat_ms,
                                    slot_ms: beat_ms / n as f64,
                                    cycle_beats: Some(1.0),
                                    beat_ms,
                                });
                            }
                        }
                        None => notes.push(format!(
                            "'euclid {k} {n}': more than {PAT_MAX_SLOTS} grains over this source; the list is unchanged"
                        )),
                    }
                }
            }
            "poly" => {
                if let Some(counts) = poly_counts(&s.args) {
                    match poly_places(&counts, beat_ms, total_ms, grain) {
                        Some(edits) => {
                            if let Some(range) = ranged {
                                if range.start_ms == 0
                                    && grid_overflow_note.is_some()
                                    && list.iter().any(|e| e.place_ms == 0)
                                {
                                    clear_grid_overflow_note(
                                        notes,
                                        &mut grid_overflow_note,
                                        &mut clamped_notes,
                                        &mut pick_onset_notes,
                                        &mut bare_grid_note,
                                    );
                                }
                                let added = apply_ranged_placement(&mut list, edits, range, from_range);
                                list_placement = Some(s.number);
                                list_owner = Some("poly");
                                if added {
                                    fruitful[i] = true;
                                    consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                                }
                                if let Some(l) = poly_lcm(&counts) {
                                    cycle = Some(Cycle {
                                        cycle_ms: beat_ms,
                                        slot_ms: beat_ms / l as f64,
                                        cycle_beats: Some(1.0),
                                        beat_ms,
                                    });
                                }
                                continue;
                            }
                            note_grid_replaced(
                                notes,
                                &mut grid_overflow_note,
                                &mut bare_grid_note,
                                bare_grid_fill,
                                &mut clamped_notes,
                                &mut pick_onset_notes,
                                "poly",
                            );
                            list = edits;
                            list_placement = Some(s.number);
                            list_owner = Some("poly");
                            if !list.is_empty() {
                                fruitful[i] = true;
                                consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                            }
                            if let Some(l) = poly_lcm(&counts) {
                                cycle = Some(Cycle {
                                    cycle_ms: beat_ms,
                                    slot_ms: beat_ms / l as f64,
                                    cycle_beats: Some(1.0),
                                    beat_ms,
                                });
                            }
                        }
                        None => notes.push(format!(
                            "'poly {}': more than {PAT_MAX_SLOTS} grains over this source; the list is unchanged",
                            s.args.join(" ")
                        )),
                    }
                }
            }
            "pat" => {
                if let Some((spec, cyc, rot, acc)) = pat_args(&s.args) {
                    if let Some((edits, c)) =
                        pat_grid(spec, cyc, rot, acc.as_deref(), beat_ms, total_ms, grain)
                    {
                        if let Some(range) = ranged {
                            if range.start_ms == 0
                                && grid_overflow_note.is_some()
                                && list.iter().any(|e| e.place_ms == 0)
                            {
                                clear_grid_overflow_note(
                                    notes,
                                    &mut grid_overflow_note,
                                    &mut clamped_notes,
                                    &mut pick_onset_notes,
                                    &mut bare_grid_note,
                                );
                            }
                            let added = apply_ranged_placement(&mut list, edits, range, from_range);
                            list_placement = Some(s.number);
                            list_owner = Some("pat");
                            if added {
                                fruitful[i] = true;
                                consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                            }
                            cycle = Some(c);
                            continue;
                        }
                        note_grid_replaced(
                            notes,
                            &mut grid_overflow_note,
                            &mut bare_grid_note,
                            bare_grid_fill,
                            &mut clamped_notes,
                            &mut pick_onset_notes,
                            "pat",
                        );
                        list = edits;
                        list_placement = Some(s.number);
                        list_owner = Some("pat");
                        if !list.is_empty() {
                            fruitful[i] = true;
                            consume_slice_notes(&mut pending_slices, notes, &mut clamped_notes);
                        }
                        cycle = Some(c);
                    } else if beat_ms.is_finite() && beat_ms > 0.0 && pat_resolves(&s.args) {
                        let cycle_too_long =
                            crate::pattern::resolve_pattern(spec, cyc, rot, acc.as_deref())
                                .is_ok_and(|(_, cycle_beats, _)| {
                                    !(beat_ms * cycle_beats).is_finite()
                                });
                        if cycle_too_long {
                            notes.push(format!(
                                "'pat {}': the cycle is too long to represent at this tempo; the list is unchanged",
                                s.args.join(" ")
                            ));
                        } else {
                            notes.push(format!(
                                "'pat {}': more than {PAT_MAX_SLOTS} slots over this source (a longer cyc or a shorter pattern); the list is unchanged",
                                s.args.join(" ")
                            ));
                        }
                    }
                }
            }
            "pick" if s.args.first().map(String::as_str) == Some("onset") => {
                if let Some(range) = ranged {
                    if ranged_selected_count(&list, range) == 0 {
                        note_ranged_transform_no_grains(script, s, notes);
                        continue;
                    }
                    drop_pick_onset_notes(
                        notes,
                        &mut pick_onset_notes,
                        &mut clamped_notes,
                        &mut grid_overflow_note,
                        &mut bare_grid_note,
                    );
                    let used = pick_onset(&mut list, onsets, total_ms, Some(range), from_range);
                    if onsets.is_empty() {
                        notes.push(format!(
                            "'pick onset' (statement {}): no onsets were detected in the source (silence or no sharp attacks), so the grains keep their own source times",
                            s.number
                        ));
                        pick_onset_notes.push(notes.len() - 1);
                    } else if !used {
                        let window = from_range.unwrap_or(range);
                        notes.push(format!(
                            "'pick onset' (statement {}): no onset at or after any grain's source time could be used in range {}..{} ms, so the grains keep their own source times",
                            s.number, window.start_ms, window.end_ms
                        ));
                        pick_onset_notes.push(notes.len() - 1);
                    }
                } else {
                    drop_pick_onset_notes(
                        notes,
                        &mut pick_onset_notes,
                        &mut clamped_notes,
                        &mut grid_overflow_note,
                        &mut bare_grid_note,
                    );
                    let placed = !list.is_empty();
                    if !placed {
                        note_transform_before_placement(
                            notes,
                            placement_before,
                            s.number,
                            "pick onset",
                        );
                    }
                    let used = pick_onset(&mut list, onsets, total_ms, None, None);
                    if placed {
                        if onsets.is_empty() {
                            notes.push(format!(
                                "'pick onset' (statement {}): no onsets were detected in the source (silence or no sharp attacks), so the grains keep their own source times",
                                s.number
                            ));
                            pick_onset_notes.push(notes.len() - 1);
                        } else if !used {
                            notes.push(format!(
                                "'pick onset' (statement {}): no onset at or after any grain's source time could be used, so the grains keep their own source times",
                                s.number
                            ));
                            pick_onset_notes.push(notes.len() - 1);
                        }
                    }
                }
            }
            "pick" if s.args.first().map(String::as_str) == Some("random") => {
                if let Some(range) = ranged {
                    if ranged_selected_count(&list, range) == 0 {
                        note_ranged_transform_no_grains(script, s, notes);
                        drawless_draw.get_or_insert_with(|| "pick random".to_string());
                        continue;
                    }
                    drop_pick_onset_notes(
                        notes,
                        &mut pick_onset_notes,
                        &mut clamped_notes,
                        &mut grid_overflow_note,
                        &mut bare_grid_note,
                    );
                    drew[i] = true;
                    if !first_seed_seen {
                        drew_before_seed = true;
                    }
                    pick_random(&mut list, &mut rng, total_ms, Some(range), from_range);
                } else {
                    if list.is_empty() {
                        note_transform_before_placement(
                            notes,
                            placement_before,
                            s.number,
                            "pick random",
                        );
                    }
                    // `pick_random` draws only when the list has grains and the source has at least
                    // one whole ms to pick from; otherwise the seed stream is untouched. When it does
                    // draw, every grain gets a new source time, so an earlier `pick onset` note that
                    // the grains kept their own source times is stale.
                    if !list.is_empty() && total_ms.floor() as u64 > 0 {
                        drop_pick_onset_notes(
                            notes,
                            &mut pick_onset_notes,
                            &mut clamped_notes,
                            &mut grid_overflow_note,
                            &mut bare_grid_note,
                        );
                        drew[i] = true;
                        if !first_seed_seen {
                            drew_before_seed = true;
                        }
                    } else {
                        drawless_draw.get_or_insert_with(|| "pick random".to_string());
                    }
                    pick_random(&mut list, &mut rng, total_ms, None, None);
                }
            }
            "backwards" => {
                // A bare `backwards` means every grain (P = 1); the number is optional.
                let p = if s.args.is_empty() {
                    Some(1.0)
                } else {
                    parse_probability(&s.args)
                };
                if let Some(p) = p {
                    let label = if s.args.is_empty() {
                        "backwards".to_string()
                    } else {
                        format!("backwards {}", s.args.join(" "))
                    };
                    if let Some(range) = ranged {
                        let selected = ranged_selected_count(&list, range);
                        if selected == 0 {
                            note_ranged_transform_no_grains(script, s, notes);
                            drawless_draw.get_or_insert(label);
                        } else {
                            drew[i] = true;
                            if !first_seed_seen {
                                drew_before_seed = true;
                            }
                            backwards(&mut list, &mut rng, p, Some(range));
                            // A bare `backwards` says which operator moves the hits without
                            // changing bytes, when the selected grains number at least two.
                            if s.args.is_empty() && selected > 1 {
                                notes.push("'backwards' reverses each grain's sound, not the order of hits; add 'mirror' to the script to reverse the order of hits".to_string());
                            }
                        }
                    } else {
                        if list.is_empty() {
                            note_transform_before_placement(
                                notes,
                                placement_before,
                                s.number,
                                &label,
                            );
                        }
                        if !list.is_empty() {
                            drew[i] = true;
                            if !first_seed_seen {
                                drew_before_seed = true;
                            }
                        } else {
                            drawless_draw.get_or_insert(label);
                        }
                        backwards(&mut list, &mut rng, p, None);
                        // A bare `backwards` is the usual way someone asks for "the same rhythm
                        // backwards": the sound reverses but the hits keep their order (novice
                        // LANGUAGE #2730). Say which operator moves the hits, without changing bytes.
                        if s.args.is_empty() && list.len() > 1 {
                            notes.push("'backwards' reverses each grain's sound, not the order of hits; add 'mirror' to the script to reverse the order of hits".to_string());
                        }
                    }
                }
            }
            "mute" => match (cycle, mute_beats(&s.args)) {
                (Some(c), Some(beats)) => {
                    if ranged.is_some_and(|r| ranged_selected_count(&list, r) == 0) {
                        note_ranged_transform_no_grains(script, s, notes);
                    } else {
                        // A beat at or past the window's end matches no grain: say so, the others still apply.
                        // A window with no length (a source shorter than a beat) is `mute`'s own no-op: no note.
                        let sized = c.cycle_ms.is_finite() && c.cycle_ms > 0.0;
                        let window = (c.cycle_ms / beat_ms).round() as i64;
                        let selected_before =
                            ranged.map_or(list.len(), |r| ranged_selected_count(&list, r));
                        mute(&mut list, c, beat_ms, &beats, ranged);
                        let selected_after =
                            ranged.map_or(list.len(), |r| ranged_selected_count(&list, r));
                        let past: Vec<i64> = beats
                            .iter()
                            .copied()
                            .filter(|&k| (k - 1) as f64 * beat_ms >= c.cycle_ms)
                            .collect();
                        for k in past.iter().filter(|_| sized) {
                            notes.push(format!(
                                "'mute {}': beat {k} is past the window (it has beats 1 to {window}); that beat is ignored",
                                s.args.join(" ")
                            ));
                        }
                        // A beat inside the window that removed nothing is the other silent case:
                        // the list has no hit exactly there (novice LANGUAGE #2230 expected mute 2
                        // to take the tresillo's second hit, which is at half a beat, not on
                        // beat 2).
                        let removed = selected_before - selected_after;
                        let inside = beats.iter().filter(|k| !past.contains(k)).count();
                        if sized && inside > 0 && removed == 0 {
                            let where_ = if ranged.is_some() {
                                " in that range"
                            } else {
                                ""
                            };
                            notes.push(format!(
                                "'mute {}': no grain starts on that beat{where_}, so nothing was removed (the window has beats 1 to {window}; a hit between beats stays)",
                                s.args.join(" ")
                            ));
                        }
                    }
                }
                (None, Some(_)) => {
                    if ranged.is_some_and(|r| ranged_selected_count(&list, r) == 0) {
                        note_ranged_transform_no_grains(script, s, notes);
                    } else {
                        notes.push(format!(
                            "'mute {}': mute needs a grid, euclid, poly or pat before it; the list is unchanged",
                            s.args.join(" ")
                        ));
                    }
                }
                _ => {}
            },
            "mirror" if s.args.is_empty() => {
                if let Some(range) = ranged {
                    if ranged_selected_count(&list, range) == 0 {
                        note_ranged_transform_no_grains(script, s, notes);
                    } else {
                        note_no_window_for_transform(notes, cycle, &list, s.number, "mirror");
                        mirror(&mut list, cycle, total_ms, Some(range));
                    }
                } else {
                    if list.is_empty() {
                        note_transform_before_placement(
                            notes,
                            placement_before,
                            s.number,
                            "mirror",
                        );
                    } else {
                        note_no_window_for_transform(notes, cycle, &list, s.number, "mirror");
                    }
                    mirror(&mut list, cycle, total_ms, None);
                }
            }
            "snap" if s.args.is_empty() => {
                if let Some(range) = ranged {
                    if ranged_selected_count(&list, range) == 0 {
                        note_ranged_transform_no_grains(script, s, notes);
                    } else {
                        note_no_window_for_transform(notes, cycle, &list, s.number, "snap");
                        snap(&mut list, cycle, Some(range));
                    }
                } else {
                    if list.is_empty() {
                        note_transform_before_placement(notes, placement_before, s.number, "snap");
                    } else {
                        note_no_window_for_transform(notes, cycle, &list, s.number, "snap");
                    }
                    snap(&mut list, cycle, None);
                }
            }
            "ss" | "speed" => {
                if let Some(r) = parse_ratio(&s.args) {
                    if let Some(range) = ranged {
                        if ranged_selected_count(&list, range) == 0 {
                            note_ranged_transform_no_grains(script, s, notes);
                        } else {
                            for e in list.iter_mut() {
                                if in_resolved_range(e.place_ms, range) {
                                    e.speed_milli = r;
                                }
                            }
                        }
                    } else {
                        if list.is_empty() {
                            let written = if s.args.is_empty() {
                                s.op.clone()
                            } else {
                                format!("{} {}", s.op, s.args.join(" "))
                            };
                            note_transform_before_placement(
                                notes,
                                placement_before,
                                s.number,
                                &written,
                            );
                        }
                        for e in list.iter_mut() {
                            e.speed_milli = r;
                        }
                    }
                }
            }
            "gain" => {
                if let Some(r) = parse_factor(&s.args) {
                    if let Some(range) = ranged {
                        if ranged_selected_count(&list, range) == 0 {
                            note_ranged_transform_no_grains(script, s, notes);
                        } else {
                            for e in list.iter_mut() {
                                if in_resolved_range(e.place_ms, range) {
                                    e.gain = r;
                                }
                            }
                        }
                    } else {
                        if list.is_empty() {
                            let written = if s.args.is_empty() {
                                "gain".to_string()
                            } else {
                                format!("gain {}", s.args.join(" "))
                            };
                            note_transform_before_placement(
                                notes,
                                placement_before,
                                s.number,
                                &written,
                            );
                        }
                        for e in list.iter_mut() {
                            e.gain = r;
                        }
                    }
                }
            }
            "stretch" => {
                if let Some(r) = parse_factor(&s.args) {
                    let next = mix.stretch * r;
                    if next.is_finite() && next > 0.0 {
                        mix.stretch = next;
                    } else {
                        // Each factor is finite and positive, but their product can overflow to
                        // inf (`stretch 1e308 | stretch 1e308` used to report "stretch inf" and
                        // pile every grain at 0) or underflow to 0.
                        let why = if next.is_finite() {
                            "underflows to 0"
                        } else {
                            "is not finite (too large)"
                        };
                        notes.push(format!(
                            "'stretch {}' (statement {}): combined with the stretch factors before it the factor {why}; the stretch is unchanged",
                            s.args.join(" "),
                            s.number
                        ));
                    }
                }
            }
            "band" => {
                if let Some(b) = parse_band(&s.args) {
                    if let Some(range) = ranged {
                        if ranged_selected_count(&list, range) == 0 {
                            note_ranged_transform_no_grains(script, s, notes);
                        } else {
                            for e in list.iter_mut() {
                                if in_resolved_range(e.place_ms, range) {
                                    e.band = Some(b);
                                }
                            }
                        }
                    } else {
                        mix.band = b;
                    }
                }
            }
            _ => {}
        }
    }
    for (position, _) in pending_slices.drain(..) {
        notes.push(position);
    }
    let last_dropped = script.last_dropped;
    let first_operator = script
        .statements
        .iter()
        .position(|t| OPERATORS.contains(&t.op.as_str()));
    let last_operator = script
        .statements
        .iter()
        .rposition(|t| OPERATORS.contains(&t.op.as_str()));
    for (i, v) in pending_seeds {
        let number = script.statements[i].number;
        let after = &script.statements[i + 1..];
        let dropped_after = last_dropped > number;
        // A later seed (at top level or inside a later mix, before any random draw in that
        // mix) replaces this seed before any operator uses it, so this seed changes nothing.
        // Stop scanning at that replacement: an operator after it cannot use this seed.
        let mut replaced_before_use = false;
        let mut operator_after = false;
        let mut unused_draw: Option<String> = None;
        for (off, t) in after.iter().enumerate() {
            let idx = i + 1 + off;
            let op = t.op.as_str();
            if op == "seed" {
                replaced_before_use = true;
                break;
            }
            if op == "mix" {
                match &mix_fates[idx] {
                    Some(SeedFate::ReplacedBeforeDraw) => {
                        replaced_before_use = true;
                        break;
                    }
                    Some(SeedFate::UsedBeforeSeed) => {
                        // The inner layer drew from this seed before any inner seed, so the seed was
                        // used even if the layer's final grains were later removed (empty result list);
                        // a later seed does not shadow that use.
                        operator_after = true;
                        break;
                    }
                    Some(SeedFate::Drawless(draw)) => {
                        // The mix's inner draw found no grains: name that draw, as for a draw at
                        // this level; the mix itself does not use the seed.
                        unused_draw.get_or_insert_with(|| draw.clone());
                        continue;
                    }
                    _ => {}
                }
            }
            let is_draw = match op {
                "pick" => t.args.first().map(String::as_str) == Some("random"),
                "backwards" => true,
                _ => false,
            };
            if is_draw && !drew[idx] {
                // The draw statement is present but its list was empty (or `pick random` had no
                // source length), so it took no draw from the seed stream.
                unused_draw.get_or_insert_with(|| {
                    if op == "pick" {
                        "pick random".to_string()
                    } else if t.args.is_empty() {
                        "backwards".to_string()
                    } else {
                        format!("backwards {}", t.args.join(" "))
                    }
                });
                continue;
            }
            if OPERATORS.contains(&op) && (!GRID_PLACEMENTS.contains(&op) || fruitful[idx]) {
                operator_after = true;
                break;
            }
        }
        if !operator_after {
            let placed_before = first_operator.is_some_and(|p| p < i);
            let answered = last_operator.is_some_and(|p| p > i);
            if replaced_before_use && answered {
                notes.push(format!(
                    "'seed {v}' (statement {}): a later seed replaces it before any operator uses it; remove one",
                    number
                ));
            } else if answered {
                if let Some(draw) = unused_draw {
                    notes.push(format!(
                        "'seed {v}' (statement {}): the later '{draw}' draws no grains (the list is empty or the source has no length), so no seed is used; place grains before it",
                        number
                    ));
                } else {
                    notes.push(format!(
                        "'seed {v}' (statement {}) changes nothing: no later operator uses the seed; put 'pick random' or 'backwards' after it",
                        number
                    ));
                }
            } else if placed_before {
                notes.push(format!(
                    "'seed {v}' (statement {}) comes after every operator, so it changes nothing; move it to the start of the script to change the take",
                    number
                ));
            } else if !dropped_after {
                // When every statement after the seed was dropped, their own notes explain why
                // nothing placed grains; telling the user to add a placing operator here blames a
                // seed they may not have typed (the bot prepends one, finding #2816).
                notes.push(format!(
                    "'seed {v}' (statement {}) changes nothing on its own: no operator follows it; add a placing operator after it, e.g. 'seed {v} | grid 1'",
                    number
                ));
            }
        }
    }
    if list.is_empty() && !clamped_notes.is_empty() {
        clamped_notes.sort_unstable();
        clamped_notes.dedup();
        for idx in clamped_notes.drain(..).rev() {
            if idx < notes.len() {
                notes.remove(idx);
            }
        }
    }
    list.sort_by_key(|e| e.place_ms);
    let fate = if drew_before_seed {
        SeedFate::UsedBeforeSeed
    } else if first_seed_seen {
        SeedFate::ReplacedBeforeDraw
    } else if let Some(draw) = drawless_draw {
        SeedFate::Drawless(draw)
    } else {
        SeedFate::NoDraw
    };
    (list, fate)
}

/// The note for a bare `grid` or `grid fill`: omitting the number keeps the `fill` modifier, so
/// `grid fill` is `grid 2 fill`, not `grid 2` (the bytes differ once `slice` is shorter than a beat).
fn bare_grid_note_text(fill: bool) -> String {
    if fill {
        "'grid fill' with no number is 'grid 2 fill' (a filled two-beat window); write 'grid 1 fill' for one window per beat"
            .to_string()
    } else {
        "'grid' with no number is 'grid 2' (two beats per window); write 'grid 1' for one grain per beat"
            .to_string()
    }
}

/// A later placement replaced the grid's list: rewrite its "window longer than the source" note
/// to say the grid had no effect (drop it when another `grid` replaces it, as grids replace each
/// other silently), and rewrite a bare `grid` default note to say the grid had no effect instead
/// of advising `grid 1`.
fn note_grid_replaced(
    notes: &mut Vec<String>,
    overflow: &mut Option<usize>,
    bare: &mut Option<usize>,
    bare_fill: bool,
    clamped: &mut [usize],
    pick_onset: &mut Vec<usize>,
    by: &str,
) {
    let mut bare_idx = bare.take();
    if let Some(idx) = overflow.take() {
        if notes.get(idx).is_some() {
            if by == "grid" {
                notes.remove(idx);
                shift_after(clamped, idx);
                shift_after(pick_onset, idx);
                if let Some(b) = bare_idx.as_mut() {
                    if *b > idx {
                        *b -= 1;
                    }
                }
            } else if let Some(note) = notes.get_mut(idx) {
                *note = note.replacen(
                    "; 1 grain",
                    &format!("; a later {by} replaces its list, so this grid has no effect"),
                    1,
                );
            }
        }
    }
    // The replaced list held the grains `pick onset` left alone; its no-onsets note is stale.
    pick_onset.sort_unstable();
    pick_onset.dedup();
    for idx in pick_onset.drain(..).rev() {
        if notes.get(idx).is_some() {
            notes.remove(idx);
            shift_after(clamped, idx);
            if let Some(b) = bare_idx.as_mut() {
                if *b > idx {
                    *b -= 1;
                }
            }
        }
    }
    if let Some(idx) = bare_idx {
        if let Some(note) = notes.get_mut(idx) {
            *note = if bare_fill {
                format!(
                    "'grid fill' with no number is 'grid 2 fill' (a filled two-beat window); a later {by} replaces its list, so this grid has no effect"
                )
            } else {
                format!(
                    "'grid' with no number is 'grid 2' (two beats per window); a later {by} replaces its list, so this grid has no effect"
                )
            };
        }
    }
}

/// Drop the "grains keep their own source times" notes from an earlier `pick onset` once a later
/// statement re-sources the grains (`pick random`) or a later `pick onset` supersedes it (only
/// the later statement's note is kept). Keeps clamped/overflow/bare note indices in step.
fn drop_pick_onset_notes(
    notes: &mut Vec<String>,
    pick_onset: &mut Vec<usize>,
    clamped: &mut [usize],
    overflow: &mut Option<usize>,
    bare: &mut Option<usize>,
) {
    pick_onset.sort_unstable();
    pick_onset.dedup();
    for idx in pick_onset.drain(..).rev() {
        if notes.get(idx).is_some() {
            notes.remove(idx);
            shift_after(clamped, idx);
            if let Some(o) = overflow.as_mut() {
                if *o > idx {
                    *o -= 1;
                }
            }
            if let Some(b) = bare.as_mut() {
                if *b > idx {
                    *b -= 1;
                }
            }
        }
    }
}

/// Lower every recorded note index above `removed` by one after `notes.remove(removed)`.
fn shift_after(indices: &mut [usize], removed: usize) {
    for idx in indices {
        if *idx > removed {
            *idx -= 1;
        }
    }
}

/// A valid grid that replaces a non-empty list placed by an earlier non-grid statement says so;
/// once the list is a grid, or already emptied (a zero-hit `euclid`, a `mute` that took every
/// grain), there is nothing to name and the grid stays silent.
fn note_grid_replaces_placement(
    notes: &mut Vec<String>,
    script: &Script,
    grid: &Stmt,
    list: &[Edit],
    placed: Option<usize>,
) {
    let Some(placed) = placed else { return };
    if list.is_empty() {
        return;
    }
    let at = if script.is_file {
        format!(
            "'{}' (statement {}, line {})",
            grid.written, grid.number, grid.line
        )
    } else {
        format!("'{}' (statement {})", grid.written, grid.number)
    };
    notes.push(format!(
        "{at}: your pattern was dropped: grid replaces the list placed by statement {placed}; put grid first"
    ));
}

/// A later placement that placed grains consumed the pending `slice` before it: emit the notes
/// that only apply then (a slice clamped to the source end), and drop the position note.
fn consume_slice_notes(
    pending: &mut Vec<(String, Option<String>)>,
    notes: &mut Vec<String>,
    clamped_notes: &mut Vec<usize>,
) {
    for (_, clamped) in pending.drain(..) {
        if let Some(note) = clamped {
            clamped_notes.push(notes.len());
            notes.push(note);
        }
    }
}

/// Whether the script (or a `mix` layer inside it) runs `pick onset`. The caller detects the
/// source's onsets only when this is true; checking only the outer statements left
/// `mix "pat tresillo | pick onset"` with an empty onset list, so its grains never moved.
pub fn needs_onsets(script: &Script) -> bool {
    script.statements.iter().any(|s| {
        (s.op == "pick" && s.args.first().map(String::as_str) == Some("onset"))
            || (s.op == "mix" && mix_script(&s.args).is_some_and(|inner| needs_onsets(&inner)))
    })
}

/// Whether the script (or a `mix` layer inside it) leaves a placement under a range (`@` or
/// `from`). Such a placement's hits depend on the source's measured beat (range snapping and
/// the grid/pattern window period both scale with it), so `gk --record`'s synthetic-beat
/// pre-check cannot prove it places nothing on the real take.
pub fn has_ranged_placement(script: &Script) -> bool {
    script.statements.iter().any(|s| {
        let placeable = match s.op.as_str() {
            "grid" | "pat" | "poly" => true,
            "euclid" => s
                .args
                .first()
                .and_then(|w| w.parse::<i64>().ok())
                .is_some_and(|k| k > 0),
            "mix" => mix_script(&s.args).is_some_and(|inner| can_place_with(&inner, false)),
            _ => false,
        };
        if !placeable {
            return false;
        }
        (matches!(s.op.as_str(), "grid" | "euclid" | "pat" | "poly" | "mix")
            && (s.range.is_some() || s.from.is_some()))
            || (s.op == "mix"
                && mix_script(&s.args).is_some_and(|inner| has_ranged_placement(&inner)))
    })
}

/// Whether a written range can still resolve on a track of `total_ms` for some positive beat.
/// Checks only the beat-independent refusals of [`resolve_range`] (bounds, order, empty, and for
/// beats the raw edge order; snapping is left to the real beat), so a false result proves the
/// statement is dropped on the take whatever its beat grid. Used by the `--record` pre-check with
/// the requested take length instead of the synthetic beat/total.
fn range_may_resolve(spec: &RangeSpec, total_ms: f64) -> bool {
    if !total_ms.is_finite() || total_ms <= 0.0 {
        return false;
    }
    if !spec.start.value.is_finite() || !spec.end.value.is_finite() {
        return false;
    }
    if spec.start.value < 0.0 || spec.end.value < 0.0 || spec.start.value >= spec.end.value {
        return false;
    }
    match spec.start.unit {
        RangeUnit::Percent => spec.end.value <= 100.0,
        RangeUnit::Seconds => {
            let raw_b = spec.end.value * 1000.0;
            raw_b.is_finite() && raw_b <= total_ms + total_ms.abs() * 1e-9
        }
        // Snapped edges depend on the beat; the raw order above is the only beat-independent
        // refusal, so a beats range may still resolve.
        RangeUnit::Beats => true,
    }
}

/// Whether any placeable statement in the script or a `mix` layer carries a range that may
/// resolve on a track of `total_ms` (see [`range_may_resolve`]). A ranged placement whose range
/// is already outside the requested take for every beat cannot place there, so `--record` can
/// refuse before opening the mic instead of waiting for the measured beat grid.
pub fn ranged_placement_may_resolve(script: &Script, total_ms: f64) -> bool {
    script.statements.iter().any(|s| {
        let placeable = match s.op.as_str() {
            "grid" | "pat" | "poly" => true,
            "euclid" => s
                .args
                .first()
                .and_then(|w| w.parse::<i64>().ok())
                .is_some_and(|k| k > 0),
            "mix" => mix_script(&s.args).is_some_and(|inner| can_place_with(&inner, false)),
            _ => false,
        };
        if !placeable {
            return false;
        }
        let own_ranges_ok = s
            .range
            .as_ref()
            .is_none_or(|r| range_may_resolve(r, total_ms))
            && s.from
                .as_ref()
                .is_none_or(|r| range_may_resolve(r, total_ms));
        if s.op == "mix" {
            let Some(inner) = mix_script(&s.args) else {
                return false;
            };
            if !own_ranges_ok {
                return false;
            }
            if has_ranged_placement(&inner) {
                return ranged_placement_may_resolve(&inner, total_ms);
            }
            return s.range.is_some() || s.from.is_some();
        }
        let has_own_range_clause = matches!(s.op.as_str(), "grid" | "euclid" | "pat" | "poly")
            && (s.range.is_some() || s.from.is_some());
        has_own_range_clause && own_ranges_ok
    })
}

/// Whether any surviving statement in the script or a `mix` layer carries a range clause.
/// Range resolution needs the real track length and beat grid, so note-only evaluation on a
/// synthetic source must not report those ranges as valid or outside.
pub fn has_any_range(script: &Script) -> bool {
    script.statements.iter().any(|s| {
        s.range.is_some()
            || s.from.is_some()
            || (s.op == "mix" && mix_script(&s.args).is_some_and(|inner| has_any_range(&inner)))
    })
}

/// The quoted script of `mix "SCRIPT"`, parsed. A script that itself contains `mix` gives `None`
/// (no nesting), as does anything not quoted: the statement is dropped.
fn mix_script(args: &[String]) -> Option<Script> {
    let [word] = args else { return None };
    if !quoted_closed(word) {
        return None;
    }
    let inner = word.strip_prefix('"')?.strip_suffix('"')?;
    let sub = parse(&display_text(inner));
    if sub.statements.iter().any(|s| s.op == "mix") {
        return None;
    }
    Some(sub)
}

/// The longest cycle (in beats) any surviving `pat` sets, including a `pat` inside a `mix` layer;
/// 0.0 when no `pat` resolves. `gk --record`'s pre-check uses it to pick a synthetic source long
/// enough to see a sparse pattern's first hit (`pat ....x cyc 30` places its hit at 24 beats).
pub fn max_pat_cycle_beats(script: &Script) -> f64 {
    let mut max = 0.0_f64;
    for s in &script.statements {
        match s.op.as_str() {
            "pat" => {
                if let Some((spec, cyc, rot, acc)) = pat_args(&s.args) {
                    if let Ok((_, cycle_beats, _)) =
                        crate::pattern::resolve_pattern(spec, cyc, rot, acc.as_deref())
                    {
                        if cycle_beats.is_finite() && cycle_beats > max {
                            max = cycle_beats;
                        }
                    }
                }
            }
            "mix" => {
                if let Some(sub) = mix_script(&s.args) {
                    max = max.max(max_pat_cycle_beats(&sub));
                }
            }
            _ => {}
        }
    }
    max
}

/// Whether a surviving statement can place grains without knowing the source: a placement, a
/// `euclid` with hits > 0 (`euclid 0 N` is a deterministic rest), or a `mix` whose inner script
/// can place (an empty or dropped layer adds none). A `slice` fills an implicit two-beat grid
/// only when no placement statement survives anywhere in the script (`euclid 0 8 | slice 200`,
/// `mix "" | slice 200` call `slice` after a placement so it changes no grains), matching the
/// evaluator's `implicit_fill`. Used by `gk --record` before opening the mic; a placement that
/// may still place nothing at a particular source (`pat` hits past the end, `grid` with no beat)
/// is accepted here and reported after the take.
pub fn can_place(script: &Script) -> bool {
    can_place_with(script, true)
}

/// `can_place` with whether a slice-only script fills the implicit two-beat grid. Inside a `mix`
/// quote it does not: a mix adds the quoted script's placements, and slice is not a placement, so
/// `mix "slice 200"` places nothing (oracle answer (b), 2026-12-22).
fn can_place_with(script: &Script, allow_slice_fill: bool) -> bool {
    let has_placement = script
        .statements
        .iter()
        .any(|s| matches!(s.op.as_str(), "grid" | "euclid" | "pat" | "poly" | "mix"));
    if !has_placement {
        return allow_slice_fill && script.statements.iter().any(|s| s.op == "slice");
    }
    script.statements.iter().any(|s| match s.op.as_str() {
        "grid" | "pat" | "poly" => true,
        "euclid" => s
            .args
            .first()
            .and_then(|w| w.parse::<i64>().ok())
            .is_some_and(|k| k > 0),
        "mix" => mix_script(&s.args).is_some_and(|sub| can_place_with(&sub, false)),
        _ => false,
    })
}

/// What a `mix` layer does to the enclosing seed before its own randomness.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SeedFate {
    /// No `seed` and no random draw: the layer never looks at the seed.
    NoDraw,
    /// A random draw found no grains (empty list or no whole ms): the layer names this draw in
    /// the enclosing seed's note and does not use the seed.
    Drawless(String),
    /// A draw (`pick random`, `backwards`) happens before any inner `seed`: the enclosing seed
    /// changes the layer.
    UsedBeforeSeed,
    /// An inner `seed` replaces the enclosing seed before any draw: the enclosing seed changes
    /// nothing in this layer.
    ReplacedBeforeDraw,
}

/// splitmix64 (public domain constants): one stream per script, started by `seed` (default 0) and drawn
/// in statement order, so the same script, source and seed give the same bytes. No dependency.
fn lcm(a: i64, b: i64) -> Option<i64> {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    (a / gcd(a, b)).checked_mul(b)
}

fn next_u64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `pick random`: each grain's source time is a whole-ms position drawn uniformly from the source
/// (`0..total_ms`), one draw per grain in list order. A source with no length draws nothing.
/// With a range, only grains starting in `[A, B)` draw, in list order, from the pool `[A, B)`
/// (or `[C, D)` when the statement has a `from C..D` material window).
fn pick_random(
    list: &mut [Edit],
    rng: &mut u64,
    total_ms: f64,
    range: Option<ResolvedRange>,
    from: Option<ResolvedRange>,
) {
    let total = total_ms.floor() as u64;
    if range.is_none() && total == 0 {
        return;
    }
    for e in list.iter_mut() {
        let (start, positions) = match range {
            Some(r) => {
                if !in_resolved_range(e.place_ms, r) {
                    continue;
                }
                let pool = from.unwrap_or(r);
                let window = (pool.end_ms - pool.start_ms) as u64;
                let positions = if e.fill_ms.is_some() {
                    window.saturating_sub(e.len_ms as u64) + 1
                } else {
                    window
                };
                (pool.start_ms, positions.max(1))
            }
            None => {
                let positions = if e.fill_ms.is_some() {
                    total.saturating_sub(e.len_ms as u64) + 1
                } else {
                    total
                };
                (0, positions)
            }
        };
        if positions == 0 {
            continue;
        }
        e.source_ms = Some(start + (next_u64(rng) % positions) as i64);
    }
}

/// One probability argument in 0..=1; anything else is `None` (the list is kept).
/// A positive factor as written (`stretch`): the whole-mix factor is exact, not rounded to
/// thousandths, so a tiny factor reaches the renderer's too-small refusal instead of looking
/// malformed here. `None` for a malformed, non-positive or non-finite word.
fn parse_factor(args: &[String]) -> Option<f64> {
    let [word] = args else { return None };
    let r: f64 = word.parse().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

/// The one-word ratio of `ss R` in thousandths (`0.9` gives 900). Returns `None` for a malformed,
/// non-positive or non-finite ratio, or one that rounds to 0 thousandths, so the list is left alone.
fn parse_ratio(args: &[String]) -> Option<i64> {
    let milli = (parse_factor(args)? * 1000.0).round() as i64;
    (milli > 0).then_some(milli)
}

fn parse_probability(args: &[String]) -> Option<f64> {
    let [word] = args else { return None };
    let p: f64 = word.parse().ok()?;
    (p.is_finite() && (0.0..=1.0).contains(&p)).then_some(p)
}

/// `backwards P`: each grain plays backwards with probability P. One draw per grain in list order
/// from the script's stream, taken whatever P is, so later random statements do not shift.
/// With a range, only grains starting in `[A, B)` draw and change.
fn backwards(list: &mut [Edit], rng: &mut u64, p: f64, range: Option<ResolvedRange>) {
    for e in list.iter_mut() {
        if let Some(r) = range {
            if !in_resolved_range(e.place_ms, r) {
                continue;
            }
        }
        let u = (next_u64(rng) >> 11) as f64 / (1u64 << 53) as f64;
        e.reversed = u < p;
    }
}

/// `pick onset`: each grain's source time becomes the first onset at or after its own source time
/// (identity source: its slot time). A grain with no onset after it keeps its source time.
/// `snap`: each grain is stretched (pitch kept, so `speed` only) to land exactly in its slot: speed is
/// the grain's length over the list's slot length. No cycle (nothing placed yet) leaves the list alone.
fn snap(list: &mut [Edit], cycle: Option<Cycle>, range: Option<ResolvedRange>) {
    let Some(c) = cycle else { return };
    if c.slot_ms <= 0.0 {
        return;
    }
    for e in list.iter_mut() {
        if let Some(r) = range {
            if !in_resolved_range(e.place_ms, r) {
                continue;
            }
        }
        e.speed_milli = ((e.len_ms as f64) * 1000.0 / c.slot_ms).round().max(1.0) as i64;
    }
}

fn pick_onset(
    list: &mut [Edit],
    onsets: &[i64],
    total_ms: f64,
    range: Option<ResolvedRange>,
    from: Option<ResolvedRange>,
) -> bool {
    let mut used = false;
    for e in list.iter_mut() {
        if let Some(r) = range {
            if !in_resolved_range(e.place_ms, r) {
                continue;
            }
        }
        let at = e.source_ms.unwrap_or(e.place_ms);
        let candidate = match range {
            Some(r) => {
                let window = from.unwrap_or(r);
                let from_ms = at.max(window.start_ms);
                let i = onsets.partition_point(|&o| o < from_ms);
                onsets.get(i).copied().filter(|&o| {
                    o < window.end_ms
                        && (e.fill_ms.is_none() || o.saturating_add(e.len_ms) <= window.end_ms)
                })
            }
            None => {
                let i = onsets.partition_point(|&o| o < at);
                let last = (total_ms.floor() as i64 - e.len_ms).max(0);
                onsets
                    .get(i)
                    .copied()
                    .filter(|&o| e.fill_ms.is_none() || o <= last)
            }
        };
        if let Some(o) = candidate {
            e.source_ms = Some(o);
            used = true;
        } else {
            e.source_ms = Some(at);
        }
    }
    used
}

/// The repeating cycle a list was written in, and its step (the slot one hit occupies). `mirror`
/// reflects the hits inside each cycle; the list keeps this, not each grain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cycle {
    pub cycle_ms: f64,
    pub slot_ms: f64,
    /// Cycle length in beats when it is a beat grid (`grid`, `euclid`, `poly`, `pat`, an
    /// unextended `fill`): slot times then stay in the beat domain so a slot on a whole beat is
    /// `k * beat_ms`. `None` for a filled window that grew to an arbitrary grain length.
    pub cycle_beats: Option<f64>,
    pub beat_ms: f64,
}

/// Time (ms) of slot `index` of cycle `c` with `n` slots, canonically in beats when the cycle
/// came from a beat grid.
fn cycle_slot_ms(c: Cycle, n: i64, index: f64) -> f64 {
    match c.cycle_beats {
        Some(beats) => crate::quantize::slot_time_beats_ms(c.beat_ms, beats, n as f64, index),
        None => crate::quantize::slot_time_ms(c.cycle_ms, n as f64, index),
    }
}

/// `mute K,K ...`: 1-based beat positions, each a whole number of beats from 1 up to the window's
/// length in beats. Spaces around commas are ignored (`mute 1, 2` is `mute 1,2`); a leading,
/// trailing or doubled comma is malformed, not skipped. Any other word leaves the list alone
/// (`None`).
fn mute_beats(args: &[String]) -> Option<Vec<i64>> {
    if args.is_empty() {
        return None;
    }
    let joined = args.join(" ");
    let mut out = Vec::new();
    for segment in joined.split(',').map(str::trim) {
        if segment.is_empty() {
            return None;
        }
        for part in segment.split_whitespace() {
            let k: i64 = part.parse().ok().filter(|&k| k >= 1)?;
            out.push(k);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `mute`: drop the grains that start on a listed beat of each window (the window is the cycle, the
/// beats are `beat_ms` apart from its start). Grains on other beats stay; no random draws.
fn mute(
    list: &mut Vec<Edit>,
    cycle: Cycle,
    beat_ms: f64,
    beats: &[i64],
    range: Option<ResolvedRange>,
) {
    if !(cycle.cycle_ms.is_finite() && cycle.cycle_ms > 0.0 && cycle.slot_ms > 0.0) {
        return;
    }
    // Work in the slot domain the placements used (`i * slot_ms`), as `mirror` does: rebuilding
    // a beat time as `k * cycle_ms + offset` rounds differently at a .5-ms tie. On a 604.3 ms
    // beat with a 2-beat cycle, cycle 7's beat-2 hit is slot 60: `60 * 151.075 = 9064.5 -> 9065`,
    // while `7 * 1208.6 + 604.3 = 9064.499999999998 -> 9064`, so `mute 2` kept that grain.
    let n = (cycle.cycle_ms / cycle.slot_ms).round();
    if !n.is_finite() || n < 1.0 {
        return;
    }
    let n = n as i64;
    let period = cycle.cycle_ms;
    if !(period.is_finite() && period > 0.0) {
        return;
    }
    let first_ms = |k: i64| cycle_slot_ms(cycle, n, k.saturating_mul(n) as f64).round() as i64;
    // A beat offset in slot units. When the beat sits on a slot, the placement's slot index is an
    // exact integer; use that so the product is the same single multiplication the placement made.
    let beat_slots: Vec<f64> = beats
        .iter()
        .map(|&k| (k - 1) as f64 * beat_ms / cycle.slot_ms)
        .filter(|&j| j >= 0.0 && j < n as f64)
        .map(|j| {
            let r = j.round();
            if (j - r).abs() <= 1e-9 * j.abs().max(1.0) {
                r
            } else {
                j
            }
        })
        .collect();
    list.retain(|e| {
        let place = e.place_ms;
        if let Some(r) = range {
            if !in_resolved_range(place, r) {
                return true;
            }
        }
        let mut k = ((place as f64 + 0.5) / period).floor().max(0.0) as i64;
        while k > 0 && first_ms(k) > place {
            k -= 1;
        }
        while first_ms(k + 1) <= place {
            k += 1;
        }
        !beat_slots.iter().any(|&j| {
            let t = cycle_slot_ms(cycle, n, k.saturating_mul(n) as f64 + j);
            t.round() as i64 == place
        })
    });
}

/// `mirror`: reverse the order of the hits inside each cycle. A hit in slot `o` of its cycle moves
/// to slot `cycle - slot - o`, so `x..x..x.` (hits 0, 3, 6 of 8) becomes `.x..x..x`. Grain
/// directions and source times are kept: only where the hits land changes. No cycle (no grid,
/// euclid, poly or pat yet) leaves the list alone.
///
/// A reflection that lands at or past `total_ms` is dropped, the same rule placements use (only
/// hits starting before the source's end are placed). Without it a partial last cycle reflected
/// hits past the source's end (`pat tresillo | mirror` on 12 s at a 510 ms beat moved a hit to
/// 12113 ms and extended the render). A filled grain whose reflection moves its end past the
/// source end has its fill clipped there for the same reason.
fn mirror(list: &mut Vec<Edit>, cycle: Option<Cycle>, total_ms: f64, range: Option<ResolvedRange>) {
    let Some(c) = cycle else { return };
    if !(c.cycle_ms.is_finite() && c.cycle_ms > 0.0 && c.slot_ms > 0.0) {
        return;
    }
    let cap_end = total_ms.round() as i64;
    // The cycle is `n` slots; recover `n` so the rounded cycle boundaries and the last slot
    // match the slot times the placements actually used (`i * slot_ms`, i = 0, 1, ...).
    let n = (c.cycle_ms / c.slot_ms).round();
    if !n.is_finite() || n < 1.0 {
        return;
    }
    let n = n as i64;
    let period = c.cycle_ms;
    if n == 0 || !(period.is_finite() && period > 0.0) {
        return;
    }
    let first_ms = |k: i64| cycle_slot_ms(c, n, k.saturating_mul(n) as f64).round() as i64;
    let mut kept = Vec::with_capacity(list.len());
    for mut e in list.drain(..) {
        let place_in = e.place_ms;
        if let Some(r) = range {
            if !in_resolved_range(place_in, r) {
                // A ranged mirror reflects only grains starting in the range; the rest stay
                // exactly where they are (a reflected grain may still land outside the range).
                kept.push(e);
                continue;
            }
        }
        let t = place_in as f64;
        // The cycle interval in whole ms is [round(k*n*slot), round((k+1)*n*slot)): the rounded
        // boundaries the placements use. A fractional cycle (e.g. 131.535 ms) rounded each slot
        // differently, so recovering the cycle from `place_ms / cycle` and reflecting a rounded
        // offset drifted by a millisecond on the second mirror (and on a .5-ms boundary sent a
        // cycle-start hit into the previous cycle). Work in the integer slot-offset domain:
        // reflect `u` to `U - u` modulo the cycle width, where `U` is the rounded offset of the
        // cycle's last slot. That is an exact involution for any fractional cycle.
        let mut k = ((t + 0.5) / period).floor().max(0.0) as i64;
        let mut br = first_ms(k);
        let mut er = first_ms(k + 1);
        while k > 0 && br > place_in {
            k -= 1;
            br = first_ms(k);
            er = first_ms(k + 1);
        }
        while er <= place_in {
            k += 1;
            br = first_ms(k);
            er = first_ms(k + 1);
        }
        let width = er - br;
        if width <= 0 {
            // Sub-millisecond cycles can have both rounded boundaries on the same ms; leave
            // the grain alone instead of wrapping by a zero width.
            kept.push(e);
            continue;
        }
        let slot_boundary =
            |r: i64| cycle_slot_ms(c, n, k.saturating_mul(n) as f64 + r as f64).round() as i64;
        if e.fill_ms.is_some() && c.slot_ms >= 1.0 {
            // A filled grain is the slot itself, not a point: reflect the slot index so every
            // rounded slot boundary stays covered. A point reflection `last - offset` lands off
            // the grid when adjacent rounded widths differ (at a 510 ms beat, 16 slots per beat:
            // 478 - 383 = 95 where the slot starts at 96), which left 1 ms gaps and overlaps.
            let approx = ((place_in - br) as f64 / c.slot_ms).round() as i64;
            let r = [approx, approx - 1, approx + 1]
                .into_iter()
                .find(|&r| (0..n).contains(&r) && slot_boundary(r) == place_in);
            if let Some(r) = r {
                let target = n - 1 - r;
                let reflected = cycle_slot_ms(c, n, k.saturating_mul(n) as f64 + target as f64);
                if reflected >= total_ms {
                    continue;
                }
                let place = slot_boundary(target);
                let span = slot_boundary(target + 1).saturating_sub(place);
                if place >= cap_end || span <= 0 {
                    continue;
                }
                e.place_ms = place;
                e.fill_ms = Some(span.min(cap_end - place));
                kept.push(e);
                continue;
            }
        }
        let last = cycle_slot_ms(c, n, ((k + 1).saturating_mul(n) - 1) as f64).round() as i64;
        let last_offset = last - br;
        let raw = last_offset - (place_in - br);
        let wraps = raw.div_euclid(width);
        let y_off = raw.rem_euclid(width);
        let place = br + y_off;
        // A `mix` layer can add grains whose own cycle differs from the list's cycle (the last
        // placement's), so a grain's offset can pass the cycle's last slot. Wrapping it modulo
        // the cycle reflects it within the cycle instead of before 0 ms or past the end.
        //
        // The unrounded reflection for the source-end rule: a reflection at or past the source
        // end is dropped (placements only place hits before the end).
        let base_unrounded = cycle_slot_ms(c, n, k.saturating_mul(n) as f64);
        let last_unrounded = cycle_slot_ms(c, n, ((k + 1).saturating_mul(n) - 1) as f64);
        let reflected = base_unrounded + last_unrounded - t - wraps as f64 * period;
        if reflected >= total_ms {
            continue;
        }
        if let Some(span) = e.fill_ms {
            let clipped = cap_end.saturating_sub(place);
            if clipped <= 0 {
                continue;
            }
            if place.saturating_add(span) > cap_end {
                e.fill_ms = Some(clipped.min(span));
            }
        }
        e.place_ms = place;
        kept.push(e);
    }
    *list = kept;
    list.sort_by_key(|e| e.place_ms);
}

/// The statements that make grains (or re-make the list): a `slice` after one of them only
/// reaches the placements written after it. `mix` adds its layer's placements, so a slice after
/// a mix with no placement before it changes no grains.
const GRID_PLACEMENTS: &[&str] = &["grid", "euclid", "pat", "poly", "mix"];

/// The operators of language v1 (docs/language.md, "Operators").
pub const OPERATORS: &[&str] = &[
    "grid",
    "slice",
    "pick",
    "euclid",
    "pat",
    "poly",
    "mute",
    "backwards",
    "mirror",
    "mix",
    "band",
    "gain",
    "ss",
    "speed",
    "snap",
    "stretch",
];

/// Settings are statements too (docs/language.md: `seed` is a setting, not an operator).
pub const SETTINGS: &[&str] = &["seed"];

/// One edge of a written range: a number and its unit (`%` or bare = percent of the source,
/// `s` = seconds, `b` = beats of the script's beat grid).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeUnit {
    Percent,
    Seconds,
    Beats,
}

/// A parsed range edge, keeping its written text for notes (`25s`, `50`).
#[derive(Debug, Clone, PartialEq)]
pub struct RangeEdge {
    pub value: f64,
    pub unit: RangeUnit,
    pub written: String,
}

/// A written range `A..B`, syntax-checked at parse; numeric bounds against the track are checked
/// by [`resolve_range`] when the range is evaluated.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeSpec {
    pub start: RangeEdge,
    pub end: RangeEdge,
    pub written: String,
}

/// A range snapped to the track's beat grid, whole milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedRange {
    pub start_ms: i64,
    pub end_ms: i64,
}

/// One statement: the operator name and its raw argument words (quotes kept for `mix`).
#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    /// 1-based position in the script as written, counting dropped statements too. Notes that
    /// name a statement must use this, not the surviving-statement index: `bogus 3 | grid 1 |
    /// seed 7` writes seed 7 as statement 3.
    pub number: usize,
    pub line: usize,
    pub op: String,
    pub args: Vec<String>,
    /// The statement text as written (trimmed), so an evaluation-time note can quote it the
    /// same way the parser does.
    pub written: String,
    /// The written `@ A..B` range, if any.
    pub range: Option<RangeSpec>,
    /// The written `from C..D` material window, if any (requires `range`).
    pub from: Option<RangeSpec>,
}

/// Result of parsing: the statements that will run, and one note per dropped statement.
#[derive(Debug, Default, PartialEq)]
pub struct Script {
    pub statements: Vec<Stmt>,
    pub notes: Vec<String>,
    /// Whether the script spans more than one line, so notes name the line too.
    pub is_file: bool,
    /// How many statements were dropped at parse.
    pub dropped_count: usize,
    /// Highest statement number dropped at parse (0 when none), so a seed note can tell that a
    /// statement followed it and was dropped instead of saying no operator follows it. A
    /// `Vec<usize>` here cost 64 MB on a 16 MiB script of junk statements.
    pub last_dropped: usize,
    /// A dropped `slice` statement glued a known operator onto a valid slice (`slice /2 grid 2`);
    /// the refusal must not ask for a placement after the note already named the separator.
    pub glued_placement: bool,
    /// Written text of the last dropped placement statement (`grid`, `euclid`, `pat`, `poly`,
    /// `mix`): when no placement survives, the refusal names the dropped statement instead of
    /// asking the user to add a placement they already wrote.
    pub last_dropped_placement: Option<String>,
    /// The script (including the statements of any quoted `mix` script) had a valid statement
    /// past [`MAX_SCRIPT_STATEMENTS`]; parsing stopped there and the whole script must be refused
    /// (see [`Script::statement_limit_refusal`]) instead of running a silently truncated script.
    pub too_many_statements: bool,
}

impl Script {
    fn record_dropped(&mut self, number: usize) {
        self.dropped_count += 1;
        self.last_dropped = self.last_dropped.max(number);
    }

    fn record_dropped_placement(&mut self, op: &str, written: &str) {
        if matches!(op, "grid" | "euclid" | "pat" | "poly" | "mix") {
            self.last_dropped_placement = Some(display_text(written));
        }
    }

    /// The refusal for a script with more than [`MAX_SCRIPT_STATEMENTS`] kept statements
    /// (counting `mix` inner statements), with the parse notes first, or `None` within the limit.
    pub fn statement_limit_refusal(&self) -> Option<String> {
        if !self.too_many_statements {
            return None;
        }
        let mut full = String::new();
        for note in &self.notes {
            full.push_str(&format!("note: {note}\n"));
        }
        full.push_str(&format!(
            "the script has more than {MAX_SCRIPT_STATEMENTS} statements; split it or use fewer statements; nothing written"
        ));
        Some(full)
    }
}

/// Scripts may arrive with Windows (CRLF) or classic-Mac (CR) line endings. `str::lines` only
/// splits on LF, so a CR-only script was one statement and an end-of-line comment swallowed the
/// rest of the file; normalize both to LF before splitting. Borrows unchanged scripts.
fn normalize_newlines(src: &str) -> std::borrow::Cow<'_, str> {
    if !src.contains('\r') {
        return std::borrow::Cow::Borrowed(src);
    }
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Split a script into `(line_number, statement_text)` pairs, honouring comments and quotes.
///
/// `|` and newlines (LF, CRLF or a lone CR) separate statements. `;` does not: it stays in the
/// statement text, and [`parse`] drops that statement with a note saying so (novice PROGRAM:
/// `grid 2; pat tresillo` used to blame `grid 2`, which is valid).
pub fn split_statements(src: &str) -> Vec<(usize, String)> {
    let src = normalize_newlines(src);
    statements_lf(&src)
        .map(|(line, text)| (line, text.to_string()))
        .collect()
}

/// Whether `src` has at least one non-blank statement, without splitting the whole script.
pub fn has_statements(src: &str) -> bool {
    let src = normalize_newlines(src);
    statements_lf(&src).next().is_some()
}

/// Stream `(line_number, statement_text)` pairs without building a `Vec` of statements.
///
/// `src` must have LF-only newlines (call [`normalize_newlines`] first). A script of millions of
/// junk statements used to materialize a `String` per statement before parsing (a 16 MiB
/// single-line script took ~380 MB); borrowing slices of the input keeps memory bounded by the
/// input plus the kept statements.
fn statements_lf(src: &str) -> Statements<'_> {
    let line_end = src.find('\n').unwrap_or(src.len());
    Statements {
        src,
        line_no: 1,
        line_end,
        pos: 0,
        stmt_start: 0,
        stmt_end: line_end,
        in_quotes: false,
        done: src.is_empty(),
    }
}

struct Statements<'a> {
    src: &'a str,
    line_no: usize,
    /// Byte offset just past the current line (at its `\n` or at the end of `src`).
    line_end: usize,
    /// Scan position within the current line.
    pos: usize,
    /// Start of the statement being scanned.
    stmt_start: usize,
    /// End of the statement being scanned (before a `#` comment or the line end).
    stmt_end: usize,
    in_quotes: bool,
    done: bool,
}

impl<'a> Statements<'a> {
    /// Move to the next line; returns false when the input is exhausted.
    fn advance_line(&mut self) -> bool {
        if self.line_end >= self.src.len() {
            self.done = true;
            return false;
        }
        self.line_no += 1;
        self.pos = self.line_end + 1;
        self.stmt_start = self.pos;
        self.line_end = self.src[self.pos..]
            .find('\n')
            .map(|i| self.pos + i)
            .unwrap_or(self.src.len());
        self.stmt_end = self.line_end;
        self.in_quotes = false;
        true
    }
}

impl<'a> Iterator for Statements<'a> {
    type Item = (usize, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.done {
                return None;
            }
            if self.pos >= self.line_end {
                let line_no = self.line_no;
                let stmt = &self.src[self.stmt_start..self.stmt_end];
                self.advance_line();
                if !stmt.trim().is_empty() {
                    return Some((line_no, stmt));
                }
                continue;
            }
            let ch = self.src[self.pos..].chars().next().unwrap();
            // Inside quotes, `\"` and `\\` are an escaped character, not the closing quote:
            // `mix "a | mix \"b | c\""` must stay one quoted script (novice PROGRAM #2630).
            if self.in_quotes && ch == '\\' {
                self.pos += ch.len_utf8();
                if self.pos < self.line_end {
                    let next = self.src[self.pos..].chars().next().unwrap();
                    self.pos += next.len_utf8();
                }
                continue;
            }
            match ch {
                '#' if !self.in_quotes => {
                    self.stmt_end = self.pos;
                    self.pos = self.line_end;
                }
                '"' => {
                    self.in_quotes = !self.in_quotes;
                    self.pos += 1;
                }
                '|' if !self.in_quotes => {
                    let line_no = self.line_no;
                    let stmt = &self.src[self.stmt_start..self.pos];
                    self.pos += 1;
                    self.stmt_start = self.pos;
                    self.stmt_end = self.line_end;
                    if !stmt.trim().is_empty() {
                        return Some((line_no, stmt));
                    }
                }
                _ => self.pos += ch.len_utf8(),
            }
        }
    }
}

/// Whether `stmt` holds a `;` outside quotes: a separator some other language taught, but here
/// it is just part of the statement, so the statement is dropped with a note instead of being
/// blamed on its first operator.
fn unquoted_semicolon(stmt: &str) -> bool {
    let mut in_quotes = false;
    let mut chars = stmt.chars();
    while let Some(ch) = chars.next() {
        // `\"` and `\\` inside quotes are escaped, as in `split_statements` and `words`;
        // toggling on the escaped quote would miss a `;` after the real closing quote.
        if in_quotes && ch == '\\' {
            chars.next();
            continue;
        }
        match ch {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => return true,
            _ => {}
        }
    }
    false
}

/// Split one statement into words; a double-quoted run is one word (quotes kept).
pub fn words(stmt: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = stmt.chars();
    while let Some(ch) = chars.next() {
        if in_quotes && ch == '\\' {
            cur.push(ch);
            if let Some(next) = chars.next() {
                cur.push(next);
            }
            continue;
        }
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// The statement as the writer typed it, for notes: `\"` inside a quoted mix script is
/// quoting syntax, not two characters, so print `"` (novice PROGRAM #2630: the note showed
/// `mix \"pat bembe\"`, which is not what was typed).
fn display_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(n @ ('"' | '\\')) => out.push(n),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The first `mix` statement inside a `mix "SCRIPT"` argument, as `(inner statement number,
/// text as written)`: the nested-mix note names that inner statement, not the outer mix
/// (novice PROGRAM #2630). `None` when the argument is not one quoted script or holds no mix.
fn nested_inner_mix(args: &[String]) -> Option<(usize, String)> {
    let [word] = args else { return None };
    if !quoted_closed(word) {
        return None;
    }
    let inner = display_text(word.strip_prefix('"')?.strip_suffix('"')?);
    split_statements(&inner)
        .iter()
        .enumerate()
        .find(|(_, (_, text))| words(text).first().is_some_and(|w| w == "mix"))
        .map(|(i, (_, text))| (i + 1, display_text(text.trim())))
}

/// Most notes kept for one script before the rest are counted into one summary note. A script of
/// many bad statements would otherwise print a note for each (a 1 MiB junk script made 32 MB of
/// stderr and 170 MB of memory); the limit is far above any ordinary script's few notes.
pub const MAX_SCRIPT_NOTES: usize = 100;

/// Longest text kept for one note, in bytes. A note quotes the statement (or the bad argument)
/// that caused it; a 16 MiB script or a 1 MiB bad statement used to print that whole text back
/// (a 1 MiB `grid aaa...` printed a 2 MB stderr line). The cap keeps the start (the operator and
/// statement) and the end (the diagnosis) instead of the middle, and reports how many bytes were
/// left out. Larger than the multi-line `pat list` table (~4.5 KB), so that note is untouched.
pub const MAX_NOTE_BYTES: usize = 8192;

/// The room left at the end of a capped note for the omission marker (`… [N bytes omitted] …`).
const NOTE_MARKER_ROOM: usize = 80;

/// Bound one note's text to [`MAX_NOTE_BYTES`], keeping its start and end and naming how many
/// bytes were omitted between them. Cuts land on UTF-8 char boundaries, and a capped note is
/// short enough that capping it again returns it unchanged.
pub fn cap_note(note: String) -> String {
    if note.len() <= MAX_NOTE_BYTES {
        return note;
    }
    let budget = MAX_NOTE_BYTES - NOTE_MARKER_ROOM;
    let half = budget / 2;
    // Longest prefix of at most `half` bytes that ends on a char boundary.
    let head_end = note
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .take_while(|&end| end <= half)
        .last()
        .unwrap_or(0);
    // Longest suffix of at most `budget - head_end` bytes that starts on a char boundary.
    let mut tail_start = note.len().saturating_sub(budget - head_end);
    while tail_start < note.len() && !note.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    let omitted = tail_start.saturating_sub(head_end);
    format!(
        "{}… [{omitted} bytes omitted] …{}",
        &note[..head_end],
        &note[tail_start..]
    )
}

/// The single summary line that stands in for notes past [`MAX_SCRIPT_NOTES`].
pub fn note_summary(suppressed: usize) -> String {
    format!(
        "{suppressed} more note(s) not shown: the script has more than {MAX_SCRIPT_NOTES} notes; fix the first ones or split the script"
    )
}

/// How many notes a line from [`note_summary`] says were suppressed, `None` for any other note.
/// A summary keeps its count when a `mix` layer prefixes it (`statement 2's inner mix: …`), so a
/// combined list counts those suppressed notes instead of treating the summary as one note.
fn summary_suppressed(note: &str) -> Option<usize> {
    let marker = format!(
        " more note(s) not shown: the script has more than {MAX_SCRIPT_NOTES} notes; fix the first ones or split the script"
    );
    let before = note.strip_suffix(&marker)?;
    let start = before
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |i| i + 1);
    let digits = &before[start..];
    if digits.is_empty() {
        return None;
    }
    digits.parse::<usize>().ok()
}

/// Keep at most [`MAX_SCRIPT_NOTES`] ordinary notes and end with one [`note_summary`] carrying
/// every suppressed count, folding in summaries already present from capped layers. Parse notes
/// and evaluation notes meet in one run, so the cap is applied to their combined list: capping
/// each layer separately showed up to 200 notes and two summary lines for one source.
pub fn cap_notes(notes: &mut Vec<String>) {
    let mut kept: Vec<String> = Vec::with_capacity(MAX_SCRIPT_NOTES.min(notes.len()) + 1);
    let mut suppressed = 0usize;
    for note in notes.drain(..) {
        match summary_suppressed(&note) {
            Some(more) => suppressed = suppressed.saturating_add(more),
            None if kept.len() < MAX_SCRIPT_NOTES => kept.push(cap_note(note)),
            None => suppressed = suppressed.saturating_add(1),
        }
    }
    if suppressed > 0 {
        kept.push(note_summary(suppressed));
    }
    *notes = kept;
}

/// Most statements kept for one script, counting the statements inside quoted `mix` scripts.
/// A 16 MiB script of valid no-op statements (`mirror|mirror|...`, 2.4 million statements) kept
/// a `Stmt` and its strings per statement and peaked at 868 MB before the 60 s timeout; 100,000
/// is far beyond any real script (one render holds at most 65,536 grains). A script over the
/// cap is refused before evaluation.
pub const MAX_SCRIPT_STATEMENTS: usize = 100_000;

/// Keeps the first [`MAX_SCRIPT_NOTES`] notes and counts the rest, so a script of many bad
/// statements does not build one string per statement. The closure only runs while there is room,
/// so expensive diagnostics (`nearest` over the operator list) are skipped after the cap.
struct NoteList {
    kept: Vec<String>,
    suppressed: usize,
}

impl NoteList {
    fn new() -> Self {
        NoteList {
            kept: Vec::new(),
            suppressed: 0,
        }
    }

    fn add(&mut self, note: impl FnOnce() -> String) {
        if self.kept.len() < MAX_SCRIPT_NOTES {
            self.kept.push(cap_note(note()));
        } else {
            self.suppressed += 1;
        }
    }

    fn finish(mut self) -> Vec<String> {
        if self.suppressed > 0 {
            self.kept.push(note_summary(self.suppressed));
        }
        self.kept
    }
}

/// The statement number a note names within its own script (`'<written>' (statement N...)`),
/// or a nested inner-mix note's own outer statement `statement N's inner mix: ...`.
fn note_statement_number(note: &str) -> Option<usize> {
    if let Some(rest) = note.strip_prefix("statement ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with("'s inner mix: ") {
            return digits.parse().ok();
        }
    }
    let rest = note.rsplit_once("(statement ")?.1;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn malformed_range(got: &str) -> String {
    format!(
        "range must be A..B with numbers and an optional unit % (percent), s (seconds) or b (beats), got '{got}'"
    )
}

fn parse_range_edge(text: &str, whole: &str) -> Result<RangeEdge, String> {
    let (num, unit) = if let Some(v) = text.strip_suffix('%') {
        (v, RangeUnit::Percent)
    } else if let Some(v) = text.strip_suffix('s') {
        (v, RangeUnit::Seconds)
    } else if let Some(v) = text.strip_suffix('b') {
        (v, RangeUnit::Beats)
    } else {
        (text, RangeUnit::Percent)
    };
    let value: f64 = num.parse().map_err(|_| malformed_range(whole))?;
    if !value.is_finite() {
        return Err(malformed_range(whole));
    }
    Ok(RangeEdge {
        value,
        unit,
        written: text.to_string(),
    })
}

fn parse_range_spec(tok: &str) -> Result<RangeSpec, String> {
    let mut pieces = tok.split("..");
    let (a, b) = match (pieces.next(), pieces.next(), pieces.next()) {
        (Some(a), Some(b), None) if !a.is_empty() && !b.is_empty() => (a, b),
        _ => return Err(malformed_range(tok)),
    };
    let start = parse_range_edge(a, tok)?;
    let end = parse_range_edge(b, tok)?;
    if start.unit != end.unit {
        return Err(format!(
            "range edges must use the same unit, got '{}' and '{}'",
            start.written, end.written
        ));
    }
    Ok(RangeSpec {
        start,
        end,
        written: tok.to_string(),
    })
}

struct RangeClause {
    args: Vec<String>,
    range: Option<RangeSpec>,
    from: Option<RangeSpec>,
}

/// Split `parts` into the operator's arguments and its written `@ A..B` / `from C..D` clause,
/// syntax-checking the range and the operator rules that do not depend on the track.
fn split_range_clause(op: &str, parts: &[String]) -> Result<RangeClause, String> {
    let cut = parts
        .iter()
        .position(|w| w == "from" || w.starts_with('@'))
        .unwrap_or(parts.len());
    if cut == parts.len() {
        return Ok(RangeClause {
            args: parts.to_vec(),
            range: None,
            from: None,
        });
    }
    let args = parts[..cut].to_vec();
    let tokens = &parts[cut..];
    let mut at: Option<RangeSpec> = None;
    let mut from: Option<RangeSpec> = None;
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "@" {
            if at.is_some() {
                return Err("one range per statement".into());
            }
            let Some(range_tok) = tokens.get(i + 1) else {
                return Err(malformed_range(""));
            };
            at = Some(parse_range_spec(range_tok)?);
            i += 2;
        } else if let Some(rest) = tok.strip_prefix('@') {
            if at.is_some() {
                return Err("one range per statement".into());
            }
            at = Some(parse_range_spec(rest)?);
            i += 1;
        } else if tok == "from" {
            if at.is_none() {
                return Err(
                    "from needs a range before it (write grid 1 @ 0..25 from 50..75)".into(),
                );
            }
            if from.is_some() {
                return Err("one range per statement".into());
            }
            let Some(range_tok) = tokens.get(i + 1) else {
                return Err(malformed_range(""));
            };
            from = Some(parse_range_spec(range_tok)?);
            i += 2;
        } else {
            return Err(malformed_range(tok));
        }
    }
    if from.is_some() && at.is_none() {
        return Err("from needs a range before it (write grid 1 @ 0..25 from 50..75)".into());
    }
    if at.is_some() {
        match op {
            "stretch" => {
                return Err(
                    "stretch takes no range yet: it moves every grain after it; a ranged stretch is not supported"
                        .into(),
                );
            }
            "seed" => return Err("seed takes no range".into()),
            _ => {}
        }
    }
    if from.is_some() {
        if op == "mix" {
            return Err("put from inside the quoted script of mix".into());
        }
        if !matches!(op, "grid" | "euclid" | "pat" | "poly" | "pick") {
            return Err(
                "from applies only to grid, euclid, pat, poly, pick random and pick onset".into(),
            );
        }
    }
    Ok(RangeClause {
        args,
        range: at,
        from,
    })
}

fn format_track_seconds(total_ms: f64) -> String {
    let mut text = format!("{:.3}", total_ms / 1000.0);
    while text.ends_with('0') && !text.ends_with(".0") {
        text.pop();
    }
    text
}

fn range_outside_message(spec: &RangeSpec, total_ms: f64) -> String {
    if spec.start.unit == RangeUnit::Percent {
        format!("range {} is outside the track (0..100%)", spec.written)
    } else {
        format!(
            "range {} is outside the track (0..{}s)",
            spec.written,
            format_track_seconds(total_ms)
        )
    }
}

/// Refusals that do not need the beat grid: non-finite values, bounds outside the track,
/// reversed edges and empty ranges. `None` when only snapping to the beat can refuse the range.
pub fn beat_independent_range_error(spec: &RangeSpec, total_ms: f64) -> Option<String> {
    let outside = || range_outside_message(spec, total_ms);
    let tolerance = total_ms.abs() * 1e-9;
    if !spec.start.value.is_finite() || !spec.end.value.is_finite() {
        return Some(outside());
    }
    match spec.start.unit {
        RangeUnit::Percent => {
            if spec.start.value < 0.0
                || spec.start.value > 100.0
                || spec.end.value < 0.0
                || spec.end.value > 100.0
            {
                return Some(outside());
            }
        }
        RangeUnit::Seconds => {
            let raw_a = spec.start.value * 1000.0;
            let raw_b = spec.end.value * 1000.0;
            if !raw_a.is_finite()
                || !raw_b.is_finite()
                || raw_a < 0.0
                || raw_b < 0.0
                || raw_b > total_ms + tolerance
            {
                return Some(outside());
            }
        }
        RangeUnit::Beats => {
            if spec.start.value < 0.0 || spec.end.value < 0.0 {
                return Some(outside());
            }
        }
    }
    if spec.start.value > spec.end.value {
        return Some(format!(
            "range start is after its end (write 25..50, got {})",
            spec.written
        ));
    }
    if spec.start.value == spec.end.value {
        return Some(format!(
            "range is empty (write A..B with A < B, got {})",
            spec.written
        ));
    }
    None
}

/// Resolve a written range against the track: raw units to milliseconds, bounds and raw order,
/// then snap both edges to the nearest beat of the uniform grid and clamp to the track end.
/// Returns the note reason on any bad range; the caller drops the whole statement.
pub fn resolve_range(
    spec: &RangeSpec,
    beat_ms: f64,
    total_ms: f64,
) -> Result<ResolvedRange, String> {
    let tolerance = total_ms.abs() * 1e-9;
    // Beat-independent refusals first: a reversed, empty or out-of-track range is reported as
    // such even on a source with no beat grid to snap it to.
    if let Some(err) = beat_independent_range_error(spec, total_ms) {
        return Err(err);
    }
    if !beat_ms.is_finite() || beat_ms <= 0.0 {
        return Err("the source has no beat grid to snap the range to".into());
    }
    let to_ms = |edge: &RangeEdge| match edge.unit {
        RangeUnit::Percent => total_ms * edge.value / 100.0,
        RangeUnit::Seconds => edge.value * 1000.0,
        RangeUnit::Beats => edge.value * beat_ms,
    };
    let raw_a = to_ms(&spec.start);
    let raw_b = to_ms(&spec.end);
    if spec.start.unit == RangeUnit::Beats
        && (!raw_a.is_finite()
            || !raw_b.is_finite()
            || raw_a < 0.0
            || raw_b < 0.0
            || raw_b > total_ms + tolerance)
    {
        return Err(range_outside_message(spec, total_ms));
    }
    let track_end_ms = total_ms.round() as i64;
    let snap = |raw: f64| {
        let k = (raw / beat_ms).round();
        let snapped = (k * beat_ms).round() as i64;
        (k, snapped.clamp(0, track_end_ms))
    };
    let (beat_a, a) = snap(raw_a);
    let (_, b) = snap(raw_b);
    if a >= b {
        return Err(format!(
            "range {} snaps to an empty range on this track (both edges land on beat {} at {a} ms)",
            spec.written,
            beat_a.round() as i64
        ));
    }
    Ok(ResolvedRange {
        start_ms: a,
        end_ms: b,
    })
}

/// Parse a whole script. Never fails: a statement that cannot be named is dropped with a note.
pub fn parse(src: &str) -> Script {
    let src = normalize_newlines(src);
    let mut script = Script::default();
    let mut notes = NoteList::new();
    // Valid statements kept so far, counting the statements of each quoted `mix` script: a run
    // keeps at most `MAX_SCRIPT_STATEMENTS` statements in total, so a mix cannot smuggle past the
    // cap (its inner parse used to be silently truncated at the cap and then run).
    let mut counted_statements: usize = 0;
    let is_file = src.lines().count() > 1;
    script.is_file = is_file;
    for (index, (line, text)) in statements_lf(&src).enumerate() {
        let mut parts = words(text);
        if parts.is_empty() {
            continue;
        }
        if unquoted_semicolon(text) {
            // `;` is not a separator here: without this the statement reads as one operator with
            // the next statement glued into its arguments, and the note blames the first operator
            // even when it is valid (novice PROGRAM: `grid 2; pat tresillo` blamed `grid 2`).
            let written = text.trim();
            let at = if is_file {
                format!("'{written}' (statement {}, line {line})", index + 1)
            } else {
                format!("'{written}' (statement {})", index + 1)
            };
            notes.add(|| {
                format!(
                "{at}: ';' is not a separator (dropped); separate statements with | or a newline"
            )
            });
            script.record_dropped(index + 1);
            script.record_dropped_placement(&parts[0], text.trim());
            continue;
        }
        let op = parts.remove(0);
        if OPERATORS.contains(&op.as_str()) || SETTINGS.contains(&op.as_str()) {
            let (parts, range_spec, from_spec) = match split_range_clause(&op, &parts) {
                Ok(clause) => (clause.args, clause.range, clause.from),
                Err(reason) => {
                    let written = display_text(text.trim());
                    notes.add(|| {
                        let at = if is_file {
                            format!("'{written}' (statement {}, line {line})", index + 1)
                        } else {
                            format!("'{written}' (statement {})", index + 1)
                        };
                        format!("{at}: {reason} (dropped)")
                    });
                    script.record_dropped(index + 1);
                    script.record_dropped_placement(&op, text.trim());
                    continue;
                }
            };
            if op == "pat" && !pat_resolves(&parts) {
                // A pattern that does not resolve used to vanish without a word; say what was dropped.
                let written = text.trim();
                let at = if is_file {
                    format!("'{written}' (statement {}, line {line})", index + 1)
                } else {
                    format!("'{written}' (statement {})", index + 1)
                };
                // `pat list` is the natural guess for "show me the pattern names" (novice LANGUAGE
                // #2828): answer with the table instead of a slot-character error.
                if parts.as_slice() == ["list"] {
                    notes.add(|| format!(
                        "{at}: pat list places no grains; the built-in pattern names and slot characters are:\n{}",
                        crate::pattern::pattern_help()
                    ));
                    script.record_dropped(index + 1);
                    continue;
                }
                // Point at the real trouble first: a known operator or a trailing number glued onto
                // `pat` reads like a pattern name, so "did you mean 'tresillo'" would blame the
                // wrong word (novice PROGRAM #2244: `pat tresillo mute 2`).
                if parts.is_empty() {
                    notes.add(|| format!(
                        "{at}: pat needs a pattern (dropped); use a name like tresillo or a slot string like \"x..x\" or +2,2,3"
                    ));
                    script.record_dropped(index + 1);
                    script.record_dropped_placement("pat", text.trim());
                    continue;
                }
                let rest = parts.get(2..).map(|r| r.join(" ")).unwrap_or_default();
                let rest = if rest.is_empty() {
                    String::new()
                } else {
                    format!(" {rest}")
                };
                // A valid pattern with malformed options is an option problem, not a pattern
                // problem: `pat bembe cyc 0` or `pat bembe acc ""` should not suggest a pattern name.
                let spec_valid = parts
                    .first()
                    .is_some_and(|w| crate::pattern::parse_pattern(pat_spec(w)).is_ok());
                let glued = matches!(parts.as_slice(), [_, extra, ..] if OPERATORS.contains(&extra.as_str()))
                    || matches!(parts.as_slice(), [_, count, ..] if count.parse::<f64>().is_ok());
                if spec_valid && !glued {
                    let reason = match pat_option_problem(&parts) {
                        Some(problem) => format!(": {problem}"),
                        None => match pat_args(&parts) {
                            Some((spec, cyc, rot, acc)) => {
                                match crate::pattern::resolve_pattern(
                                    spec,
                                    cyc,
                                    rot,
                                    acc.as_deref(),
                                ) {
                                    Err(e) => format!(": {e}"),
                                    Ok(_) => String::new(),
                                }
                            }
                            None => String::new(),
                        },
                    };
                    notes.add(|| format!(
                        "{at}: bad pat option{reason} (dropped); check the pat options: cyc C, rot N, acc K1,K2,..."
                    ));
                    script.record_dropped(index + 1);
                    script.record_dropped_placement("pat", text.trim());
                    continue;
                }
                // `pat acc 0,-6` wrote an option without a pattern; a library-name
                // suggestion (`adi`) or an `euclid` split names the wrong problem.
                if parts
                    .first()
                    .is_some_and(|w| matches!(w.as_str(), "cyc" | "rot" | "acc"))
                {
                    notes.add(|| format!(
                        "{at}: pattern not understood (dropped); use a name like tresillo or a slot string like \"x..x\" or +2,2,3; pat options (cyc, rot, acc) need a pattern before them (pat SPEC {})",
                        parts.join(" ")
                    ));
                    script.record_dropped(index + 1);
                    script.record_dropped_placement("pat", text.trim());
                    continue;
                }
                let hint = match parts.as_slice() {
                    [spec, extra, ..] if OPERATORS.contains(&extra.as_str()) => {
                        format!(
                            "; pat takes one pattern: did you mean 'pat {spec} | {extra}{rest}'?"
                        )
                    }
                    [spec, count, ..] if count.parse::<f64>().is_ok() => {
                        format!("; pat takes one pattern: did you mean 'pat {spec} | euclid {count}{rest}'?")
                    }
                    _ => match parts.first() {
                        Some(w) if w.starts_with('"') && !quoted_closed(w) => {
                            "; the pattern string has no closing quote".to_string()
                        }
                        Some(w) => match nearest_pattern(pat_spec(w)) {
                            Some(name) => format!("; did you mean '{name}'?"),
                            None => crate::pattern::parse_pattern(pat_spec(w))
                                .err()
                                .map(|e| format!("; {e}"))
                                .unwrap_or_default(),
                        },
                        None => String::new(),
                    },
                };
                notes.add(|| format!(
                    "{at}: pattern not understood (dropped); use a name like tresillo or a slot string like \"x..x\" or +2,2,3{hint}; `gk patterns` (REPL `:patterns`) lists the built-in names and slot characters"
                ));
                script.record_dropped(index + 1);
                script.record_dropped_placement("pat", text.trim());
                continue;
            }
            if let Some(problem) = bad_arguments(&op, &parts) {
                // These statements used to be dropped without a word; say what was dropped and what stayed.
                // A nested mix is refused for its inner statement, which is named inside the problem:
                // the outer `mix` text would point at the wrong statement (novice PROGRAM #2630).
                let written = display_text(text.trim());
                if let Some((inner_no, inner)) = nested_inner_mix(&parts) {
                    notes.add(|| format!(
                        "'{inner}' (statement {}'s inner mix, inner statement {inner_no}): {problem} (dropped)",
                        index + 1
                    ));
                    script.record_dropped(index + 1);
                    script.record_dropped_placement("mix", text.trim());
                    continue;
                }
                let at = if is_file {
                    format!("'{written}' (statement {}, line {line})", index + 1)
                } else {
                    format!("'{written}' (statement {})", index + 1)
                };
                notes.add(|| format!("{at}: {problem} (dropped)"));
                if op == "slice" && slice_extra_split(&parts).is_some() {
                    script.glued_placement = true;
                }
                script.record_dropped(index + 1);
                script.record_dropped_placement(&op, text.trim());
                continue;
            }
            let inner_statements = if op == "mix" {
                match mix_script(&parts) {
                    // An inner script past the cap was already truncated; refuse the whole script
                    // instead of running the part that fit (`mix` used to bypass the cap).
                    Some(sub) if sub.too_many_statements => {
                        script.too_many_statements = true;
                        break;
                    }
                    Some(sub) => sub.statements.len(),
                    None => 0,
                }
            } else {
                0
            };
            if counted_statements + 1 + inner_statements > MAX_SCRIPT_STATEMENTS {
                script.too_many_statements = true;
                break;
            }
            counted_statements += 1 + inner_statements;
            script.statements.push(Stmt {
                number: index + 1,
                line,
                op,
                args: parts,
                written: text.trim().to_string(),
                range: range_spec,
                from: from_spec,
            });
        } else {
            // Name the statement as written; a multi-line script also gets its line number.
            // Formatting `at` only when the note is kept avoids allocating one String per
            // statement on a script of millions of junk statements.
            let written = text.trim();
            notes.add(|| {
                let at = if is_file {
                    format!("'{written}' (statement {}, line {line})", index + 1)
                } else {
                    format!("'{written}' (statement {})", index + 1)
                };
                match cut_hint(&op) {
                    Some(hint) => format!("{at}: unknown operator '{op}' (dropped); {hint}"),
                    None => match nearest(&op) {
                        Some(s) => {
                            format!("{at}: unknown operator '{op}' (dropped); did you mean '{s}'?")
                        }
                        None => format!("{at}: unknown operator '{op}' (dropped)"),
                    },
                }
            });
            script.record_dropped(index + 1);
        }
    }
    script.notes = notes.finish();
    script
}

/// Words that look like operators but are not (cut from v1, or settings that belong to another
/// statement): say what to write instead, instead of a bare drop. `seed` is the only shuffle the
/// language offers; `shuffle` on its own randomizes nothing.
fn cut_hint(op: &str) -> Option<String> {
    let hint = match op {
        "layer" => "use 'mix \"...\"' to layer a second script",
        "repeat" => {
            "not in v1: there is no whole-line repeat; to play a pattern twice, write its slots twice and double its cycle, e.g. 'pat x..x..x.x..x..x. cyc 2'"
        }
        "shuffle" => {
            "not an operator: 'seed N' makes the draws reproducible; there is no shuffle step"
        }
        "sparse" => {
            "no 'sparse' operator: use a smaller K in 'euclid K N', a longer cycle for the same hits ('pat x... cyc 2'), or 'mute' beats you do not want"
        }
        "randomize" | "randomise" | "random" => {
            "not an operator: 'pick random' chooses source positions at random (seeded by 'seed N')"
        }
        "cyc" => "cyc is a pat option: pat tresillo cyc 2",
        "rot" => "rot is a pat option: pat tresillo rot 1",
        "acc" => "acc is a pat option: pat tresillo acc 3,-3",
        "env" => "env is not a setting of its own: write it after slice, e.g. 'slice 250 env 8', before the placement",
        _ => return None,
    };
    Some(hint.into())
}

/// Why the `slice` length word itself is unusable, checked before any `env` value so the first
/// bad argument is named. Returns `None` for a valid length and for a word whose form note the
/// ordinary fallback covers (`slice 250%`).
fn slice_length_note(args: &[String]) -> Option<String> {
    let word = args.first()?;
    let single = std::slice::from_ref(word);
    if parse_slice(single, 1000.0).is_some() {
        return None;
    }
    if word.starts_with('/') || word.starts_with('*') {
        return slice_relative_note(single);
    }
    let word = word.strip_suffix("ms").unwrap_or(word);
    if non_finite_number(word).is_some() {
        return Some(format!(
            "slice length must be a finite whole number of ms, got '{word}' (e.g. slice 250); the slice is unchanged"
        ));
    }
    if let Ok(v) = word.parse::<f64>() {
        if v <= 0.0 {
            return Some(format!(
                "slice length must be above 0, not {word} (e.g. slice 250); the slice is unchanged"
            ));
        }
        if v.fract() != 0.0 || word.parse::<i64>().is_err() {
            return Some(format!(
                "slice length must be a whole number of ms, got '{word}' (e.g. slice 250); the slice is unchanged"
            ));
        }
    } else if !word.ends_with('%') {
        return Some(format!(
            "slice length must be a whole number of ms, got '{word}' (e.g. slice 250); the slice is unchanged"
        ));
    }
    None
}

/// Why `slice` arguments are unusable. A numeric `env` outside 0..=50 is named with its range
/// and value (docs/language.md: `env` takes 0-50), so the note says what to change.
fn slice_argument_note(args: &[String]) -> String {
    // The length is the first argument, so an invalid length is named before a later env value
    // (`slice 0 env 60`, `slice /0 env xyz`, `slice 1e400 env 99`). Only a malformed word the
    // ordinary form note covers (`slice 250%`) still falls through to the env checks below.
    if let Some(note) = slice_length_note(args) {
        return note;
    }
    // A non-numeric length word is the earlier mistake (`slice abc env 200`), so do not blame
    // the env value before naming it; other form errors (`slice 250% env 200`) keep the form note.
    let bare_length_is_malformed = args.first().is_some_and(|w| {
        !w.starts_with('/')
            && !w.starts_with('*')
            && w.strip_suffix("ms").unwrap_or(w).parse::<f64>().is_err()
    });
    if let [_, kw, pct] = args {
        if kw == "env" && !bare_length_is_malformed {
            let word = pct.strip_suffix('%').unwrap_or(pct);
            if word.is_empty() {
                return "env needs a percentage 0-50 (try env 8); the slice is unchanged".into();
            }
            if let Ok(v) = word.parse::<i64>() {
                if !(0..=50).contains(&v) {
                    return format!(
                        "env is 0-50; you wrote {v} (try env 8); the slice is unchanged"
                    );
                }
            } else if let Ok(number) = word.parse::<f64>() {
                if !number.is_finite() {
                    return format!(
                        "env must be a finite whole number 0-50, got '{word}' (try env 8); the slice is unchanged"
                    );
                }
                if (0.0..=50.0).contains(&number) {
                    return format!(
                        "env takes a whole number 0-50, got '{word}' (try env 8); the slice is unchanged"
                    );
                }
                return format!(
                    "env is 0-50; you wrote {word} (try env 8); the slice is unchanged"
                );
            } else {
                return format!(
                    "env takes a whole number 0-50, got '{word}' (try env 8); the slice is unchanged"
                );
            }
        }
    }
    if args.len() == 2 && args[1] == "env" {
        return "env needs a percentage 0-50 (try env 8); the slice is unchanged".into();
    }
    // A suffix is attached to its number: `slice 250ms`, `env 12%`; a space is not a statement.
    if args.len() == 2 && args[1] == "ms" && parse_slice(&args[..1], 1000.0).is_some() {
        return "write the 'ms' suffix attached: slice 250ms (not slice 250 ms); the slice is unchanged"
            .into();
    }
    if args.len() == 4 && args[1] == "env" && args[3] == "%" && !bare_length_is_malformed {
        let word = args[2].strip_suffix('%').unwrap_or(&args[2]);
        if let Ok(v) = word.parse::<i64>() {
            if !(0..=50).contains(&v) {
                return format!(
                    "env is 0-50; you wrote {v} (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
                );
            }
        } else if let Ok(number) = word.parse::<f64>() {
            if !number.is_finite() {
                return format!(
                    "env must be a finite whole number 0-50, got '{word}' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
                );
            }
            if (0.0..=50.0).contains(&number) {
                return format!(
                    "env takes a whole number 0-50, got '{word}' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
                );
            }
            return format!(
                "env is 0-50; you wrote {word} (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
            );
        } else {
            return format!(
                "env takes a whole number 0-50, got '{word}' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
            );
        }
        if parse_slice(&args[..3], 1000.0).is_some() {
            return "write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged"
                .into();
        }
    }
    // A valid slice setting followed by another operator (`slice /2 grid 2`, `slice /2 env 40 grid 2`)
    // is two statements typed without a separator: name the real fix (novice bot finding #2812).
    // Extra words that are not an operator (`slice 250 foo`) get the ordinary form note below.
    if let Some(cut) = slice_extra_split(args) {
        let left = args[..cut].join(" ");
        let right = args[cut..].join(" ");
        return format!(
            "slice is one statement: separate statements with '|' or a newline (e.g. 'slice {left} | {right}'); the slice is unchanged"
        );
    }
    // Extra words after a valid slice setting (`slice 250 foo`, `slice /2 40`,
    // `slice 250 env 8 foo`) name the extra word and the valid prefix to keep; a malformed
    // env or length before extra words keeps naming the first bad word.
    if args.len() > 3 && args[1] == "env" {
        if parse_slice(&args[..3], 1000.0).is_some() {
            let kept = args[..3].join(" ");
            return format!(
                "slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8), got extra word '{}' (write slice {kept}); the slice is unchanged",
                args[3]
            );
        }
        return slice_argument_note(&args[..3]);
    }
    if args.len() > 1 {
        if parse_slice(&args[..1], 1000.0).is_some() {
            let kept = args[..1].join(" ");
            return format!(
                "slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8), got extra word '{}' (write slice {kept}); the slice is unchanged",
                args[1]
            );
        }
        return slice_argument_note(&args[..1]);
    }
    "slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8); the slice is unchanged"
        .into()
}

/// Why a `slice /N` or `slice *N` length is unusable, when the rest of the statement is a valid
/// optional `env PCT`: N must be a positive whole number, and `/N` must resolve to at least 1 ms
/// (so `/999999999999999999999999` is a sub-millisecond grain, not a malformed form). `None`
/// for a malformed statement shape, so those keep the ordinary form note.
fn slice_relative_note(args: &[String]) -> Option<String> {
    let len_word = args.first()?;
    let (slash, rest) = if let Some(r) = len_word.strip_prefix('/') {
        ('/', r)
    } else {
        ('*', len_word.strip_prefix('*')?)
    };
    match args.get(1..) {
        None | Some([]) => {}
        Some([kw, pct]) if kw == "env" => {
            let p: i64 = pct.strip_suffix('%').unwrap_or(pct).parse().ok()?;
            if !(0..=50).contains(&p) {
                return None;
            }
        }
        Some(_) => return None,
    }
    let form = format!("slice {slash}N");
    let try_word = format!("slice {slash}4");
    match rest.parse::<i64>() {
        Ok(n) if n > 0 => (slash == '/').then(|| {
            format!(
                "{form} is shorter than 1 ms, you wrote {slash}{n} (try {try_word}); the slice is unchanged"
            )
        }),
        Ok(n) => Some(format!(
            "{form} needs N above 0, not {n} (try {try_word}); the slice is unchanged"
        )),
        Err(_) => match non_finite_number(rest) {
            Some(word) => Some(format!(
                "{form} needs N as a positive finite whole number, got '{word}' (try {try_word}); the slice is unchanged"
            )),
            None => match integer_word_sign(rest) {
                Some(true) => Some(format!(
                    "{form} needs N above 0, not {rest} (try {try_word}); the slice is unchanged"
                )),
                Some(false) if slash == '/' => Some(format!(
                    "{form} is shorter than 1 ms, you wrote {slash}{rest} (try {try_word}); the slice is unchanged"
                )),
                Some(false) => None,
                None => Some(format!(
                    "{form} needs N as a positive whole number, not '{rest}' (try {try_word}); the slice is unchanged"
                )),
            },
        },
    }
}

/// Where a valid `slice` setting is followed by a known operator or setting without a separator
/// (`slice /2 grid 2`, `slice /2 env 40 grid 2`, `slice /2 speed 0.8`): the index of the extra word.
fn slice_extra_split(args: &[String]) -> Option<usize> {
    let cut = if args.get(1).is_some_and(|w| w == "env") {
        3
    } else {
        1
    };
    let extra = args.get(cut)?;
    let prefix = args.get(..cut)?;
    if (OPERATORS.contains(&extra.as_str()) || SETTINGS.contains(&extra.as_str()))
        && parse_slice(prefix, 1000.0).is_some()
    {
        Some(cut)
    } else {
        None
    }
}

/// An all-digit integer word (optional leading sign) that failed to fit its target integer type:
/// `Some(true)` when negative, `Some(false)` when non-negative. Called only after a parse failed,
/// so a match is an overflow or negative unsigned value, not a malformed word.
fn integer_word_sign(word: &str) -> Option<bool> {
    let (negative, digits) = match word.as_bytes().first() {
        Some(b'-') => (true, &word[1..]),
        Some(b'+') => (false, &word[1..]),
        _ => (false, word),
    };
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(negative)
    } else {
        None
    }
}

/// Why `seed` arguments are unusable: an unsigned whole number.
fn seed_argument_note(args: &[String]) -> String {
    let Some(word) = args.first() else {
        return "seed takes one whole number (seed 7); the seed is unchanged".into();
    };
    if word.parse::<u64>().is_ok() {
        if let Some(extra) = args.get(1) {
            let hint = operator_pipe_hint(&format!("seed {word}"), &args[1..]);
            return format!(
                "seed takes one whole number, got extra word '{extra}' (seed 7){hint}; the seed is unchanged"
            );
        }
        return "seed takes one whole number (seed 7); the seed is unchanged".into();
    }
    if non_finite_number(word).is_some() {
        return format!(
            "seed must be a finite non-negative whole number, got '{word}' (e.g. seed 7); the seed is unchanged"
        );
    }
    if let Some(negative) = integer_word_sign(word) {
        if negative {
            return format!(
                "seed must be a non-negative whole number, not '{word}' (e.g. seed 7); the seed is unchanged"
            );
        }
        return format!("seed is too large, not '{word}' (e.g. seed 7); the seed is unchanged");
    }
    if word.parse::<f64>().ok().is_some_and(|v| v < 0.0) {
        return format!(
            "seed must be a non-negative whole number, not '{word}' (e.g. seed 7); the seed is unchanged"
        );
    }
    format!(
        "seed must be a non-negative whole number, got '{word}' (e.g. seed 7); the seed is unchanged"
    )
}

/// A word that parses as a floating-point number but is not finite (`1e400`, `nan`, `inf`):
/// a range or overflow mistake, not a malformed word. Called only after a parse failed.
fn non_finite_number(word: &str) -> Option<&str> {
    word.parse::<f64>()
        .ok()
        .filter(|v| !v.is_finite())
        .map(|_| word)
}

/// Why a `poly` statement's arguments are unusable, when their combined cycle fits: a missing
/// count, a missing or wrong `against`, a count outside 1..=1024, or too many streams. The
/// first bad word is named in argument order; a non-finite count keeps its own finite wording
/// (`poly 1e400`), and an earlier bad count beats a later non-finite one (`poly abc 1e400`).
fn poly_argument_note(args: &[String]) -> String {
    if args.is_empty() {
        return "poly needs counts joined by against (poly 4 against 3); the list is unchanged"
            .into();
    }
    if args[0] == "against" {
        return "poly needs a count before 'against' (poly 4 against 3); the list is unchanged"
            .into();
    }
    if args.last().is_some_and(|w| w == "against") {
        return "poly needs a count after 'against' (poly 4 against 3); the list is unchanged"
            .into();
    }
    // `poly 4 against 3 foo`: an even count of words that is a complete valid poly statement
    // followed by one extra word; validate the prefix first so a bad count before the extra word
    // is still named, and only blame the extra word when the prefix is a valid statement.
    let (core, extra) = if args.len().is_multiple_of(2)
        && args.len() >= 4
        && args[..args.len() - 1][1..]
            .iter()
            .step_by(2)
            .all(|w| w == "against")
    {
        (&args[..args.len() - 1], Some(&args[args.len() - 1]))
    } else {
        (args, None)
    };
    let mut streams = 0;
    for (pair_index, pair) in core.chunks(2).enumerate() {
        let count = &pair[0];
        // Check the count before the separator: `poly abc 3` and `poly 4against 3` have a bad
        // count, and blaming the separator would miss that the first word is not a number (or
        // tell the writer to add `against` they already wrote).
        match count.parse::<i64>() {
            Ok(c) if (1..=POLY_MAX_HITS).contains(&c) => {}
            Ok(c) => {
                return format!(
                    "poly count must be between 1 and {POLY_MAX_HITS}, got {c} (poly 4 against 3); the list is unchanged"
                );
            }
            Err(_) => {
                if let Some(word) = non_finite_number(count) {
                    return format!(
                        "poly counts must be finite whole numbers between 1 and {POLY_MAX_HITS}, got '{word}' (poly 4 against 3); the list is unchanged"
                    );
                }
                if let Some(sep) = numeric_count_separator(count) {
                    return format!(
                        "poly joins counts with 'against', got '{sep}' in '{count}' (poly 4 against 3); the list is unchanged"
                    );
                }
                return format!(
                    "poly counts must be whole numbers between 1 and {POLY_MAX_HITS}, got '{count}' (poly 4 against 3); the list is unchanged"
                );
            }
        }
        if let Some(sep) = pair.get(1) {
            if sep != "against" {
                // A number where the separator belongs (`poly 4 3`, `poly 4 5 6`) means
                // `against` was left out; any other word is named as the wrong separator,
                // even when the statement has even length (`poly 4 against 3 foo against 2`).
                if sep.parse::<f64>().is_ok() || number_word(sep).is_some() {
                    return "poly separates counts with 'against' (poly 4 against 3); the list is unchanged"
                        .into();
                }
                let cut = pair_index * 2 + 1;
                let head = format!("poly {}", args[..cut].join(" "));
                let hint = operator_pipe_hint(&head, &args[cut..]);
                return format!(
                    "poly joins counts with 'against', got '{sep}' (poly 4 against 3){hint}; the list is unchanged"
                );
            }
        }
        streams += 1;
    }
    if streams > POLY_MAX_STREAMS {
        return format!(
            "poly takes up to {POLY_MAX_STREAMS} streams (you wrote {streams}) (poly 4 against 3); the list is unchanged"
        );
    }
    if let Some(extra) = extra {
        let head = format!("poly {}", core.join(" "));
        let hint = operator_pipe_hint(&head, std::slice::from_ref(extra));
        return format!(
            "poly takes counts joined by 'against', got extra word '{extra}' (poly 4 against 3){hint}; the list is unchanged"
        );
    }
    "poly takes up to 64 streams of counts 1 to 1024 joined by against (poly 4 against 3); the list is unchanged".into()
}

/// The separator a writer put between counts inside one word (`poly 2,4`, `poly 2/4/6`), when
/// every piece is a whole number: names the token in the note instead of blaming the whole word
/// as a malformed count. A trailing or empty piece (`poly 2,`) is not a separator between counts.
fn numeric_count_separator(word: &str) -> Option<char> {
    [',', '/'].into_iter().find(|&sep| {
        let mut parts = word.split(sep);
        parts.clone().count() > 1 && parts.all(|p| p.parse::<i64>().is_ok())
    })
}

/// Why a `mute`'s beat list is unusable. A non-finite token keeps its wording; otherwise the first
/// bad beat is named with why (empty list, below 1, integer overflow, or not a whole number), so
/// `mute 0` says beats start at 1, `mute 1.5` says whole numbers, and `mute 99999999999999999999`
/// says too large instead of only printing the form note. Called only when `mute_beats(args)` is
/// `None`.
fn mute_argument_note(args: &[String]) -> String {
    // A complete beat list followed by an operator or setting (`mute 1 gain 2`): name the missing
    // separator instead of calling the operator a malformed beat.
    if let Some(cut) = args
        .iter()
        .position(|w| OPERATORS.contains(&w.as_str()) || SETTINGS.contains(&w.as_str()))
    {
        if cut > 0 && mute_beats(&args[..cut]).is_some() {
            let head = format!("mute {}", args[..cut].join(" "));
            let hint = operator_pipe_hint(&head, &args[cut..]);
            return format!(
                "mute takes beat numbers (mute 2 or mute 2,4), got extra word '{}'{hint}; the list is unchanged",
                args[cut]
            );
        }
    }
    let joined = args.join(" ");
    let segments: Vec<&str> = joined.split(',').map(str::trim).collect();
    if segments.iter().all(|segment| segment.is_empty()) {
        return "mute needs at least one beat number (mute 2 or mute 2,4); the list is unchanged"
            .into();
    }
    for segment in segments {
        if segment.is_empty() {
            return "mute beats are numbers separated by commas with no empty entry (mute 2 or mute 2,4); the list is unchanged".into();
        }
        for part in segment.split_whitespace() {
            if let Some(word) = non_finite_number(part) {
                return format!(
                    "mute beats must be finite whole numbers, got '{word}' (mute 2 or mute 2,4); the list is unchanged"
                );
            }
            match part.parse::<i64>() {
                Ok(k) if k < 1 => {
                    return format!(
                        "mute beats start at 1, got {k} (mute 1 or mute 2,4); the list is unchanged"
                    );
                }
                Ok(_) => {}
                Err(_) => {
                    return match integer_word_sign(part) {
                        Some(true) => format!(
                            "mute beats start at 1, got {part} (mute 1 or mute 2,4); the list is unchanged"
                        ),
                        Some(false) => format!(
                            "mute beats must be whole numbers, {part} is too large (mute 2 or mute 2,4); the list is unchanged"
                        ),
                        None => format!(
                            "mute beats must be whole numbers, got '{part}' (mute 2 or mute 2,4); the list is unchanged"
                        ),
                    };
                }
            }
        }
    }
    "mute takes beat numbers (mute 2 or mute 2,4); the list is unchanged".into()
}

/// Note for a `gain`/`stretch`/`speed` argument that `parse_factor` rejected: a non-finite number
/// keeps its `finite value > 0` wording, a finite number at or below 0 says `above 0` with the
/// value, extra words after a valid positive number name the first extra word, and anything else
/// keeps the generic form note.
fn positive_factor_argument_note(
    op: &str,
    args: &[String],
    examples: &str,
    noun: &str,
    unchanged: &str,
) -> String {
    let generic = || format!("{op} takes one positive {noun} ({examples}); {unchanged}");
    match args {
        [] => generic(),
        [_, extra, ..] if parse_factor(&args[..1]).is_some() => {
            let hint = operator_pipe_hint(&format!("{op} {}", args[0]), &args[1..]);
            format!("{op} takes one positive {noun}, got extra word '{extra}' ({examples}){hint}; {unchanged}")
        }
        [word, ..] => {
            if let Some(word) = non_finite_number(word) {
                format!("{op} must be a finite value > 0, got '{word}' ({examples}); {unchanged}")
            } else if word.parse::<f64>().is_ok() {
                format!("{op} must be above 0, got {word} ({examples}); {unchanged}")
            } else {
                format!("{op} takes one positive {noun}, got '{word}' ({examples}); {unchanged}")
            }
        }
    }
}

/// Note for a `band` argument pair that `parse_band` rejected: structural errors (`raw` with an
/// argument, a valid pair followed by an extra word) are named before the frequencies, then the
/// first bad frequency is named left to right (non-finite, non-numeric, non-positive, or a
/// reversed pair), so a later non-finite or extra word never hides an earlier mistake.
fn band_argument_note(args: &[String]) -> String {
    if let [w, extra, ..] = args {
        if w == "raw" {
            let hint = operator_pipe_hint("band raw", &args[1..]);
            return format!(
                "band raw takes no argument, got '{extra}' (write band raw){hint}; the band is unchanged"
            );
        }
    }
    if args.len() > 2 && parse_band(&args[..2]).is_some() {
        let hint = operator_pipe_hint(&format!("band {} {}", args[0], args[1]), &args[2..]);
        return format!(
            "band takes two frequencies in Hz with low < high, got extra word '{}' (band 200 3000), or raw to turn it off{hint}; the band is unchanged",
            args[2]
        );
    }
    if let [low, high, ..] = args {
        let finite_note = |word: &str| {
            format!(
                "band must be two finite frequencies in Hz with low < high, got '{word}' (band 200 3000), or raw to turn it off; the band is unchanged"
            )
        };
        let (low_parse, high_parse) = (low.parse::<f64>(), high.parse::<f64>());
        if low_parse.is_err() && high_parse.is_err() {
            return format!(
                "band frequencies must be numbers, got '{low}' and '{high}' (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
        if low_parse.is_err() {
            return format!(
                "band frequencies must be numbers, got '{low}' (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
        if non_finite_number(low).is_some() {
            return finite_note(low);
        }
        let l = low_parse.unwrap_or_default();
        if l <= 0.0 {
            return format!(
                "band frequencies must be above 0 Hz, got {low} (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
        if high_parse.is_err() {
            return format!(
                "band frequencies must be numbers, got '{high}' (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
        if non_finite_number(high).is_some() {
            return finite_note(high);
        }
        let h = high_parse.unwrap_or_default();
        if h <= 0.0 {
            return format!(
                "band frequencies must be above 0 Hz, got {high} (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
        if l >= h {
            return format!(
                "band needs low < high, got {low} {high} (band 200 3000), or raw to turn it off; the band is unchanged"
            );
        }
    }
    "band takes two frequencies in Hz with low < high (band 200 3000), or raw to turn it off; the band is unchanged".into()
}

/// Why a statement's arguments are unusable, for the statements that would otherwise do nothing
/// silently. `None` when the arguments are fine (or there are none to check).
fn bad_arguments(op: &str, args: &[String]) -> Option<String> {
    match op {
        "backwards" if !args.is_empty() && parse_probability(args).is_none() => Some(
            match args {
                [_, extra, ..] if parse_probability(&args[..1]).is_some() => {
                    let hint = operator_pipe_hint(&format!("backwards {}", args[0]), &args[1..]);
                    format!(
                        "backwards takes a probability 0..1, got extra word '{extra}' (e.g. backwards 0.5){hint}; the grains are unchanged"
                    )
                }
                [word, ..] => match non_finite_number(word) {
                    Some(word) => format!(
                        "backwards must be a finite probability 0..1, got '{word}' (e.g. backwards 0.5); the grains are unchanged"
                    ),
                    None if word.parse::<f64>().is_ok() => format!(
                        "backwards must be a probability 0..1, got {word} (e.g. backwards 0.5); the grains are unchanged"
                    ),
                    None => format!(
                        "backwards takes a probability 0..1, got '{word}' (e.g. backwards 0.5); the grains are unchanged"
                    ),
                },
                _ => "backwards takes a probability 0..1 (e.g. backwards 0.5); the grains are unchanged"
                    .into(),
            },
        ),
        "ss" | "speed" if parse_ratio(args).is_none() => Some(
            if parse_factor(args).is_some() {
                "speed rounds to 0 thousandths (the smallest is 0.0005); the speeds are unchanged"
                    .into()
            } else {
                positive_factor_argument_note(
                    "speed",
                    args,
                    "e.g. speed 0.9",
                    "ratio",
                    "the speeds are unchanged",
                )
            },
        ),
        "mirror" | "snap" if !args.is_empty() => {
            let extra = &args[0];
            let hint = operator_pipe_hint(op, args);
            Some(format!(
                "{op} takes no argument, got '{extra}' (write {op}){hint}; the list is unchanged"
            ))
        }
        // The evaluator acts only on `pick random` and `pick onset`; anything else was a silent no-op.
        "pick" if !matches!(args, [w] if w == "random" || w == "onset") => {
            let note = match args {
                [w, extra, ..] if w == "random" || w == "onset" => {
                    let hint = operator_pipe_hint(&format!("pick {w}"), &args[1..]);
                    format!(
                        "pick {w} takes no argument, got '{extra}' (write pick {w}){hint}; the source positions are unchanged"
                    )
                }
                [w, ..] => format!(
                    "pick takes random or onset, got '{w}' (pick random); the source positions are unchanged"
                ),
                _ => {
                    "pick takes random or onset (pick random); the source positions are unchanged"
                        .into()
                }
            };
            Some(note)
        }
        // Validity does not depend on the beat (only /N and *N scale with it), so any beat will do.
        // A bare `slice` used to be a silent no-op too.
        "slice" if parse_slice(args, 1000.0).is_none() => Some(slice_argument_note(args)),
        // The evaluator reads hits and steps as two integers; anything else used to be a silent no-op.
        "euclid" if !euclid_args_parse(args) => Some(euclid_argument_note(args)),
        // A non-numeric or zero grid used to empty the list without a word; `grid` alone is 2 beats.
        "grid" if grid_args(args).is_none() => Some(grid_argument_note(args)),
        // The seed is a setting, not an operator: a bad one used to keep the old seed silently.
        "seed" if !matches!(args, [v] if v.parse::<u64>().is_ok()) => {
            Some(seed_argument_note(args))
        }
        // A combined cycle past a whole number used to panic (debug) or wrap to a bad divisor
        // (release); name the real trouble rather than blaming a count that is in range.
        "poly" if poly_words(args).is_some() && poly_counts(args).is_none() => Some(
            "poly: the streams' combined cycle is too long (their least common multiple overflows a whole number); use fewer streams or smaller counts; the list is unchanged"
                .into(),
        ),
        "poly" if poly_counts(args).is_none() => Some(poly_argument_note(args)),
        "mute" if mute_beats(args).is_none() => Some(mute_argument_note(args)),
        "stretch" if parse_factor(args).is_none() => Some(positive_factor_argument_note(
            "stretch",
            args,
            "stretch 0.5 is slower/longer, stretch 2 is faster/shorter",
            "ratio",
            "the length is unchanged",
        )),
        "mix" if mix_script(args).is_none() => Some(match nested_inner_mix(args) {
            // The outer mix is fine; the quoted script holds another one. The note names the inner
            // statement (see the call site), or it reads as if the outer mix were malformed.
            Some(_) => "the script inside mix contains another mix; a mix cannot be nested (write the inner part without mix, e.g. grid 1 | pat bembe); the list is unchanged".to_string(),
            None => match args {
                [first, extra, ..] if quoted_closed(first) => {
                    let hint = operator_pipe_hint(&format!("mix {first}"), &args[1..]);
                    format!(
                        "mix takes one quoted script, got extra word '{extra}' (mix \"grid 2 | pat bembe\"){hint}; the list is unchanged"
                    )
                }
                [first, ..] if first.starts_with('"') && !quoted_closed(first) => {
                    "mix takes one quoted script, the script has no closing quote (mix \"grid 2 | pat bembe\"); the list is unchanged".to_string()
                }
                [first, ..] => format!(
                    "mix takes one quoted script, got '{first}' (mix \"grid 2 | pat bembe\"); the list is unchanged"
                ),
                [] => "mix takes one quoted script (mix \"grid 2 | pat bembe\"); the list is unchanged".to_string(),
            },
        }),
        "band" if parse_band(args).is_none() => Some(band_argument_note(args)),
        "gain" if parse_factor(args).is_none() => Some(positive_factor_argument_note(
            "gain",
            args,
            "e.g. gain 0.5 or gain 2",
            "number",
            "the gains are unchanged",
        )),
        _ => None,
    }
}

/// Largest `STEPS` a `euclid` statement accepts. Placement cost grows with steps (a 1000-step euclid
/// over one beat takes seconds; 999999 steps never finished), so a larger value is refused with a note.
pub const EUCLID_MAX_STEPS: i64 = 1024;

/// `euclid HITS STEPS`: exactly two words, both whole numbers. A trailing word (`euclid 3 8 xyz`) is
/// refused with the same note as any other bad argument rather than silently ignored.
fn euclid_args_parse(args: &[String]) -> bool {
    match args {
        [k, n] => match (k.parse::<i64>(), n.parse::<i64>()) {
            (Ok(k), Ok(n)) => (1..=EUCLID_MAX_STEPS).contains(&n) && (0..=n).contains(&k),
            _ => false,
        },
        _ => false,
    }
}

/// A positive window length, with an optional fill modifier.
fn grid_args(args: &[String]) -> Option<(Option<&str>, bool)> {
    let fill = args.last().is_some_and(|word| word == "fill");
    let length = if fill { &args[..args.len() - 1] } else { args };
    match length {
        [] => Some((None, fill)),
        [n] if n.parse::<i64>().is_ok_and(|v| v > 0) => Some((Some(n), fill)),
        _ => None,
    }
}

/// What to call a bad argument word in a note: a plain number word ("two") is called that, and a
/// quoted token for anything else, so the writer sees the exact word that was refused.
fn number_word(word: &str) -> Option<i64> {
    Some(match word.to_ascii_lowercase().as_str() {
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}

/// `not the word 'two'` for a spelled-out number, `not 'xyz'` otherwise.
fn not_this_word(word: &str) -> String {
    if number_word(word).is_some() {
        format!("not the word '{word}'")
    } else {
        format!("not '{word}'")
    }
}

/// `; 'mute' is an operator, put it after '|': 'euclid 3 8 | mute 1'` when the first word of
/// `tail` is a known operator glued onto a complete statement, naming the missing separator.
/// A known setting (`seed`) gets the same hint with its own word. Empty for any other word.
/// Called only on the failure path.
fn operator_pipe_hint(head: &str, tail: &[String]) -> String {
    match tail.first() {
        Some(op) if OPERATORS.contains(&op.as_str()) => format!(
            "; '{op}' is an operator, put it after '|': '{head} | {}'",
            tail.join(" ")
        ),
        Some(setting) if SETTINGS.contains(&setting.as_str()) => format!(
            "; '{setting}' is a setting, put it after '|': '{head} | {}'",
            tail.join(" ")
        ),
        _ => String::new(),
    }
}

/// A note naming which `euclid` argument is wrong, what was written, and one valid rewrite.
/// `euclid_args_parse(args)` is false when this is called.
fn euclid_argument_note(args: &[String]) -> String {
    if args.len() > 2 {
        let pair = &args[..2];
        if euclid_args_parse(pair) {
            let head = format!("euclid {}", pair.join(" "));
            let hint = operator_pipe_hint(&head, &args[2..]);
            return format!(
                "euclid takes 2 numbers, hits and steps, got extra word '{}' (try euclid 3 8){hint}; the list is unchanged",
                args[2]
            );
        }
        return euclid_argument_note(pair);
    }
    if let [word] = args {
        if word.parse::<i64>().is_err() {
            return format!(
                "euclid needs 2 numbers, hits and steps; got '{word}' (try euclid 3 8); the list is unchanged"
            );
        }
    }
    if args.len() != 2 {
        let count = args.len();
        let plural = if count == 1 { "number" } else { "numbers" };
        return format!(
            "euclid needs 2 numbers, hits and steps (you wrote {count} {plural}); try euclid 3 8; the list is unchanged"
        );
    }
    let (kw, nw) = (&args[0], &args[1]);
    let k_parse = kw.parse::<i64>();
    let n_parse = nw.parse::<i64>();
    let k_overflow = integer_word_sign(kw);
    let n_overflow = integer_word_sign(nw);
    let k_malformed = k_parse.is_err() && k_overflow.is_none() && non_finite_number(kw).is_none();
    let n_malformed = n_parse.is_err() && n_overflow.is_none() && non_finite_number(nw).is_none();
    let hits_malformed = |word: &str| {
        let what = not_this_word(word);
        format!(
            "euclid hits must be a whole number, {what} (write e.g. euclid 3 8); the list is unchanged"
        )
    };
    // An all-digit hits word too large for i64 is an out-of-range whole number, not a malformed
    // word or a reason to blame a later non-finite/malformed steps word.
    let hits_overflow = || {
        let side = if k_overflow == Some(true) {
            "too small"
        } else {
            "too large"
        };
        format!(
            "euclid hits must be a whole number, {kw} is {side} (write e.g. euclid 3 8); the list is unchanged"
        )
    };
    match (non_finite_number(kw), non_finite_number(nw)) {
        (Some(k), Some(n)) => {
            return format!(
                "euclid hits and steps must be finite whole numbers, got '{k}' and '{n}' (write e.g. euclid 3 8); the list is unchanged"
            );
        }
        (Some(k), None) => {
            return format!(
                "euclid hits must be a finite whole number, got '{k}' (write e.g. euclid 3 8); the list is unchanged"
            );
        }
        (None, Some(n)) => {
            // The first word's fault is the earlier mistake (`euclid abc inf`, `euclid <big>
            // inf`): name it rather than the later non-finite steps word.
            if k_malformed {
                return hits_malformed(kw);
            }
            if k_parse.is_err() && k_overflow.is_some() {
                return hits_overflow();
            }
            return format!(
                "euclid steps must be a finite whole number, got '{n}' (write e.g. euclid 3 8); the list is unchanged"
            );
        }
        (None, None) => {}
    }
    if k_malformed || k_parse.is_err() && k_overflow.is_some() && n_parse.is_err() {
        // Name the first bad word: a malformed hits word alone or before a malformed/overflowing
        // steps word; two malformed words keep the combined note; an overflowing hits word is
        // named as too large/small instead of being called malformed or letting steps win.
        if k_malformed {
            if n_malformed {
                let (a, b) = (not_this_word(kw), not_this_word(nw));
                return format!(
                    "euclid hits and steps must be whole numbers, {a}, {b} (write e.g. euclid 3 8); the list is unchanged"
                );
            }
            return hits_malformed(kw);
        }
        if k_parse.is_err() {
            return hits_overflow();
        }
    }
    if n_malformed && k_parse.is_ok() {
        let what = not_this_word(nw);
        return format!(
            "euclid steps must be a whole number, {what} (write e.g. euclid 3 8); the list is unchanged"
        );
    }
    // Both words are integers (possibly out of range): an overflowing positive word is written
    // back as written and clamped to the nearest valid value.
    let hits_for = |steps: i64| match &k_parse {
        Ok(k) => (*k).clamp(0, steps),
        Err(_) => {
            if k_overflow == Some(true) {
                0
            } else {
                steps
            }
        }
    };
    let steps = match &n_parse {
        Ok(n) if (1..=EUCLID_MAX_STEPS).contains(n) => *n,
        _ => {
            let steps = match &n_parse {
                Ok(n) => (*n).clamp(1, EUCLID_MAX_STEPS),
                Err(_) if n_overflow == Some(true) => 1,
                Err(_) => EUCLID_MAX_STEPS,
            };
            let written = match &n_parse {
                Ok(n) => n.to_string(),
                Err(_) => nw.clone(),
            };
            let hits = hits_for(steps);
            return format!(
                "euclid steps must be between 1 and {EUCLID_MAX_STEPS} (you wrote {written}); try euclid {hits} {steps}; the list is unchanged"
            );
        }
    };
    let k = match &k_parse {
        Ok(k) if (0..=steps).contains(k) => *k,
        _ => {
            let written = match &k_parse {
                Ok(k) => k.to_string(),
                Err(_) => kw.clone(),
            };
            let hits = hits_for(steps);
            return format!(
                "euclid hits must be between 0 and {steps} (you wrote {written}); try euclid {hits} {steps}; the list is unchanged"
            );
        }
    };
    let hits = k.clamp(0, steps);
    format!(
        "euclid hits must be between 0 and {steps} (you wrote {k}); try euclid {hits} {steps}; the list is unchanged"
    )
}

/// A note naming the word or number that kept a `grid` statement from being a whole number of
/// beats above 0, and one valid rewrite. `grid_args(args)` is None when this is called.
fn grid_argument_note(args: &[String]) -> String {
    // `grid fill 3` puts fill before the beat count: name the order and give the statement as
    // written in docs (number then fill) instead of blaming `fill` as a bad beat count. That
    // holds with extra words too (`grid fill 3 foo`), where the first word is still valid.
    if args.first().is_some_and(|word| word == "fill") {
        let rest = &args[1..];
        if let Some(n) = rest.first().and_then(|word| word.parse::<i64>().ok()) {
            if n > 0 {
                if let Some(extra) = rest.get(1) {
                    return format!(
                        "fill goes after the number of beats (write grid {n} fill), got extra word '{extra}'; the list is unchanged"
                    );
                }
                return format!(
                    "fill goes after the number of beats (write grid {n} fill, not grid fill {n}); the list is unchanged"
                );
            }
        }
        if let Some(word) = rest.first() {
            return grid_beats_note(word, " fill");
        }
    }
    let fill = args.last().is_some_and(|word| word == "fill");
    let suffix = if fill { " fill" } else { "" };
    let length = if fill { &args[..args.len() - 1] } else { args };
    match length {
        [] => unreachable!("grid fill parses as a valid grid"),
        [word] => grid_beats_note(word, suffix),
        [first, rest @ ..] => {
            if first.parse::<i64>().is_ok_and(|value| value > 0) {
                // `grid 2 fill foo` / `grid 2 fill 3`: `fill` after the number is valid, so name
                // the word that displaces it instead of blaming `fill` itself.
                let (extra, rewrite, hint) = if !fill && rest[0] == "fill" && rest.len() > 1 {
                    (
                        &rest[1],
                        "write grid 2 fill",
                        operator_pipe_hint(&format!("grid {first} fill"), &rest[1..]),
                    )
                } else if fill {
                    (
                        &rest[0],
                        "write grid 2 fill",
                        operator_pipe_hint(&format!("grid {first} fill"), rest),
                    )
                } else {
                    (
                        &rest[0],
                        "write grid 2 or grid 2 fill",
                        operator_pipe_hint(&format!("grid {first}"), rest),
                    )
                };
                format!(
                    "grid takes one number of beats and an optional fill, got extra word '{extra}' ({rewrite}){hint}; the list is unchanged"
                )
            } else {
                grid_beats_note(first, suffix)
            }
        }
    }
}

/// The note for a single `grid` beats word that is not a whole number above 0.
fn grid_beats_note(word: &str, suffix: &str) -> String {
    if let Some(n) = number_word(word).or_else(|| word.parse::<i64>().ok()) {
        if n <= 0 {
            return format!(
                "grid needs a whole number of beats above 0 (you wrote {n}); write grid 2{suffix}; the list is unchanged"
            );
        }
    }
    if let Some(negative) = integer_word_sign(word) {
        if negative {
            return format!(
                "grid needs a whole number of beats above 0 (you wrote {word}); write grid 2{suffix}; the list is unchanged"
            );
        }
        return format!(
            "grid needs a whole number of beats, {word} is too large (write grid 2{suffix}); the list is unchanged"
        );
    }
    if non_finite_number(word).is_some() {
        return format!(
            "grid needs a finite whole number of beats, got '{word}' (write grid 2{suffix}); the list is unchanged"
        );
    }
    let what = if number_word(word).is_some() {
        format!("not the word '{word}'")
    } else {
        format!("not '{word}'")
    };
    format!(
        "grid needs a whole number of beats, {what} (write grid 2{suffix}); the list is unchanged"
    )
}

/// The closest operator name by edit distance, if it is close enough to be a typo.
fn nearest(op: &str) -> Option<&'static str> {
    // Words a user reaches for that name an operator under another spelling (novice PROGRAM #1209).
    match op {
        "slower" | "faster" | "slow" | "fast" | "tempo" => return Some("stretch"),
        "reverse" | "reversed" | "backward" => return Some("backwards"),
        // 'flip' names reversing the order of the hits, which is 'mirror', not 'backwards' (novice LANGUAGE #2377).
        "flip" | "flipped" => return Some("mirror"),
        _ => {}
    }
    OPERATORS
        .iter()
        .chain(SETTINGS.iter())
        .map(|cand| (*cand, edit_distance(op, cand)))
        .filter(|(cand, d)| close_enough_to_suggest(op, cand, *d))
        .min_by_key(|(_, d)| *d)
        .map(|(c, _)| c)
}

/// The closest library pattern name by edit distance, if it is close enough to be a typo.
fn nearest_pattern(word: &str) -> Option<&'static str> {
    crate::pattern::NAMED_PATTERNS
        .iter()
        .map(|p| (p.name, edit_distance(word, p.name)))
        .filter(|(name, d)| close_enough_to_suggest(word, name, *d))
        .min_by_key(|(_, d)| *d)
        .map(|(n, _)| n)
}

/// Whether an edit distance is small enough to suggest `cand` for the unknown `word`. Two edits
/// rewrite a name of at most three characters completely (`zz`, `98` or `中文` is not a typo of
/// `ss`), so two edits need the longer of the two names to be at least four characters; one
/// edit stays a suggestion at any length (`pik` -> `pick`). Shared with the REPL command hints.
pub fn close_enough_to_suggest(word: &str, cand: &str, d: usize) -> bool {
    d <= 1 || (d == 2 && word.chars().count().max(cand.chars().count()) >= 4)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_clauses_parse_into_the_statement_arguments_are_kept() {
        let script = parse("grid 1 @ 25..50");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let s = &script.statements[0];
        assert_eq!(s.args, vec!["1"]);
        let range = s.range.as_ref().expect("range");
        assert_eq!(range.written, "25..50");
        assert_eq!(
            (range.start.value, range.start.unit),
            (25.0, RangeUnit::Percent)
        );
        assert_eq!(
            (range.end.value, range.end.unit),
            (50.0, RangeUnit::Percent)
        );
        assert!(s.from.is_none());

        let script = parse("grid 1 @25..50 from 50..75");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let s = &script.statements[0];
        assert_eq!(s.args, vec!["1"]);
        assert_eq!(s.range.as_ref().unwrap().written, "25..50");
        assert_eq!(s.from.as_ref().unwrap().written, "50..75");

        let script = parse("grid 1 @ 30s..45s");
        let range = script.statements[0].range.as_ref().unwrap();
        assert_eq!(
            (range.start.value, range.start.unit),
            (30.0, RangeUnit::Seconds)
        );
        let script = parse("grid 1 @ 16b..32b");
        let range = script.statements[0].range.as_ref().unwrap();
        assert_eq!((range.end.value, range.end.unit), (32.0, RangeUnit::Beats));

        let script = parse("pat \"x..x\" @ 25..50");
        assert_eq!(script.statements[0].args, vec!["\"x..x\""]);
        assert!(script.statements[0].range.is_some());

        // A range inside a quoted mix belongs to the inner script, not the outer statement.
        let script = parse("grid 1 | mix \"grid 1 @ 25..50\"");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        assert!(script.statements[1].range.is_none());
        let inner = mix_script(&script.statements[1].args).expect("inner script");
        assert!(inner.notes.is_empty(), "{:?}", inner.notes);
        assert_eq!(
            inner.statements[0].range.as_ref().unwrap().written,
            "25..50"
        );
    }

    #[test]
    fn bad_or_misused_ranges_drop_the_whole_statement_with_a_note() {
        for (src, expected) in [
            ("grid 1 @ 25..50..75", "range must be A..B"),
            ("grid 1 @ 25", "range must be A..B"),
            ("grid 1 @ 0..", "range must be A..B"),
            ("grid 1 @ nan..50", "range must be A..B"),
            ("grid 1 @ 25s..50b", "range edges must use the same unit"),
            ("grid 1 @ 25..50 @ 60..70", "one range per statement"),
            (
                "grid 1 @ 0..25 from 50..75 from 60..70",
                "one range per statement",
            ),
            ("grid 1 from 50..75", "from needs a range before it"),
            ("grid 1 from 50..75 @ 0..25", "from needs a range before it"),
            (
                "grid 1 @ 0..25 from 50s..75b",
                "range edges must use the same unit",
            ),
            (
                "mix \"grid 1\" @ 0..25 from 50..75",
                "put from inside the quoted script of mix",
            ),
            (
                "gain 0.5 @ 0..25 from 50..75",
                "from applies only to grid, euclid, pat, poly, pick random and pick onset",
            ),
            ("seed 7 @ 0..25", "seed takes no range"),
            ("stretch 0.5 @ 0..25", "stretch takes no range yet"),
        ] {
            let script = parse(src);
            assert!(
                script.statements.is_empty(),
                "{src}: kept {:?}",
                script.statements
            );
            assert_eq!(script.notes.len(), 1, "{src}: {:?}", script.notes);
            assert!(
                script.notes[0].contains(expected) && script.notes[0].contains("(dropped)"),
                "{src}: {:?}",
                script.notes
            );
        }
    }

    #[test]
    fn resolve_range_checks_bounds_order_and_snaps_to_the_beat() {
        let spec = |src: &str| {
            let script = parse(src);
            script
                .statements
                .first()
                .unwrap_or_else(|| panic!("parse dropped {src}: {:?}", script.notes))
                .range
                .clone()
                .unwrap()
        };
        // Click fixture: 12 s, 510 ms beat; 25% -> beat 6 = 3060, 50% -> beat 12 = 6120,
        // 75% -> beat 18 = 9180, 100% snaps to beat 24 = 12240 and clamps to 12000.
        assert_eq!(
            resolve_range(&spec("grid 1 @ 25..50"), 510.0, 12000.0).unwrap(),
            ResolvedRange {
                start_ms: 3060,
                end_ms: 6120
            }
        );
        assert_eq!(
            resolve_range(&spec("grid 1 @ 75..100"), 510.0, 12000.0).unwrap(),
            ResolvedRange {
                start_ms: 9180,
                end_ms: 12000
            }
        );
        // 24 beats at 500 ms is exactly 12 s (the 1e-9 relative tolerance accepts it).
        assert_eq!(
            resolve_range(&spec("grid 1 @ 0b..24b"), 500.0, 12000.0).unwrap(),
            ResolvedRange {
                start_ms: 0,
                end_ms: 12000
            }
        );
        // 100% snaps like any edge: the clamp keeps the track end when the nearest beat is past
        // it (25 * 500 = 12500 -> 12345), but a nearer beat inside the track wins (24 * 510 = 12240).
        assert_eq!(
            resolve_range(&spec("grid 1 @ 0..100"), 500.0, 12345.0)
                .unwrap()
                .end_ms,
            12345
        );
        assert_eq!(
            resolve_range(&spec("grid 1 @ 0..100"), 510.0, 12340.0)
                .unwrap()
                .end_ms,
            12240
        );

        for (src, expected) in [
            (
                "grid 1 @ 50..25",
                "range start is after its end (write 25..50, got 50..25)",
            ),
            (
                "grid 1 @ 25..25",
                "range is empty (write A..B with A < B, got 25..25)",
            ),
            (
                "grid 1 @ 0..0",
                "range is empty (write A..B with A < B, got 0..0)",
            ),
            ("grid 1 @ 0s..30s", "outside the track (0..24.0s)"),
            ("grid 1 @ 0..120", "outside the track (0..100%)"),
            ("grid 1 @ -1..50", "outside the track"),
        ] {
            let err = resolve_range(&spec(src), 500.0, 24000.0).unwrap_err();
            assert!(err.contains(expected), "{src}: {err}");
        }
        // Two edges that land on the same beat are an empty range after snapping.
        let err = resolve_range(&spec("grid 1 @ 24.9..25.1"), 500.0, 12000.0).unwrap_err();
        assert!(err.contains("snaps to an empty range"), "{err}");
        assert!(err.contains("beat 6 at 3000 ms"), "{err}");
        // No grid: even @ 0..100 is dropped.
        let err = resolve_range(&spec("grid 1 @ 0..100"), 0.0, 900.0).unwrap_err();
        assert!(err.contains("no beat grid"), "{err}");
        // Without a grid, beat-independent bad ranges still get their own reason, not "no beat grid".
        for (src, expected) in [
            ("grid 1 @ 0..120", "outside the track (0..100%)"),
            ("grid 1 @ 0s..30s", "outside the track (0..0.9s)"),
            ("grid 1 @ 50..25", "range start is after its end"),
            ("grid 1 @ 25..25", "range is empty"),
            ("grid 1 @ -1b..4b", "outside the track"),
        ] {
            let err = resolve_range(&spec(src), 0.0, 900.0).unwrap_err();
            assert!(err.contains(expected), "{src}: {err}");
        }
    }

    #[test]
    fn bad_from_range_reports_its_own_reason_without_a_beat_grid() {
        for (src, expected) in [
            (
                "grid 1 @ 0..50 from 0..200",
                "range 0..200 is outside the track (0..100%)",
            ),
            ("grid 1 @ 0..50 from 50..20", "range start is after its end"),
            ("grid 1 @ 0..50 from 0..0", "range is empty"),
        ] {
            let script = parse(src);
            assert!(script.notes.is_empty(), "{src}: {:?}", script.notes);
            let (edits, notes) = evaluate_with_notes(&script, 0.0, 900.0, &[]);
            assert!(edits.is_empty(), "{src}: {edits:?}");
            assert!(
                notes
                    .iter()
                    .any(|n| n.contains(expected) && n.contains("(dropped)")),
                "{src}: {notes:?}"
            );
        }
        // A bad `@` range still comes first, and a valid `from` still hits the missing grid.
        let script = parse("grid 1 @ 0..120 from 0..50");
        let (_, notes) = evaluate_with_notes(&script, 0.0, 900.0, &[]);
        assert!(
            notes
                .iter()
                .any(|n| n.contains("range 0..120 is outside the track")),
            "{notes:?}"
        );
        let script = parse("grid 1 @ 0..50 from 0..50");
        let (_, notes) = evaluate_with_notes(&script, 0.0, 900.0, &[]);
        assert!(
            notes.iter().any(|n| n.contains("no beat grid")),
            "{notes:?}"
        );
    }

    #[test]
    fn ranged_band_and_bad_ranges_still_drop_never_whole_track() {
        // A bad `from` drops the whole statement, never falling back to the whole track.
        for (src, expected) in [
            ("grid 1 @ 0..25 from 50..150", "outside the track"),
            ("grid 1 @ 0..25 from 75..50", "start is after its end"),
            ("grid 1 @ 0..25 from 0..0", "range is empty"),
        ] {
            let script = parse(src);
            assert!(script.notes.is_empty(), "{src}: {:?}", script.notes);
            let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
            assert!(edits.is_empty(), "{src}: {edits:?}");
            assert!(
                notes
                    .iter()
                    .any(|n| n.contains(expected) && n.contains("(dropped)")),
                "{src}: {notes:?}"
            );
        }
        // A ranged `band` sets an explicit per-grain override on the grains inside the range;
        // the render-wide band stays unset (docs/language.md, "band precedence").
        let script = parse("grid 1 | band 300 4000 @ 25..50");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits.len(), 24, "{notes:?}");
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(band, None);
        let halo = Band {
            low: 300.0,
            high: 4000.0,
        };
        for e in &edits {
            let inside = (3060..6120).contains(&e.place_ms);
            assert_eq!(
                e.band,
                inside.then_some(Some(halo)),
                "override at {} ms",
                e.place_ms
            );
        }
        // `band raw @` sets an explicit no-band override; a later un-ranged `band` does not undo
        // an override and sets only the render-wide default.
        let script = parse("grid 1 | band raw @ 25..50 | band 300 4000");
        let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(
            band,
            Some(Band {
                low: 300.0,
                high: 4000.0
            })
        );
        for e in &edits {
            let inside = (3060..6120).contains(&e.place_ms);
            assert_eq!(
                e.band,
                inside.then_some(None),
                "explicit raw at {} ms",
                e.place_ms
            );
        }
        // A later ranged `band` overwrites the override on its own in-range grains only.
        let script = parse("grid 1 | band 100 500 @ 25..50 | band 300 4000 @ 0..25");
        let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(band, None);
        for e in &edits {
            let want = if (3060..6120).contains(&e.place_ms) {
                Some(Some(Band {
                    low: 100.0,
                    high: 500.0,
                }))
            } else if e.place_ms < 3060 {
                Some(Some(Band {
                    low: 300.0,
                    high: 4000.0,
                }))
            } else {
                None
            };
            assert_eq!(e.band, want, "override at {} ms", e.place_ms);
        }
        // A ranged `band` selecting no grains changes nothing and says so.
        let script = parse("band 300 4000 @ 90..100 | grid 1");
        let ((edits, notes), band) = evaluate_with_band(&script, 510.0, 12000.0, &[]);
        assert_eq!(band, None);
        assert!(edits.iter().all(|e| e.band.is_none()), "{edits:?}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains("no grains start in that range, so it changes nothing")),
            "{notes:?}"
        );
        // A bad range reports its range error instead.
        let script = parse("grid 1 @ 50..25");
        let (_, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(
            notes.iter().any(|n| n.contains("start is after its end")),
            "{notes:?}"
        );
    }

    #[test]
    fn worked_example_b_from_remaps_kept_grains_and_wraps() {
        // Click fixture: 12 s, 510 ms beat. @ 0..25 is [0, 3060), from 50..75 is [6120, 9180).
        let script = parse("grid 1 @ 0..25 from 50..75");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let got: Vec<(i64, i64)> = edits
            .iter()
            .map(|e| (e.place_ms, e.source_ms.unwrap()))
            .collect();
        assert_eq!(
            got,
            vec![
                (0, 6120),
                (510, 6630),
                (1020, 7140),
                (1530, 7650),
                (2040, 8160),
                (2550, 8670),
            ]
        );

        // `from` shorter than `@` wraps the material.
        let script = parse("grid 1 @ 0..50 from 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 12);
        for e in &edits {
            assert_eq!(
                e.source_ms,
                Some(6120 + e.place_ms % 3060),
                "place {}",
                e.place_ms
            );
        }

        // `from` longer than `@` is cut at the end of `@`.
        let script = parse("grid 1 @ 0..25 from 50..100");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let got: Vec<(i64, i64)> = edits
            .iter()
            .map(|e| (e.place_ms, e.source_ms.unwrap()))
            .collect();
        assert_eq!(
            got,
            vec![
                (0, 6120),
                (510, 6630),
                (1020, 7140),
                (1530, 7650),
                (2040, 8160),
                (2550, 8670),
            ]
        );

        // Only the placement's in-range grains are remapped; untouched grains keep identity.
        let script = parse("grid 1 | pat tresillo | grid 4 @ 0..25 from 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let replaced: Vec<(i64, i64)> = edits
            .iter()
            .filter(|e| e.place_ms == 0 || e.place_ms == 2040)
            .map(|e| (e.place_ms, e.source_ms.unwrap()))
            .collect();
        assert_eq!(replaced, vec![(0, 6120), (2040, 8160)]);
        for e in edits.iter().filter(|e| e.place_ms >= 3060) {
            assert_eq!(e.source_ms, Some(e.place_ms), "place {}", e.place_ms);
        }

        // `from` applies to every material placement (euclid checked as well as grid/pat).
        let script = parse("euclid 2 4 @ 0..25 from 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(!edits.is_empty());
        for e in &edits {
            assert_eq!(e.source_ms, Some(6120 + e.place_ms));
        }
    }

    #[test]
    fn from_filled_grains_are_deterministic_and_fit_inside_from() {
        // 85 ms filled grains (slice 100 in a 510 ms window gives six 85 ms slots).
        // from 50..55 is [6120, 6630), length 510; pool = 510 - 85 + 1 = 426.
        let script = parse("slice 100 | grid 1 fill @ 0..25 from 50..55");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 36);
        for e in &edits {
            assert!(e.place_ms < 3060);
            assert_eq!(e.len_ms, 85);
            assert_eq!(e.fill_ms, Some(85));
            assert_eq!(
                e.source_ms,
                Some(6120 + (e.place_ms % 426)),
                "place {}",
                e.place_ms
            );
        }
        assert_eq!(edits[0].source_ms, Some(6120));
        let at510 = edits.iter().find(|e| e.place_ms == 510).unwrap();
        assert_eq!(at510.source_ms, Some(6204));

        // A `from` shorter than the filled grain has one possible start, C (no wrap).
        let script = parse("slice 600 | grid 1 fill @ 0..25 from 50..55");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 6);
        for e in &edits {
            assert_eq!(e.len_ms, 600);
            assert_eq!(e.fill_ms, Some(600));
            assert_eq!(e.source_ms, Some(6120), "place {}", e.place_ms);
        }
    }

    #[test]
    fn pick_random_from_draws_only_from_the_material_window() {
        // Worked example C's nine in-range draws, moved into `from 50..75` [6120, 9180).
        let script = parse("grid 1 | pat tresillo | pick random @ 25..50 from 50..75");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 36);
        let in_range: Vec<(i64, i64)> = edits
            .iter()
            .filter(|e| (3060..6120).contains(&e.place_ms))
            .map(|e| (e.place_ms, e.source_ms.unwrap()))
            .collect();
        assert_eq!(
            in_range,
            vec![
                (3060, 7135),
                (3443, 7560),
                (3825, 9019),
                (4080, 8944),
                (4463, 7987),
                (4845, 8490),
                (5100, 8033),
                (5483, 8000),
                (5865, 7019),
            ]
        );
        for e in edits.iter().filter(|e| !(3060..6120).contains(&e.place_ms)) {
            assert_eq!(e.source_ms, Some(e.place_ms), "place {}", e.place_ms);
        }

        // The filled pool is `max(1, (D - C) - len_ms + 1)`, not (D - C).
        // slice 100 | grid 1 fill makes 85 ms filled grains; from 50..55 is 510 ms long.
        let script = parse("slice 100 | grid 1 fill | pick random @ 0..25 from 50..55");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        for e in edits.iter().filter(|e| e.place_ms < 3060) {
            let src = e.source_ms.unwrap();
            assert!((6120..=6120 + 426 - 1).contains(&src), "src {src}");
        }
    }

    #[test]
    fn pick_onset_from_searches_only_inside_the_material_window() {
        let onsets = [100i64, 4000, 5500, 7000, 9000];
        let script = parse("grid 1 | pick onset @ 25..50 from 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
        assert!(notes.is_empty(), "{notes:?}");
        let source_at = |ms: i64| edits.iter().find(|e| e.place_ms == ms).unwrap().source_ms;
        assert_eq!(source_at(0), Some(0), "grain outside the range stays");
        assert_eq!(source_at(2550), Some(2550));
        for ms in [3060, 3570, 4080, 4590, 5100, 5610] {
            assert_eq!(source_at(ms), Some(7000), "grain at {ms}");
        }
        assert_eq!(source_at(6120), Some(6120));

        // A filled grain needs o + len_ms <= D (9180), not the track end.
        let onsets = [9000i64];
        let script = parse("grid 1 fill | pick onset @ 25..50 from 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
        for e in edits.iter().filter(|e| (3060..6120).contains(&e.place_ms)) {
            assert_eq!(e.source_ms, Some(e.place_ms), "place {}", e.place_ms);
        }
        assert!(
            notes
                .iter()
                .any(|n| n.contains("range 6120..9180 ms")
                    && n.contains("keep their own source times")),
            "{notes:?}"
        );

        // Onsets outside `from` are not candidates; a grain whose source is already past D keeps it.
        let onsets = [6500i64];
        let script = parse("grid 1 @ 0..25 from 75..100 | pick onset @ 0..25 from 50..55");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
        for e in &edits {
            // grid remapped 0..2550 into 9180..11730 (past D = 6630); 6500 is before that.
            assert_eq!(e.source_ms, Some(9180 + e.place_ms), "place {}", e.place_ms);
        }
        assert!(
            notes
                .iter()
                .any(|n| n.contains("range 6120..6630 ms")
                    && n.contains("keep their own source times")),
            "{notes:?}"
        );
    }

    #[test]
    fn from_takes_no_rng_draw() {
        // A placement with `from` is deterministic, so a later draw sees the same stream.
        let with_from = evaluate_with_notes(
            &parse("grid 1 @ 0..25 from 50..75 | seed 5 | pick random"),
            510.0,
            12000.0,
            &[],
        );
        let without = evaluate_with_notes(
            &parse("grid 1 @ 0..25 | seed 5 | pick random"),
            510.0,
            12000.0,
            &[],
        );
        assert!(with_from.1.is_empty(), "{:?}", with_from.1);
        assert_eq!(with_from.0, without.0);
    }

    #[test]
    fn worked_example_a_ranged_backwards_draws_only_for_selected_grains() {
        // docs/language.md worked example A, seed 0 (the default).
        let script = parse("grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 28);
        let reversed: Vec<i64> = edits
            .iter()
            .filter(|e| e.reversed)
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(reversed, vec![3443, 3825, 4463, 4845, 5100, 5865]);
        // Grains outside the range are untouched (forward).
        assert!(!edits
            .iter()
            .any(|e| e.reversed && !(3060..6120).contains(&e.place_ms)));
    }

    #[test]
    fn worked_example_c_ranged_pick_random_draws_only_selected_grains() {
        let script = parse("grid 1 | pat tresillo | pick random @ 25..50");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), 36);
        let selected: Vec<(i64, i64)> = edits
            .iter()
            .filter(|e| (3060..6120).contains(&e.place_ms))
            .map(|e| (e.place_ms, e.source_ms.unwrap()))
            .collect();
        assert_eq!(
            selected,
            vec![
                (3060, 4075),
                (3443, 4500),
                (3825, 5959),
                (4080, 5884),
                (4463, 4927),
                (4845, 5430),
                (5100, 4973),
                (5483, 4940),
                (5865, 3959),
            ]
        );
        for e in edits.iter().filter(|e| !(3060..6120).contains(&e.place_ms)) {
            assert_eq!(e.source_ms, Some(e.place_ms), "outside grain moved");
        }
    }

    #[test]
    fn worked_example_d_ranged_mirror_reflects_only_selected_grains() {
        let base = evaluate_with_notes(&parse("grid 1 | pat tresillo"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 1 | pat tresillo | mirror @ 25..50");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let pairs = [
            (3188, 3825),
            (3570, 3443),
            (3953, 3060),
            (4208, 4845),
            (4590, 4463),
            (4973, 4080),
            (5228, 5865),
            (5610, 5483),
            (5993, 5100),
        ];
        let mut expected: Vec<Edit> = base
            .iter()
            .copied()
            .filter(|e| !(3060..6120).contains(&e.place_ms))
            .collect();
        for (new_place, src) in pairs {
            let mut e = base
                .iter()
                .copied()
                .find(|e| e.place_ms == src)
                .expect("mirror source grain");
            e.place_ms = new_place;
            expected.push(e);
        }
        expected.sort_by_key(|e| e.place_ms);
        assert_eq!(edits, expected);
    }

    #[test]
    fn worked_example_e_ranged_mute_removes_only_selected_cycle_beats() {
        let base = evaluate_with_notes(&parse("grid 1 | pat tresillo"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 1 | pat tresillo | mute 1 @ 50..75");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let expected: Vec<Edit> = base
            .iter()
            .copied()
            .filter(|e| !matches!(e.place_ms, 6120 | 7140 | 8160))
            .collect();
        assert_eq!(expected.len(), 33);
        assert_eq!(edits, expected);
    }

    #[test]
    fn ranged_speed_snap_and_gain_change_only_grains_in_the_range() {
        let (edits, notes) =
            evaluate_with_notes(&parse("grid 1 | speed 0.5 @ 25..50"), 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        for e in &edits {
            let want = if (3060..6120).contains(&e.place_ms) {
                500
            } else {
                1000
            };
            assert_eq!(e.speed_milli, want, "speed at {}", e.place_ms);
        }

        let (edits, notes) = evaluate_with_notes(
            &parse("slice 100 | grid 1 | snap @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        let snapped = (100.0_f64 * 1000.0 / 510.0).round() as i64;
        for e in &edits {
            let want = if (3060..6120).contains(&e.place_ms) {
                snapped
            } else {
                1000
            };
            assert_eq!(e.speed_milli, want, "snap at {}", e.place_ms);
        }

        let (edits, notes) =
            evaluate_with_notes(&parse("grid 1 | gain 0.5 @ 25..50"), 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        for e in &edits {
            let want = if (3060..6120).contains(&e.place_ms) {
                0.5
            } else {
                1.0
            };
            assert_eq!(e.gain, want, "gain at {}", e.place_ms);
        }
    }

    #[test]
    fn ranged_slice_is_a_transform_that_keeps_env_and_never_implicit_fills() {
        // Env omitted keeps each selected grain's taper; a later placement keeps the old setting.
        let (edits, notes) = evaluate_with_notes(
            &parse("slice 100 env 20 | grid 1 | slice 250 @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        for e in &edits {
            let inside = (3060..6120).contains(&e.place_ms);
            assert_eq!(e.len_ms, if inside { 250 } else { 100 });
            assert_eq!(e.env_pct, 20);
        }
        let (edits, notes) = evaluate_with_notes(
            &parse("slice 100 env 20 | grid 1 | slice 250 env 33 @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        for e in &edits {
            let inside = (3060..6120).contains(&e.place_ms);
            assert_eq!(e.len_ms, if inside { 250 } else { 100 });
            assert_eq!(e.env_pct, if inside { 33 } else { 20 });
        }
        let (edits, notes) = evaluate_with_notes(
            &parse("grid 1 | slice 250 @ 25..50 | grid 4"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        assert!(edits.iter().all(|e| e.len_ms == 510));

        // A filled grain keeps its fill reservation while its cut length changes.
        let base = evaluate_with_notes(&parse("slice 250 | grid 1 fill"), 510.0, 12000.0, &[]).0;
        let (edits, notes) = evaluate_with_notes(
            &parse("slice 250 | grid 1 fill | slice 100 @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        for (e, b) in edits.iter().zip(&base) {
            assert_eq!(e.place_ms, b.place_ms);
            assert_eq!(e.fill_ms, b.fill_ms);
            let inside = (3060..6120).contains(&e.place_ms);
            assert_eq!(e.len_ms, if inside { 100 } else { b.len_ms });
        }

        // Chained relative `/N` uses the previous slice statement's length setting (255 ms).
        let (edits, notes) = evaluate_with_notes(
            &parse("slice 80 | grid 1 | slice /2 | slice /4 @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        for e in &edits {
            if (3060..6120).contains(&e.place_ms) {
                assert_eq!(e.len_ms, 64, "{notes:?}");
            } else {
                assert_eq!(e.len_ms, 80, "{notes:?}");
            }
        }

        // A ranged slice never triggers the implicit two-beat filled grid.
        let (edits, notes) = evaluate_with_notes(&parse("slice 250 @ 25..50"), 510.0, 12000.0, &[]);
        assert!(edits.is_empty(), "{edits:?}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains("no grains start in that range")),
            "{notes:?}"
        );
    }

    #[test]
    fn ranged_pick_onset_uses_only_onsets_inside_the_range() {
        let onsets = [100i64, 4000, 5500, 7000];
        let script = parse("grid 1 | pick onset @ 25..50");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
        assert!(notes.is_empty(), "{notes:?}");
        let source_at = |ms: i64| edits.iter().find(|e| e.place_ms == ms).unwrap().source_ms;
        assert_eq!(source_at(0), Some(0), "grain outside the range stays");
        assert_eq!(source_at(2550), Some(2550));
        assert_eq!(source_at(3060), Some(4000));
        assert_eq!(source_at(3570), Some(4000));
        assert_eq!(source_at(4080), Some(5500));
        assert_eq!(source_at(4590), Some(5500));
        assert_eq!(source_at(5100), Some(5500));
        assert_eq!(source_at(5610), Some(5610), "7000 is outside the window");
        assert_eq!(source_at(6120), Some(6120), "grain at the end edge stays");

        // A filled grain needs o + len_ms <= B: 5800 + 510 > 6120 is refused.
        let onsets = [4000i64, 5800];
        let script = parse("grid 1 fill | pick onset @ 25..50");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &onsets);
        assert!(notes.is_empty(), "{notes:?}");
        let source_at = |ms: i64| edits.iter().find(|e| e.place_ms == ms).unwrap().source_ms;
        assert_eq!(source_at(3060), Some(4000));
        assert_eq!(source_at(3570), Some(4000));
        assert_eq!(source_at(4080), Some(4080));
        assert_eq!(source_at(4590), Some(4590));
        assert_eq!(source_at(5100), Some(5100));
        assert_eq!(source_at(5610), Some(5610));
    }

    #[test]
    fn ranged_transform_selecting_no_grains_notes_and_takes_no_draw() {
        let (edits, notes) = evaluate_with_notes(
            &parse("grid 1 @ 0..25 | backwards 1 @ 75..100"),
            510.0,
            12000.0,
            &[],
        );
        assert_eq!(edits.len(), 6);
        assert!(edits.iter().all(|e| !e.reversed));
        assert!(
            notes
                .iter()
                .any(|n| n.contains("no grains start in that range")),
            "{notes:?}"
        );

        // A ranged draw selecting no grains takes no draw from the seed stream: the later
        // un-ranged draw sees the stream as if the ranged statement had not drawn at all.
        let expected = evaluate_with_notes(
            &parse("grid 1 @ 0..25 | seed 5 | pick random"),
            510.0,
            12000.0,
            &[],
        )
        .0;
        let (edits, notes) = evaluate_with_notes(
            &parse("grid 1 @ 0..25 | seed 5 | pick random @ 75..100 | pick random"),
            510.0,
            12000.0,
            &[],
        );
        assert_eq!(edits, expected);
        assert!(
            notes
                .iter()
                .any(|n| n.contains("no grains start in that range")),
            "{notes:?}"
        );

        // With no later draw, the seed warning names the drawless ranged draw.
        let (_, notes) = evaluate_with_notes(
            &parse("grid 1 @ 0..25 | seed 5 | pick random @ 75..100"),
            510.0,
            12000.0,
            &[],
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains("the later 'pick random' draws no grains")),
            "{notes:?}"
        );
    }

    #[test]
    fn ranged_grid_replaces_only_grains_inside_the_range() {
        // Click fixture: 12 s, 510 ms beat. 25..50 is [3060, 6120), 75..100 is [9180, 12000).
        // pat tresillo gives 36 grains; grid 4 @ 75..100 removes the 9 tresillo grains in
        // [9180, 12000) and adds the one grid-4 window start in range (10200).
        let script = parse("grid 1 | pat tresillo | grid 4 @ 75..100");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits.len(), 28, "{notes:?}");
        assert!(notes.is_empty(), "{notes:?}");
        let at: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert!(at.contains(&8925) && at.contains(&10200));
        assert_eq!(at.iter().filter(|&&ms| ms == 10200).count(), 1);
        assert!(!at.contains(&9180) && !at.contains(&10710));
        // Grains outside the range keep their tresillo times untouched.
        assert_eq!(at[0], 0);
        assert_eq!(at[27], 10200);
    }

    #[test]
    fn ranged_pat_places_only_its_in_range_grains_on_an_empty_list() {
        let full = evaluate_with_notes(&parse("pat tresillo"), 510.0, 12000.0, &[]).0;
        let (ranged, notes) =
            evaluate_with_notes(&parse("pat tresillo @ 25..50"), 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let expected: Vec<Edit> = full
            .into_iter()
            .filter(|e| (3060..6120).contains(&e.place_ms))
            .collect();
        assert!(!expected.is_empty());
        assert!(!expected.iter().any(|e| !(3060..6120).contains(&e.place_ms)));
        assert_eq!(ranged, expected);
    }

    #[test]
    fn ranged_placement_paints_over_earlier_grains_and_keeps_the_rest() {
        // Two adjacent/overlapping ranges paint over an earlier grid; outside grains survive.
        let full2 = evaluate_with_notes(&parse("grid 2"), 510.0, 12000.0, &[]).0;
        let full1 = evaluate_with_notes(&parse("grid 1"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 2 | grid 1 @ 25..50 | grid 4 @ 75..100");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let mut expected: Vec<Edit> = Vec::new();
        expected.extend(full2.iter().copied().filter(|e| {
            !(3060..6120).contains(&e.place_ms) && !(9180..12000).contains(&e.place_ms)
        }));
        expected.extend(
            full1
                .iter()
                .copied()
                .filter(|e| (3060..6120).contains(&e.place_ms)),
        );
        expected.extend(
            full2.iter().copied().filter(|e| {
                e.place_ms >= 9180 && e.place_ms < 12000 && e.place_ms % (4 * 510) == 0
            }),
        );
        expected.sort_by_key(|e| e.place_ms);
        assert_eq!(edits, expected);
    }

    #[test]
    fn valid_ranged_placement_with_zero_in_range_grains_still_sets_the_cycle() {
        // `grid 4 @ 7.65s..8.16s` is [7650, 8160): no 4-beat window starts there, so it places
        // nothing in range, but it still sets the cycle to 4 beats (2040 ms) for a later mute.
        let base = evaluate_with_notes(&parse("grid 2"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 2 | grid 4 @ 7.65s..8.16s");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits, base);

        let script = parse("grid 1 | grid 4 @ 7.65s..8.16s | mute 2");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let at: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        // With the 4-beat cycle, beat 2 is 510 ms into each 2040 ms window: 510, 2550, ...
        assert!(!at.contains(&510) && !at.contains(&2550) && !at.contains(&4590));
        assert!(at.contains(&1020) && at.contains(&2040) && at.contains(&3060));
    }

    #[test]
    fn ranged_mix_adds_only_in_range_grains_and_still_applies_inner_settings() {
        let full1 = evaluate_with_notes(&parse("grid 1"), 510.0, 12000.0, &[]).0;
        let (edits, notes) =
            evaluate_with_notes(&parse("mix \"grid 1\" @ 25..50"), 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let expected: Vec<Edit> = full1
            .iter()
            .copied()
            .filter(|e| (3060..6120).contains(&e.place_ms))
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(edits, expected);

        // Additive: existing grains are never removed by a ranged mix, even at the same time.
        let full2 = evaluate_with_notes(&parse("grid 2"), 510.0, 12000.0, &[]).0;
        let (edits, notes) = evaluate_with_notes(
            &parse("grid 2 | mix \"grid 1\" @ 25..50"),
            510.0,
            12000.0,
            &[],
        );
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits.len(), full2.len() + expected.len());

        // The outer range clips every inner grain, but the inner whole-mix `stretch` still
        // applies to the outer list (grid 1's 510 ms becomes 1020 ms at stretch 0.5).
        let script = parse("grid 1 | mix \"grid 4 | stretch 0.5\" @ 7.65s..8.16s");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(
            !notes.iter().any(|n| n.contains("placed no grains")),
            "{notes:?}"
        );
        let at: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert!(at.starts_with(&[0, 1020, 2040]));

        // The outer range keeps no inner grain and no inner setting changes: the mix adds
        // nothing, removes nothing and stays quiet (the inner script did place grains, so no
        // "placed no grains" note may blame it).
        let base = evaluate_with_notes(&parse("grid 1"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 1 | mix \"grid 2 @ 0s..1s\" @ 75..100");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(edits, base);
    }

    #[test]
    fn bad_range_drops_a_ranged_placement_whole_and_leaves_the_list_alone() {
        let base = evaluate_with_notes(&parse("grid 1"), 510.0, 12000.0, &[]).0;
        let script = parse("grid 1 | grid 4 @ 50..25");
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert_eq!(edits, base);
        assert!(
            notes
                .iter()
                .any(|n| n.contains("start is after its end") && n.contains("(dropped)")),
            "{notes:?}"
        );
    }

    #[test]
    fn malformed_euclid_poly_mute_stretch_and_mix_say_so() {
        for src in [
            "grid 4 | euclid x 8",
            "grid 4 | euclid 3",
            "grid 4 | euclid 3 8 xyz",
            "grid 2 | euclid 999999 1000000",
            "grid 2 | euclid 1025 1025",
            "grid 4 | poly 4 against x",
            "grid 4 | mute x",
            "grid 4 | stretch",
            "grid 4 | stretch 0",
            "grid 4 | stretch -1",
            "grid 4 | stretch x",
            "grid 4 | mix",
            "grid 4 | mix pat bembe",
            "grid 1 | mix \"grid 2 | mix \"pat bembe\"\"",
        ] {
            let notes = parse(src).notes;
            assert_eq!(notes.len(), 1, "no note for {src}: {notes:?}");
            assert!(
                notes[0].contains("(dropped)") || notes[0].contains("unchanged"),
                "{notes:?}"
            );
        }
        assert!(
            parse("grid 4 | euclid 3 8 | poly 4 against 3 | mute 2,4 | stretch 0.5")
                .notes
                .is_empty()
        );
    }

    #[test]
    fn euclid_and_poly_placements_past_the_slot_cap_are_refused_with_a_note() {
        // A 20-minute source at 120 BPM is 2400 beats. `euclid 1024 1024` is 2.4M slots and
        // `poly 1024 against 1023` is ~4.9M raw slots; both used to allocate them all. The
        // statement is refused with a note and the grid's list is unchanged.
        let total_ms = 20.0 * 60.0 * 1000.0;
        let beat_ms = 500.0;
        assert!(
            euclid_places(1024, 1024, beat_ms, total_ms, Grain::default_for(beat_ms)).is_none()
        );
        assert!(poly_places(
            &[1024, 1023],
            beat_ms,
            total_ms,
            Grain::default_for(beat_ms)
        )
        .is_none());

        let script = parse("grid 1 | euclid 1024 1024");
        let (edits, notes) = evaluate_with_notes(&script, beat_ms, total_ms, &[]);
        assert_eq!(edits.len(), 2400, "the grid's list is kept");
        assert!(
            notes.iter().any(|n| n.contains("euclid 1024 1024")
                && n.contains(&PAT_MAX_SLOTS.to_string())
                && n.contains("unchanged")),
            "{notes:?}"
        );

        let script = parse("grid 1 | poly 1024 against 1023");
        let (edits, notes) = evaluate_with_notes(&script, beat_ms, total_ms, &[]);
        assert_eq!(edits.len(), 2400, "the grid's list is kept");
        assert!(
            notes.iter().any(|n| n.contains("poly 1024 against 1023")
                && n.contains(&PAT_MAX_SLOTS.to_string())
                && n.contains("unchanged")),
            "{notes:?}"
        );
        // Normal use on the same long source stays far below the cap.
        assert!(!evaluate(&parse("grid 1 | poly 4 against 3"), beat_ms, total_ms).is_empty());
    }

    #[test]
    fn grid_placements_past_the_slot_cap_are_refused_with_a_note() {
        // 80000 one-beat windows on an 11-hour source: grid 4 fits (20000 grains), grid 1 is
        // past 65536, so it is refused and the grid 4 list is kept.
        let beat_ms = 500.0;
        let total_ms = 40_000_000.0;
        let grain = Grain::default_for(beat_ms);
        assert!(grid_starts(Some("1"), beat_ms, total_ms, grain).is_none());
        let (edits, notes) = evaluate_with_notes(&parse("grid 4 | grid 1"), beat_ms, total_ms, &[]);
        assert_eq!(edits.len(), 20_000, "the earlier grid's list is kept");
        assert!(
            notes.iter().any(|n| n.contains("grid 1")
                && n.contains(&PAT_MAX_SLOTS.to_string())
                && n.contains("unchanged")),
            "{notes:?}"
        );
    }

    #[test]
    fn euclid_three_of_eight_over_800ms_lands_on_0_300_600() {
        // beat 800 ms, n = 8: slot 100 ms. E(3, 8) hits slots 0, 3 and 6 (x..x..x.).
        let places: Vec<i64> = euclid_places(3, 8, 800.0, 800.0, Grain::default_for(800.0))
            .expect("within cap")
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(places, [0, 300, 600]);
    }

    #[test]
    fn euclid_under_identity_source_reads_each_hit_at_its_own_slot() {
        // docs/language.md worked example, one beat = 800 ms here: hits at 0, 300, 600 read the
        // source at the same times (identity source, no pick, not stretched).
        let edits =
            euclid_places(3, 8, 800.0, 800.0, Grain::default_for(800.0)).expect("within cap");
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        assert_eq!(src, [Some(0), Some(300), Some(600)]);
        assert!(edits.iter().all(|e| !e.reversed));
    }

    #[test]
    fn euclid_degenerate_arguments_give_no_edits() {
        assert!(euclid_places(0, 8, 800.0, 800.0, Grain::default_for(800.0))
            .unwrap()
            .is_empty());
        assert!(euclid_places(3, 0, 800.0, 800.0, Grain::default_for(800.0))
            .unwrap()
            .is_empty());
        assert!(euclid_places(3, 8, 0.0, 800.0, Grain::default_for(800.0))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn pat_misspelt_name_suggests_the_library_name() {
        let s = parse("grid 1 | pat tresilo");
        assert!(
            s.notes
                .iter()
                .any(|n| n.contains("did you mean 'tresillo'?")),
            "{:?}",
            s.notes
        );
    }

    #[test]
    fn pat_library_name_tiles_its_own_cycle() {
        // tresillo x..x..x. is 2 beats (its library cycle): 8 slots of 125 ms at beat 500 ms.
        // Hits at 0, 375, 750 in each cycle; two cycles fill 2000 ms.
        let places: Vec<i64> = pat_places(
            "tresillo",
            None,
            0,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.place_ms)
        .collect();
        assert_eq!(places, [0, 375, 750, 1000, 1375, 1750]);
    }

    #[test]
    fn pat_additive_meter_puts_one_hit_at_each_group_head() {
        // +2,2,2,3 is 9 slots over one beat (default cycle): slot 100 ms at beat 900 ms; heads at 0,2,4,6.
        let places: Vec<i64> = pat_places(
            "+2,2,2,3",
            None,
            0,
            None,
            900.0,
            900.0,
            Grain::default_for(900.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.place_ms)
        .collect();
        assert_eq!(places, [0, 200, 400, 600]);
    }

    #[test]
    fn pat_slot_string_takes_cyc_and_explicit_cyc_wins() {
        // x.x. over cyc 4 beats at beat 500 ms: slot 500 ms, hits at slots 0 and 2.
        let places: Vec<i64> = pat_places(
            "x.x.",
            Some(4.0),
            0,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.place_ms)
        .collect();
        assert_eq!(places, [0, 1000]);
        // The library's cycle (2 beats for tresillo) is replaced by cyc 4: 8 slots of 250 ms, hits at 0, 750, 1500.
        let tre: Vec<i64> = pat_places(
            "tresillo",
            Some(4.0),
            0,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.place_ms)
        .collect();
        assert_eq!(tre, [0, 750, 1500]);
    }

    #[test]
    fn a_short_source_with_no_beat_does_not_claim_a_slot_overflow() {
        // A source under the 1 s floor grid has beat_ms 0: pat and grid fill place nothing, and
        // the evaluator must not blame a 65536-slot cap for the missing beat; the caller names it
        // (`no beat was found in a 0.1 s source; nothing written`).
        for text in ["pat tresillo", "pat x.. acc 1e300", "grid 1 fill"] {
            let (edits, notes) = evaluate_with_notes(&parse(text), 0.0, 100.0, &[]);
            assert!(edits.is_empty(), "{text}: {edits:?}");
            assert!(
                !notes.iter().any(|n| n.contains("65536")),
                "{text}: {notes:?}"
            );
        }
    }

    #[test]
    fn a_pat_too_dense_for_the_source_is_refused_with_a_note() {
        // pat x cyc 0.00001 over 2000 ms: slot 0.005 ms -> 400000 slots. Before the cap this
        // placed them all and took minutes to render; now it says so and the list is unchanged.
        let script = parse("grid 1 | pat x cyc 0.00001");
        let (edits, notes) = evaluate_with_notes(&script, 500.0, 2000.0, &[]);
        assert_eq!(edits.len(), 4, "the grid's list is kept");
        assert!(
            notes.iter().any(|n| n.contains(
                "more than 65536 slots over this source (a longer cyc or a shorter pattern)"
            )),
            "{notes:?}"
        );
        // Just under the cap still places (a short source with a 10 ms cycle).
        assert!(pat_places(
            "x",
            Some(0.01),
            0,
            None,
            500.0,
            500.0,
            Grain::default_for(500.0)
        )
        .is_some_and(|e| e.len() == 100));
    }

    #[test]
    fn a_cycle_longer_than_the_source_keeps_its_hit_and_an_unrepresentable_one_says_so() {
        // A cycle much longer than the source still has a hit at 0 ms. The absolute 1e-9 slot
        // epsilon used to zero the slot count and report "put no hits inside this source".
        for text in ["pat x cyc 1e290", "pat x cyc 1e305"] {
            let (edits, notes) = evaluate_with_notes(&parse(text), 500.0, 8000.0, &[]);
            assert_eq!(
                edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(),
                [0],
                "{text}"
            );
            assert!(notes.is_empty(), "{text}: {notes:?}");
        }
        // `beat_ms * cyc` overflows f64: name the cycle, not the 65536-slot cap.
        let (edits, notes) =
            evaluate_with_notes(&parse("grid 2 | pat x cyc 1e306"), 500.0, 8000.0, &[]);
        assert_eq!(edits.len(), 8, "the grid's list is kept");
        assert!(
            notes.iter().any(|n| n.contains("cycle is too long")),
            "{notes:?}"
        );
        assert!(!notes.iter().any(|n| n.contains("65536")), "{notes:?}");
    }

    #[test]
    fn pat_rot_rotates_the_cycle_left_and_a_bad_rot_leaves_the_list_alone() {
        // tresillo x..x..x. (hits 0, 3, 6 of 8 slots; 125 ms each at beat 500 ms, cycle 1000 ms).
        // rot 1 moves every hit one slot left: slots 2, 5, 7 -> 250, 625, 875 in each cycle.
        let rot1 = [250, 625, 875, 1250, 1625, 1875];
        let mut got: Vec<i64> = pat_places(
            "tresillo",
            None,
            1,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.place_ms)
        .collect();
        got.sort();
        assert_eq!(got, rot1);
        // cyc and rot may come in either order and give the same list.
        let a = evaluate(&parse("grid 1 | pat tresillo rot 1 cyc 2"), 500.0, 2000.0);
        let b = evaluate(&parse("grid 1 | pat tresillo cyc 2 rot 1"), 500.0, 2000.0);
        assert_eq!(a, b);
        assert_ne!(
            a,
            evaluate(&parse("grid 1"), 500.0, 2000.0),
            "rot 1 must move the grains, not drop the statement"
        );
        assert_eq!(
            evaluate(&parse("grid 1 | pat tresillo rot 1"), 500.0, 2000.0),
            a
        );
        // A non-number, a missing value, or a repeated rot is malformed: the grid stays.
        let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
        for bad in [
            "pat tresillo rot x",
            "pat tresillo rot",
            "pat tresillo rot 1 rot 2",
        ] {
            assert_eq!(
                evaluate(&parse(&format!("grid 1 | {bad}")), 500.0, 2000.0),
                grid,
                "{bad}"
            );
        }
    }

    #[test]
    fn pat_acc_sets_each_hit_accent_by_slot_and_rotates_with_the_pattern() {
        // tresillo x..x..x. is 8 slots; acc 0,-9 cycles to [0,-9,0,-9,0,-9,0,-9]; hits 0,3,6 -> 0,-9,0.
        let accent = |rot: i64| -> Vec<i64> {
            pat_places(
                "tresillo",
                None,
                rot,
                Some("0,-9"),
                500.0,
                2000.0,
                Grain::default_for(500.0),
            )
            .unwrap()
            .iter()
            .map(|e| e.accent_db as i64)
            .collect()
        };
        assert_eq!(accent(0), [0, -9, 0, 0, -9, 0]);
        // rot 1 moves the hits to slots 2, 5, 7, and the accent map rotates with them.
        assert_eq!(accent(1), [-9, 0, 0, -9, 0, 0]);
        // The map is keyed by the hit's slot in its cycle, then cycled over the map: `x.x.` is 4
        // slots with hits at 0 and 2, so a 3-entry map gives the same [0, -3] every cycle instead
        // of drifting across the pattern boundary (four 1-beat cycles over 2000 ms = eight hits).
        let drift = pat_places(
            "x.x.",
            None,
            0,
            Some("0,-9,-3"),
            500.0,
            2000.0,
            Grain::default_for(500.0),
        )
        .unwrap()
        .iter()
        .map(|e| e.accent_db as i64)
        .collect::<Vec<_>>();
        assert_eq!(drift, [0, -3, 0, -3, 0, -3, 0, -3]);
        // A library name brings its own accent map when none is given (docs/PARAMETERS.md).
        let named = evaluate(&parse("grid 1 | pat bembe"), 500.0, 2000.0);
        assert!(named.iter().any(|e| e.accent_db != 0.0), "{named:?}");
        // A malformed map is dropped: the grid stays, as for a malformed pattern.
        let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
        assert_eq!(
            evaluate(&parse("grid 1 | pat tresillo acc x,-9"), 500.0, 2000.0),
            grid
        );
    }

    #[test]
    fn pat_acc_accepts_spaces_after_commas_and_bad_options_do_not_blame_the_pattern() {
        // `acc 3, -3` splits on the space after the comma; the list is still `3, -3`.
        let spaced = parse("grid 1 | pat tresillo acc 3, -3");
        assert!(spaced.notes.is_empty(), "{:?}", spaced.notes);
        assert_eq!(
            evaluate(&spaced, 500.0, 2000.0),
            evaluate(&parse("grid 1 | pat tresillo acc 3,-3"), 500.0, 2000.0)
        );
        // A quoted list is one word and means the same as the bare form (novice confusion with
        // `pat "x..x"`; `acc "0, -6"` must not fail on the quote characters).
        let quoted = parse("grid 1 | pat tresillo acc \"3, -3\"");
        assert!(quoted.notes.is_empty(), "{:?}", quoted.notes);
        assert_eq!(
            evaluate(&quoted, 500.0, 2000.0),
            evaluate(&parse("grid 1 | pat tresillo acc 3,-3"), 500.0, 2000.0)
        );
        // An option after a spaced acc list is still parsed as an option.
        let with_rot = parse("grid 1 | pat tresillo acc 3, -3 rot 1");
        assert_eq!(
            evaluate(&with_rot, 500.0, 2000.0),
            evaluate(
                &parse("grid 1 | pat tresillo acc 3,-3 rot 1"),
                500.0,
                2000.0
            )
        );
        // A valid pattern with a malformed option is not blamed on the pattern name.
        let bad = parse("grid 1 | pat tresillo acc x,-9");
        assert_eq!(bad.notes.len(), 1, "{:?}", bad.notes);
        assert!(
            bad.notes[0].contains("check the pat options"),
            "{:?}",
            bad.notes
        );
        assert!(
            !bad.notes[0].contains("did you mean 'tresillo'"),
            "{:?}",
            bad.notes
        );
        // The note names the option problem itself and never says the pattern was not understood.
        let cases = [
            ("grid 1 | pat bembe cyc 0", "cyc must be a finite value > 0"),
            (
                "grid 1 | pat bembe cyc 1e400",
                "must be a finite value > 0, got '1e400'",
            ),
            (
                "grid 1 | pat bembe cyc nan",
                "must be a finite value > 0, got 'nan'",
            ),
            (
                "grid 1 | pat bembe cyc abc",
                "'cyc' takes a number, got 'abc'",
            ),
            ("grid 1 | pat bembe acc \"\"", "empty accent map"),
            (
                "grid 1 | pat bembe acc 0, -6 extra",
                "\"extra\" is not a dB number",
            ),
            (
                "grid 1 | pat bembe acc 1 2",
                "entries need commas between numbers",
            ),
            (
                "grid 1 | pat tresillo rot 1 2",
                "'rot' takes one value, got extra word '2'",
            ),
            (
                "grid 1 | pat tresillo cyc 1 2",
                "'cyc' takes one value, got extra word '2'",
            ),
        ];
        for (script, reason) in cases {
            let bad = parse(script);
            assert_eq!(bad.notes.len(), 1, "{script}: {:?}", bad.notes);
            assert!(
                bad.notes[0].contains("bad pat option"),
                "{script}: {:?}",
                bad.notes
            );
            assert!(bad.notes[0].contains(reason), "{script}: {:?}", bad.notes);
            assert!(
                !bad.notes[0].contains("pattern not understood"),
                "{script}: {:?}",
                bad.notes
            );
            assert!(
                !bad.notes[0].contains("use a name like tresillo"),
                "{script}: {:?}",
                bad.notes
            );
        }
        // A malformed option token (`rot` needs a whole number) is also an option error.
        let bad = parse("grid 1 | pat tresillo rot x");
        assert_eq!(bad.notes.len(), 1, "{:?}", bad.notes);
        assert!(bad.notes[0].contains("bad pat option"), "{:?}", bad.notes);
        assert!(
            !bad.notes[0].contains("pattern not understood"),
            "{:?}",
            bad.notes
        );
    }

    #[test]
    fn pat_option_notes_name_the_first_bad_option_left_to_right() {
        // An earlier option's range or accent mistake must be named before a later option
        // problem, a later extra word, or a later glued operator.
        let cases = [
            (
                "grid 1 | pat tresillo cyc 0 rot abc",
                "cyc must be a finite value > 0, got 0",
                "got 'abc'",
            ),
            (
                "grid 1 | pat tresillo cyc -1 rot abc",
                "cyc must be a finite value > 0, got -1",
                "got 'abc'",
            ),
            (
                "grid 1 | pat tresillo acc x cyc 0",
                "\"x\" is not a dB number",
                "cyc must be",
            ),
            (
                "grid 1 | pat tresillo acc x rot abc",
                "\"x\" is not a dB number",
                "takes a whole number",
            ),
            (
                "grid 1 | pat tresillo cyc 0 extra",
                "cyc must be a finite value > 0, got 0",
                "unknown pat option",
            ),
            (
                "grid 1 | pat tresillo cyc 0 mute 1",
                "cyc must be a finite value > 0, got 0",
                "is an operator",
            ),
        ];
        for (script, expected, hidden) in cases {
            let bad = parse(script);
            assert_eq!(bad.notes.len(), 1, "{script}: {:?}", bad.notes);
            assert!(
                bad.notes[0].contains("bad pat option"),
                "{script}: {:?}",
                bad.notes
            );
            assert!(bad.notes[0].contains(expected), "{script}: {:?}", bad.notes);
            assert!(!bad.notes[0].contains(hidden), "{script}: {:?}", bad.notes);
        }
        // Valid options in either order still parse silently.
        for script in [
            "grid 1 | pat tresillo acc 0,-6 rot 1",
            "grid 1 | pat tresillo cyc 2 rot 1 acc 0,-6",
        ] {
            let ok = parse(script);
            assert!(ok.notes.is_empty(), "{script}: {:?}", ok.notes);
        }
    }

    #[test]
    fn pat_acc_uses_the_unrounded_slot_index_even_when_slots_are_sub_millisecond() {
        // `x.x.` is 4 slots; cyc 0.006 at beat 500 ms -> slot_ms 0.75 ms. Hits are slots 0, 2, 4, 6.
        // `place_ms / slot_ms` after rounding landed on slots 3 and 7 (acc -9 instead of 0).
        let edits = pat_places(
            "x.x.",
            Some(0.006),
            0,
            Some("0,-9,0,-9"),
            500.0,
            5.0,
            Grain::default_for(500.0),
        )
        .unwrap();
        assert_eq!(
            edits.iter().map(|e| e.place_ms).collect::<Vec<_>>(),
            [0, 2, 3, 5]
        );
        assert!(
            edits.iter().all(|e| e.accent_db == 0.0),
            "{:?}",
            edits.iter().map(|e| e.accent_db).collect::<Vec<_>>()
        );
    }

    #[test]
    fn pat_malformed_leaves_the_list_alone() {
        assert!(pat_places(
            "nosuch",
            None,
            0,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0)
        )
        .is_none());
        assert!(pat_places(
            "x.x.",
            Some(0.0),
            0,
            None,
            500.0,
            2000.0,
            Grain::default_for(500.0)
        )
        .is_none());
        let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
        assert_eq!(evaluate(&parse("grid 1 | pat nosuch"), 500.0, 2000.0), grid);
        assert_eq!(
            evaluate(&parse("grid 1 | pat x.x. cyc"), 500.0, 2000.0),
            grid
        );
        assert_eq!(
            evaluate(&parse("grid 1 | pat x.x. cyc -1"), 500.0, 2000.0),
            grid
        );
    }

    #[test]
    fn grid_after_a_placement_replaces_it_and_says_so() {
        // The note is raised when the grid runs, so it knows whether a list is actually there.
        let notes = |src: &str| {
            let script = parse(src);
            let (_, run) = evaluate_with_notes(&script, 500.0, 8000.0, &[]);
            script.notes.into_iter().chain(run).collect::<Vec<String>>()
        };
        let late = notes("pat tresillo | grid 1");
        assert_eq!(
            late.len(),
            1,
            "a grid after a placement must say it replaces the list"
        );
        assert!(late[0].contains("your pattern was dropped"));
        assert!(late[0].contains("grid replaces the list placed by statement 1"));
        assert!(late[0].contains("put grid first"));
        // The grid statement itself still runs (it replaces the list), so the note must not say the grid is dropped.
        assert!(!late[0].contains("(dropped)"));
        assert!(notes("grid 1 | pat tresillo").is_empty());
        assert!(notes("grid 1 | grid 2 | pat tresillo").is_empty());
        // A transform between two grids is also silent, like grid | grid: the later grid replaces
        // the whole list, so `grid 2 | pick onset | grid 3` is identical to `grid 3`.
        assert!(notes("grid 2 | pick onset | grid 3")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        // A dropped pattern placed nothing, so a grid after it has nothing to replace.
        assert!(notes("pat nosuchpattern | grid 1")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        // A mix layer is a placement too: a grid after it drops the mixed grains with the same note.
        let mixed = notes("mix \"pat tresillo\" | grid 1");
        assert_eq!(mixed.len(), 1, "{:?}", mixed);
        assert!(mixed[0].contains("your pattern was dropped"));
        assert!(mixed[0].contains("grid replaces the list placed by statement 1"));
        // A malformed mix placed nothing, so it earns no replacement note.
        assert!(notes("mix pat | grid 1")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        // The second grid replaces a grid, not the pattern, so it is silent.
        let twice = notes("pat tresillo | grid 1 | grid 2");
        assert_eq!(twice.len(), 1, "{:?}", twice);
        assert!(twice[0].contains("'grid 1' (statement 2)"));
        // A dropped grid or placement is not a replacement: only the drop note appears.
        assert!(notes("pat tresillo | grid 0")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        assert!(notes("grid 1 | euclid bad | grid 2")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        assert!(notes("grid 1 | poly bad | grid 2")
            .iter()
            .all(|n| !n.contains("grid replaces")));
        // A dropped placement between a pattern and a grid does not hide the pattern statement.
        let between = notes("pat tresillo | euclid bad | grid 1");
        assert!(between
            .iter()
            .any(|n| n.contains("grid replaces the list placed by statement 1")));
        // A placement that leaves the list empty (a zero-hit euclid, a mute that took every
        // grain, an empty or dropped mix) has no list to replace: a grid after it stays silent.
        for silent in [
            "euclid 0 8 | grid 1",
            "mix \"\" | grid 1",
            "mix \"bogus 1\" | grid 1",
            "mix \"euclid 0 8\" | grid 1",
            "pat tresillo | euclid 0 8 | grid 1",
            "pat x... | mute 1 | grid 1",
            "grid 2 | mute 1,2 | grid 1",
        ] {
            assert!(
                notes(silent).iter().all(|n| !n.contains("grid replaces")),
                "{silent}: {:?}",
                notes(silent)
            );
        }
    }

    #[test]
    fn a_grid_window_longer_than_the_source_says_so() {
        let (list, notes) = evaluate_with_notes(&parse("grid 999999"), 500.0, 10_000.0, &[]);
        assert_eq!(list.len(), 1);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("the window is longer than the source; 1 grain"),
            "{notes:?}"
        );
        let (_, calm) = evaluate_with_notes(&parse("grid 2"), 500.0, 10_000.0, &[]);
        assert!(calm.is_empty(), "{calm:?}");

        // A later placement replaces the one grain, so the stale "1 grain" must not be printed
        // beside the real grain count (novice PROGRAM #2702), but the grid's huge window is still
        // worth naming: the note is rewritten to say the later placement replaces the grid's list
        // (novice PROGRAM #2868).
        for (script, by) in [
            ("grid 999999999999 | pat tresillo", "pat"),
            ("grid 999999999999 | euclid 3 8", "euclid"),
            ("grid 999999999999 | poly 4 against 3", "poly"),
        ] {
            let (list, notes) = evaluate_with_notes(&parse(script), 500.0, 10_000.0, &[]);
            assert!(list.len() > 1, "{script}: {}", list.len());
            assert_eq!(notes.len(), 1, "{script}: {notes:?}");
            assert!(
                notes[0].contains("grid 999999999999: the window is longer than the source"),
                "{script}: {notes:?}"
            );
            assert!(
                notes[0].contains(&format!(
                    "a later {by} replaces its list, so this grid has no effect"
                )),
                "{script}: {notes:?}"
            );
            assert!(!notes[0].contains("1 grain"), "{script}: {notes:?}");
        }
        // A dropped pattern does not replace the grid: its one grain still plays, so the note stays.
        let (list, notes) = evaluate_with_notes(
            &parse("grid 999999999999 | pat nosuchpattern"),
            500.0,
            10_000.0,
            &[],
        );
        assert_eq!(list.len(), 1);
        assert_eq!(notes.len(), 1, "{notes:?}");

        // A bare `grid` replaced by a later placement must not advise writing 'grid 1' (novice #2793).
        for (script, by) in [
            ("grid | pat tresillo", "pat"),
            ("grid | euclid 3 8", "euclid"),
            ("grid | poly 4 against 3", "poly"),
            ("grid | grid 4", "grid"),
        ] {
            let (list, notes) = evaluate_with_notes(&parse(script), 500.0, 10_000.0, &[]);
            assert!(!list.is_empty(), "{script}");
            assert_eq!(notes.len(), 1, "{script}: {notes:?}");
            assert!(
                notes[0].contains(&format!(
                    "a later {by} replaces its list, so this grid has no effect"
                )),
                "{script}: {notes:?}"
            );
            assert!(!notes[0].contains("write 'grid 1'"), "{script}: {notes:?}");
        }
        // A dropped later pattern leaves the grid playing, so the original advice stays.
        let (list, notes) = evaluate_with_notes(&parse("grid | pat nosuch"), 500.0, 10_000.0, &[]);
        assert_eq!(list.len(), 10);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("write 'grid 1'"), "{notes:?}");
        // A prior long-window note is dropped and a bare grid's note tracks the placement that wins.
        let (_, notes) = evaluate_with_notes(
            &parse("grid 999999 | grid | pat tresillo"),
            500.0,
            10_000.0,
            &[],
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("a later pat replaces its list"),
            "{notes:?}"
        );
        let (_, notes) = evaluate_with_notes(&parse("grid 999999 | grid 4"), 500.0, 10_000.0, &[]);
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn a_stretch_that_piles_grains_at_zero_says_so() {
        let (list, notes) =
            evaluate_with_notes(&parse("grid 1 | stretch 999999999"), 500.0, 10_000.0, &[]);
        assert!(!list.is_empty());
        assert!(list.iter().all(|e| e.place_ms == 0));
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("pile up"), "{notes:?}");
        // One grain pushed to 0 ms reads "1 grain now starts", not "1 grain(s) ... start".
        let (_, one) = evaluate_with_notes(&parse("grid 1 | stretch 10000"), 500.0, 1000.0, &[]);
        assert_eq!(one.len(), 1, "{one:?}");
        assert!(one[0].contains("1 grain now starts at 0 ms"), "{one:?}");
        // A moderate factor keeps the grains apart and says nothing.
        let (_, calm) = evaluate_with_notes(
            &parse("grid 1 | pat xxxx | stretch 0.5"),
            500.0,
            10_000.0,
            &[],
        );
        assert!(calm.is_empty(), "{calm:?}");
        // A huge factor is named compactly, not expanded to a 301-digit literal.
        let (_, huge) = evaluate_with_notes(&parse("stretch 1e300"), 500.0, 2000.0, &[]);
        assert_eq!(huge.len(), 1, "{huge:?}");
        assert!(
            huge[0].starts_with("stretch 1e300: every start time"),
            "{huge:?}"
        );
    }

    #[test]
    fn a_stretch_that_would_pile_every_grain_names_itself_without_a_placement() {
        // Novice PROGRAM #2677: `stretch 10000` alone used to show only the missing-placement
        // refusal, with no word about the factor.
        let (list, notes) = evaluate_with_notes(&parse("stretch 10000"), 500.0, 2000.0, &[]);
        assert!(list.is_empty());
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("stretch 10000"), "{notes:?}");
        assert!(notes[0].contains("pile up"), "{notes:?}");
        // A moderate factor alone is just a missing placement, not a suspect stretch.
        let (_, calm) = evaluate_with_notes(&parse("stretch 0.5"), 500.0, 2000.0, &[]);
        assert!(calm.is_empty(), "{calm:?}");
        // A factor that leaves some of a long source apart is not flagged here either.
        let (_, long) = evaluate_with_notes(&parse("stretch 0.5"), 500.0, 24_000.0, &[]);
        assert!(long.is_empty(), "{long:?}");
        // A sub-millisecond source whose own rounded length is 0 ms (an 8-sample 0.36 ms WAV,
        // oracle edge on #2677) is not blamed on the factor, even `stretch 1`.
        for factor in ["1", "10000"] {
            let (_, tiny) =
                evaluate_with_notes(&parse(&format!("stretch {factor}")), 500.0, 0.36, &[]);
            assert!(tiny.is_empty(), "{factor}: {tiny:?}");
        }
    }

    #[test]
    fn quoted_pat_slot_string_is_the_same_pattern_and_a_bad_one_gives_a_note() {
        let bare = evaluate(&parse("grid 1 | pat x..x"), 500.0, 2000.0);
        let quoted = evaluate(&parse("grid 1 | pat \"x..x\""), 500.0, 2000.0);
        assert_eq!(bare, quoted);
        assert!(parse("grid 1 | pat \"x..x\"").notes.is_empty());
        let bad = parse("grid 1 | pat \"nosuch\"");
        assert_eq!(bad.notes.len(), 1, "a dropped pattern must say so");
        assert!(bad.notes[0].contains("pattern not understood"));
        // A bad slot string says why instead of only "pattern not understood".
        let bad_char = parse("grid 1 | pat x..xy");
        assert!(
            bad_char.notes[0].contains("'y' is not a slot character"),
            "{:?}",
            bad_char.notes
        );
        let no_hits = parse("grid 1 | pat ....");
        assert!(
            no_hits.notes[0].contains("has no hits"),
            "{:?}",
            no_hits.notes
        );
        let unclosed = parse("grid 1 | pat \"x..x");
        assert!(
            unclosed.notes[0].contains("no closing quote"),
            "{:?}",
            unclosed.notes
        );
        // An escaped trailing quote does not close the string: `\"` is a literal quote.
        let escaped = parse("grid 1 | pat \"x..x\\\"");
        assert!(
            escaped.notes[0].contains("no closing quote"),
            "{:?}",
            escaped.notes
        );
        // An escaped backslash before the closing quote keeps the string closed.
        let backslash = parse("grid 1 | pat \"x..x\\\\\"");
        assert!(
            !backslash.notes[0].contains("no closing quote"),
            "{:?}",
            backslash.notes
        );
        // An unescaped quote closes the string early, so the final quote opens a new string:
        // the pattern is unclosed, not a bad slot character for the stray inner quote.
        let early = parse("grid 1 | pat \"x..x\"x\"");
        assert!(
            early.notes[0].contains("no closing quote"),
            "{:?}",
            early.notes
        );
    }

    #[test]
    fn a_glued_operator_after_pat_is_named_instead_of_the_pattern() {
        // Novice PROGRAM #2244: `pat tresillo mute 2` is a missing `|`, not a bad pattern name.
        let glued = parse("grid 2 | pat tresillo mute 2");
        assert_eq!(glued.notes.len(), 1, "{:?}", glued.notes);
        assert!(
            glued.notes[0].contains("did you mean 'pat tresillo | mute 2'?"),
            "{:?}",
            glued.notes
        );
        let counted = parse("grid 2 | pat tresillo 3");
        assert!(
            counted.notes[0].contains("did you mean 'pat tresillo | euclid 3'?"),
            "{:?}",
            counted.notes
        );
        for (script, rewrite) in [
            (
                "grid 2 | pat tresillo cyc 2 mute 1",
                "'pat tresillo cyc 2 | mute 1'",
            ),
            (
                "grid 2 | pat tresillo rot 1 mute 1",
                "'pat tresillo rot 1 | mute 1'",
            ),
            (
                "grid 2 | pat tresillo acc 0,-6 mute 1",
                "'pat tresillo acc 0,-6 | mute 1'",
            ),
            (
                "grid 2 | pat tresillo cyc 2 snap",
                "'pat tresillo cyc 2 | snap'",
            ),
        ] {
            let glued = parse(script);
            assert_eq!(glued.notes.len(), 1, "{script}: {:?}", glued.notes);
            assert!(
                glued.notes[0].contains("is an operator, put it after '|'"),
                "{script}: {:?}",
                glued.notes
            );
            assert!(
                glued.notes[0].contains(rewrite),
                "{script}: {:?}",
                glued.notes
            );
        }
        // A real typo still gets the pattern-name hint.
        let typo = parse("grid 2 | pat tresilo");
        assert!(
            typo.notes[0].contains("did you mean 'tresillo'?"),
            "{:?}",
            typo.notes
        );
        // An option with no pattern is an ordering mistake, not a typo in a pattern name.
        for script in [
            "grid 2 | pat acc 0,-6",
            "grid 2 | pat cyc 2",
            "grid 2 | pat rot 1",
        ] {
            let opt = parse(script);
            assert_eq!(opt.notes.len(), 1, "{script}: {:?}", opt.notes);
            assert!(
                opt.notes[0]
                    .contains("pat options (cyc, rot, acc) need a pattern before them (pat SPEC "),
                "{script}: {:?}",
                opt.notes
            );
            assert!(
                !opt.notes[0].contains("did you mean"),
                "{script}: {:?}",
                opt.notes
            );
        }
    }

    #[test]
    fn a_pat_option_without_a_value_names_the_option_and_bare_pat_needs_a_pattern() {
        for (script, reason) in [
            (
                "grid 1 | pat tresillo acc",
                "'acc' needs a value (acc K1,K2,...)",
            ),
            ("grid 1 | pat tresillo cyc", "'cyc' needs a value (cyc C)"),
            ("grid 1 | pat tresillo rot", "'rot' needs a value (rot N)"),
            (
                "grid 1 | pat tresillo cyc rot 1",
                "'cyc' needs a value (cyc C)",
            ),
            (
                "grid 1 | pat tresillo rot cyc 2",
                "'rot' needs a value (rot N)",
            ),
            (
                "grid 1 | pat tresillo cyc acc 0,-6",
                "'cyc' needs a value (cyc C)",
            ),
        ] {
            let bad = parse(script);
            assert_eq!(bad.notes.len(), 1, "{script}: {:?}", bad.notes);
            assert!(bad.notes[0].contains(reason), "{script}: {:?}", bad.notes);
            assert!(
                !bad.notes[0].contains("did you mean"),
                "{script}: {:?}",
                bad.notes
            );
            // The dropped statement leaves the grid's list alone.
            assert_eq!(
                evaluate(&bad, 500.0, 2000.0),
                evaluate(&parse("grid 1"), 500.0, 2000.0)
            );
        }
        // A bare `pat` says it needs a pattern instead of only "not understood".
        let bare = parse("grid 1 | pat");
        assert_eq!(bare.notes.len(), 1, "{:?}", bare.notes);
        assert!(
            bare.notes[0].contains("pat needs a pattern (dropped)"),
            "{:?}",
            bare.notes
        );
        assert!(!bare.notes[0].contains("did you mean"), "{:?}", bare.notes);
    }

    #[test]
    fn a_final_hit_inside_a_partial_slot_is_kept() {
        // xxxx at 500 ms is 125 ms slots. Over 4100 ms slot 32 starts at 4000, inside the source:
        // 33 grains, the last at 4000 (the q plans keep the Python floor and still give 32).
        let edits = evaluate(&parse("pat \"xxxx\""), 500.0, 4100.0);
        assert_eq!(edits.len(), 33);
        assert_eq!(edits.last().map(|e| e.place_ms), Some(4000));
        // A slot that starts exactly at the end is not in the source.
        assert_eq!(evaluate(&parse("pat \"xxxx\""), 500.0, 4000.0).len(), 32);
    }

    #[test]
    fn pat_replaces_the_grid_list() {
        let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
        let pat = evaluate(&parse("grid 1 | pat tresillo"), 500.0, 2000.0);
        assert_eq!(grid.len(), 4);
        assert_eq!(pat.len(), 6);
    }

    #[test]
    fn mix_merges_a_quoted_script_into_the_list_sorted() {
        // grid 1 at 500 ms over 2000 ms: 0, 500, 1000, 1500. bembe (x.xx.x.xx.x., 4 beats = 2000 ms,
        // 12 slots of 166.67 ms): hits at 0, 333, 500, 833, 1167, 1333, 1667. Seven more grains.
        let mixed = evaluate(&parse("grid 1 | mix \"pat bembe\""), 500.0, 2000.0);
        assert_eq!(mixed.len(), 11);
        assert!(mixed.windows(2).all(|w| w[0].place_ms <= w[1].place_ms));
        let places: Vec<i64> = mixed.iter().map(|e| e.place_ms).collect();
        assert!(places.contains(&333) && places.contains(&1667));
    }

    #[test]
    fn mix_uses_the_enclosing_seed_and_refuses_nesting_and_bad_quotes() {
        // The quoted script draws from the enclosing seed: its grains are exactly those of the same script run alone.
        let direct = evaluate(&parse("seed 7 | grid 1 | pick random"), 500.0, 2000.0);
        let mixed = evaluate(
            &parse("seed 7 | grid 1 | mix \"grid 1 | pick random\""),
            500.0,
            2000.0,
        );
        assert_eq!(mixed.len(), 8);
        assert!(direct.iter().all(|e| mixed.contains(e)));
        let grid = evaluate(&parse("grid 1"), 500.0, 2000.0);
        assert_eq!(
            evaluate(
                &parse("grid 1 | mix \"mix \\\"pat tresillo\\\"\""),
                500.0,
                2000.0
            ),
            grid
        );
        // A nested mix is named as the inner one, unescaped, not as the outer statement
        // (novice PROGRAM #2271, #2630: the note pointed at the outer mix and showed \").
        let nested = parse("grid 2 | mix \"pat tresillo | mix \\\"pat bembe\\\"\"");
        assert_eq!(nested.notes.len(), 1, "{:?}", nested.notes);
        assert_eq!(
            nested.notes[0],
            "'mix \"pat bembe\"' (statement 2's inner mix, inner statement 2): the script inside mix contains another mix; a mix cannot be nested (write the inner part without mix, e.g. grid 1 | pat bembe); the list is unchanged (dropped)"
        );
        assert_eq!(evaluate(&parse("grid 1 | mix pat"), 500.0, 2000.0), grid);
        assert_eq!(
            evaluate(&parse("grid 1 | mix \"nosuch\""), 500.0, 2000.0),
            grid
        );
        // A trailing escaped quote does not close the mix script, so it is an unclosed quote,
        // not an error inside the inner statement.
        let unclosed = parse("grid 1 | mix \"grid 1\\\"");
        assert_eq!(unclosed.notes.len(), 1, "{:?}", unclosed.notes);
        assert!(
            unclosed.notes[0].contains("the script has no closing quote"),
            "{:?}",
            unclosed.notes
        );
        assert_eq!(evaluate(&unclosed, 500.0, 2000.0), grid);
        // An unescaped quote closes the mix script early, so the final quote opens a new one:
        // the script has no closing quote instead of an error inside `grid 1"x`.
        let early = parse("grid 1 | mix \"grid 1\"x\"");
        assert_eq!(early.notes.len(), 1, "{:?}", early.notes);
        assert!(
            early.notes[0].contains("the script has no closing quote"),
            "{:?}",
            early.notes
        );
        assert_eq!(evaluate(&early, 500.0, 2000.0), grid);
        // An escaped backslash before the closing quote keeps the mix closed; the inner grid
        // then names the stray backslash instead of claiming there is no closing quote.
        let backslash = parse("grid 1 | mix \"grid 1\\\\\"");
        assert!(backslash.notes.is_empty(), "{:?}", backslash.notes);
        let (_, inner_notes) = evaluate_with_notes(&backslash, 500.0, 2000.0, &[]);
        assert!(
            inner_notes
                .iter()
                .any(|n| n.contains("grid 1\\") && n.contains("grid needs a whole number")),
            "{:?}",
            inner_notes
        );
    }

    #[test]
    fn mix_past_the_merged_grain_cap_is_refused_with_a_note() {
        // 80000 beat windows on an 11-hour source: each `grid 2` layer places 40000 grains, the
        // first fits, the second would merge to 80000 past 65536, so it is refused and 40000 stay.
        let beat_ms = 500.0;
        let total_ms = 40_000_000.0;
        let (edits, notes) = evaluate_with_notes(
            &parse("mix \"grid 2\" | mix \"grid 2\""),
            beat_ms,
            total_ms,
            &[],
        );
        assert_eq!(edits.len(), 40_000);
        assert!(
            notes.iter().any(|n| n.contains("'mix' (statement 2)")
                && n.contains(&PAT_MAX_SLOTS.to_string())
                && n.contains("unchanged")),
            "{notes:?}"
        );
        // A single layer at the cap still works.
        let (one, notes) = evaluate_with_notes(&parse("mix \"grid 2\""), beat_ms, total_ms, &[]);
        assert_eq!(one.len(), 40_000);
        assert!(notes.is_empty(), "{notes:?}");
        // A refused layer's whole-mix `stretch` and `band` are not applied either: the note says
        // the list is unchanged, so its times and band must stay those of the accepted layer.
        let ((kept, notes), band) = evaluate_with_band(
            &parse("mix \"grid 2\" | mix \"grid 2 | stretch 0.5 | band 200 3000\""),
            beat_ms,
            total_ms,
            &[],
        );
        assert_eq!(kept.len(), 40_000);
        assert_eq!(
            kept[1].place_ms, 1_000,
            "stretch from the refused mix leaked"
        );
        assert_eq!(band, None, "band from the refused mix leaked");
        assert!(
            notes.iter().any(
                |n| n.contains("'mix' (statement 2)") && n.contains(&PAT_MAX_SLOTS.to_string())
            ),
            "{notes:?}"
        );
        // A dropped statement inside the refused layer still gets its note (inner numbering
        // located under the outer mix), as for any accepted mix.
        let (kept, notes) = evaluate_with_notes(
            &parse("mix \"grid 2\" | mix \"grid 2 | bogus 3\""),
            beat_ms,
            total_ms,
            &[],
        );
        assert_eq!(kept.len(), 40_000);
        assert!(
            notes.iter().any(|n| n
                == "statement 2's inner mix: 'bogus 3' (statement 2): unknown operator 'bogus' (dropped)"),
            "{notes:?}"
        );
        assert!(
            notes.iter().any(
                |n| n.contains("'mix' (statement 2)") && n.contains(&PAT_MAX_SLOTS.to_string())
            ),
            "{notes:?}"
        );
        // A refused layer's inner random draw does not use the enclosing seed: a seed before it
        // still warns, and a seed inside the refused quotes does not shadow that seed.
        let (kept, notes) = evaluate_with_notes(
            &parse("mix \"grid 2\" | seed 7 | mix \"grid 2 | pick random\""),
            beat_ms,
            total_ms,
            &[],
        );
        assert_eq!(kept.len(), 40_000);
        assert!(
            notes.iter().any(|n| n.contains("'seed 7' (statement 2)")
                && n.contains("no later operator uses the seed")),
            "{notes:?}"
        );
        let (kept, notes) = evaluate_with_notes(
            &parse("mix \"grid 2\" | seed 7 | mix \"grid 2 | seed 9 | pick random\""),
            beat_ms,
            total_ms,
            &[],
        );
        assert_eq!(kept.len(), 40_000);
        assert!(
            notes.iter().any(|n| n.contains("'seed 7' (statement 2)")
                && n.contains("no later operator uses the seed")),
            "{notes:?}"
        );
        assert!(
            !notes.iter().any(|n| n.contains("a later seed replaces it")),
            "{notes:?}"
        );
    }

    #[test]
    fn a_dropped_statement_inside_mix_is_noted_by_the_outer_script() {
        // The inner script is parsed on its own, so its note lives on `sub.notes`: carrying it is what
        // makes `mix "grid 1 | bogus 3"` say the statement was dropped instead of dropping it silently.
        let ((_, notes), _) = evaluate_with_band(
            &parse("grid 1 | mix \"grid 1 | bogus 3\""),
            500.0,
            2000.0,
            &[],
        );
        // Inner numbering is kept, but located under the outer mix (statement 2 here,
        // statement 3 in the novice's `grid 2 | pick random | mix ...`; PROGRAM #2630).
        assert_eq!(
            notes,
            ["statement 2's inner mix: 'bogus 3' (statement 2): unknown operator 'bogus' (dropped)"]
        );
        let ((_, notes), _) = evaluate_with_band(
            &parse("grid 2 | pick random | mix \"grid 1 | bogus 3\""),
            500.0,
            2000.0,
            &[],
        );
        assert_eq!(
            notes,
            ["statement 3's inner mix: 'bogus 3' (statement 2): unknown operator 'bogus' (dropped)"]
        );
        // A malformed argument inside the mix says so too, and the outer list is still the grid's.
        let ((list, notes), _) = evaluate_with_band(
            &parse("grid 1 | mix \"grid 1 | speed 0\""),
            500.0,
            2000.0,
            &[],
        );
        assert_eq!(
            list,
            evaluate(&parse("grid 1 | mix \"grid 1\""), 500.0, 2000.0)
        );
        assert_eq!(
            notes,
            [
                "statement 2's inner mix: 'speed 0' (statement 2): speed must be above 0, got 0 (e.g. speed 0.9); the speeds are unchanged (dropped)"
            ]
        );
    }

    #[test]
    fn an_empty_or_grainless_mix_says_it_changes_nothing() {
        let grid = evaluate(&parse("grid 2"), 500.0, 4000.0);
        let (edits, notes) = evaluate_with_notes(&parse("grid 2 | mix \"\""), 500.0, 4000.0, &[]);
        assert_eq!(edits, grid);
        assert_eq!(
            notes,
            [
                "'mix \"\"' (statement 2): the quoted script is empty, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")"
            ]
        );
        // A quoted script that runs but lands no grain (a rest, a mute that empties its list, a
        // pattern past the source) is named too, and the earlier list is unchanged.
        for (src, note) in [
            (
                "grid 2 | mix \"euclid 0 8\"",
                "'mix \"euclid 0 8\"' (statement 2): the quoted script placed no grains, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")",
            ),
            (
                "grid 2 | mix \"grid 1 | mute 1\"",
                "'mix \"grid 1 | mute 1\"' (statement 2): the quoted script placed no grains, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")",
            ),
            (
                "grid 2 | mix \"pat .x cyc 100\"",
                "'mix \"pat .x cyc 100\"' (statement 2): the quoted script placed no grains, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")",
            ),
        ] {
            let (edits, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert_eq!(edits, grid, "{src}");
            assert_eq!(notes, [note], "{src}");
        }
        // The inner note already explains a dropped statement or failed draw: no second note.
        let (_, dropped) =
            evaluate_with_notes(&parse("grid 2 | mix \"bogus 3\""), 500.0, 4000.0, &[]);
        assert_eq!(dropped.len(), 1, "{dropped:?}");
        assert!(
            dropped[0].contains("unknown operator 'bogus'"),
            "{dropped:?}"
        );
        // A mix that only sets the whole-mix stretch or band changes the take even though it
        // adds no grain, so it is not called a no-op.
        for src in [
            "grid 2 | mix \"stretch 4\"",
            "grid 2 | mix \"band 200 3000\"",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(notes.is_empty(), "{src}: {notes:?}");
        }
        // A multi-line script locates the note at its line.
        let file = parse("grid 2\nmix \"\"\n");
        let (_, notes) = evaluate_with_notes(&file, 500.0, 4000.0, &[]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with("'mix \"\"' (statement 2, line 2):"),
            "{notes:?}"
        );
    }

    #[test]
    fn evaluate_euclid_statements_give_sorted_edits_and_skip_bad_ones() {
        let s = parse("euclid 3 8 | euclid x 8 | euclid 3");
        let places: Vec<i64> = evaluate(&s, 800.0, 800.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(places, [0, 300, 600]);
    }

    #[test]
    fn grid_then_euclid_at_500ms_gives_the_golden_tie_rounding() {
        // `grid 1` names the beat; the euclid placements are the golden tie cases of
        // tests/reference/gk_lang_euclid_golden.tsv: 187.5 -> 188, 312.5 -> 313 (away from zero).
        let s = parse("grid 1 | euclid 3 8");
        let places: Vec<i64> = evaluate(&s, 500.0, 500.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(places, [0, 188, 375]);
        let s5 = parse("grid 1 | euclid 5 8");
        let places5: Vec<i64> = evaluate(&s5, 500.0, 500.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(places5, [0, 125, 188, 313, 375]);
    }

    #[test]
    fn pick_onset_moves_each_grain_to_the_first_onset_at_or_after_its_source_time() {
        // grid 1 at 500 ms over 2000 ms: slots 0, 500, 1000, 1500, identity source.
        // Onsets at 120, 500 and 1200: slot 0 -> 120, slot 500 -> 500 (at or after), slot 1000 -> 1200,
        // slot 1500 has no onset after it and keeps its own source time.
        let s = parse("grid 1 | pick onset");
        let edits = evaluate_with_onsets(&s, 500.0, 2000.0, &[120, 500, 1200]);
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        assert_eq!(src, [Some(120), Some(500), Some(1200), Some(1500)]);
        let places: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert_eq!(places, [0, 500, 1000, 1500]);
    }

    #[test]
    fn pick_random_is_seeded_and_repeats_for_the_same_seed() {
        let src = |s: &str| -> Vec<Option<i64>> {
            evaluate(&parse(s), 500.0, 10_000.0)
                .iter()
                .map(|e| e.source_ms)
                .collect()
        };
        let a = src("seed 7 | grid 1 | pick random");
        assert_eq!(a.len(), 20);
        assert_eq!(a, src("seed 7 | grid 1 | pick random"));
        assert_ne!(a, src("seed 8 | grid 1 | pick random"));
        assert!(a
            .iter()
            .all(|s| matches!(s, Some(v) if (0..10_000).contains(v))));
    }

    #[test]
    fn pick_random_without_a_seed_uses_seed_zero_and_is_still_repeatable() {
        let s = parse("grid 1 | pick random");
        let one = evaluate(&s, 500.0, 4000.0);
        assert_eq!(one, evaluate(&s, 500.0, 4000.0));
        assert_eq!(
            one,
            evaluate(&parse("seed 0 | grid 1 | pick random"), 500.0, 4000.0)
        );
    }

    #[test]
    fn pick_onset_without_a_list_or_onsets_changes_nothing() {
        assert!(evaluate_with_onsets(&parse("pick onset"), 500.0, 2000.0, &[100]).is_empty());
        let edits = evaluate_with_onsets(&parse("grid 1 | pick onset"), 500.0, 1000.0, &[]);
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        assert_eq!(src, [Some(0), Some(500)]);
    }

    #[test]
    fn pick_onset_with_no_detected_onsets_says_the_grains_keep_their_times() {
        let (edits, notes) = evaluate_with_notes(&parse("grid 1 | pick onset"), 500.0, 2000.0, &[]);
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        assert_eq!(src, [Some(0), Some(500), Some(1000), Some(1500)]);
        assert_eq!(
            notes,
            ["'pick onset' (statement 2): no onsets were detected in the source (silence or no sharp attacks), so the grains keep their own source times"]
        );
        // A later placement replaces the list the note described, so the note goes too.
        let (_, replaced) =
            evaluate_with_notes(&parse("grid 1 | pick onset | grid 2"), 500.0, 2000.0, &[]);
        assert!(replaced.is_empty(), "{replaced:?}");
        // Inside a mix layer the note is prefixed with the mix's statement.
        let (_, inner) = evaluate_with_notes(
            &parse("mix \"pat tresillo | pick onset\""),
            500.0,
            2000.0,
            &[],
        );
        assert_eq!(inner.len(), 1, "{inner:?}");
        assert!(
            inner[0].contains(
                "statement 1's inner mix: 'pick onset' (statement 2): no onsets were detected"
            ),
            "{inner:?}"
        );
        // With onsets present there is no note.
        let (_, quiet) = evaluate_with_notes(&parse("grid 1 | pick onset"), 500.0, 2000.0, &[120]);
        assert!(quiet.is_empty(), "{quiet:?}");
        // Before any placement the existing placement note is the only one.
        let (_, before) = evaluate_with_notes(&parse("pick onset"), 500.0, 2000.0, &[]);
        assert_eq!(before.len(), 1, "{before:?}");
        assert!(before[0].contains("no grains placed yet"), "{before:?}");
        // `pick random` re-sources every grain right after, so the "keep their own source times"
        // note from the earlier `pick onset` is stale and must not print (oracle #2845).
        let (resourced, dropped) = evaluate_with_notes(
            &parse("grid 1 | pick onset | pick random"),
            500.0,
            2000.0,
            &[],
        );
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(resourced.len(), 4);
        // A second `pick onset` leaves the grains alone again; only the later statement's note
        // is kept instead of printing the same note twice (oracle #2845).
        let (_, twice) = evaluate_with_notes(
            &parse("grid 1 | pick onset | pick onset"),
            500.0,
            2000.0,
            &[],
        );
        assert_eq!(
            twice,
            ["'pick onset' (statement 3): no onsets were detected in the source (silence or no sharp attacks), so the grains keep their own source times"]
        );
    }

    #[test]
    fn pick_onset_with_no_usable_onset_says_the_grains_keep_their_times() {
        // Filled grains must leave room before the source ends: an onset at 1999 ms cannot
        // serve any 500 ms grain of a 2000 ms source, so every grain keeps its own time.
        let (edits, notes) =
            evaluate_with_notes(&parse("grid 1 fill | pick onset"), 500.0, 2000.0, &[1999]);
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        assert_eq!(src, [Some(0), Some(500), Some(1000), Some(1500)]);
        assert_eq!(
            notes,
            ["'pick onset' (statement 2): no onset at or after any grain's source time could be used, so the grains keep their own source times"]
        );
        // A later placement replaces that list, so the note goes with it.
        let (_, replaced) = evaluate_with_notes(
            &parse("grid 1 fill | pick onset | grid 2"),
            500.0,
            2000.0,
            &[1999],
        );
        assert!(replaced.is_empty(), "{replaced:?}");
        // When any grain reaches an onset, there is no note.
        let (_, usable) =
            evaluate_with_notes(&parse("grid 1 fill | pick onset"), 500.0, 2000.0, &[1500]);
        assert!(usable.is_empty(), "{usable:?}");
        // A later `pick random` re-sources the grains, so the no-usable-onset note is stale too.
        let (_, dropped) = evaluate_with_notes(
            &parse("grid 1 fill | pick onset | pick random"),
            500.0,
            2000.0,
            &[1999],
        );
        assert!(dropped.is_empty(), "{dropped:?}");
        // A second `pick onset` keeps only the later statement's note.
        let (_, twice) = evaluate_with_notes(
            &parse("grid 1 fill | pick onset | pick onset"),
            500.0,
            2000.0,
            &[1999],
        );
        assert_eq!(
            twice,
            ["'pick onset' (statement 3): no onset at or after any grain's source time could be used, so the grains keep their own source times"]
        );
    }

    fn reversed_flags(s: &str) -> Vec<bool> {
        evaluate(&parse(s), 500.0, 10_000.0)
            .iter()
            .map(|e| e.reversed)
            .collect()
    }

    #[test]
    fn backwards_one_reverses_every_grain_and_keeps_order() {
        let edits = evaluate(&parse("grid 1 | backwards 1"), 500.0, 2000.0);
        let places: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert_eq!(places, [0, 500, 1000, 1500]);
        assert!(edits.iter().all(|e| e.reversed));
    }

    #[test]
    fn backwards_zero_reverses_no_grain() {
        assert!(reversed_flags("grid 1 | backwards 0").iter().all(|r| !r));
    }

    #[test]
    fn backwards_half_is_seeded_and_repeats_for_the_same_seed() {
        let a = reversed_flags("seed 7 | grid 1 | backwards 0.5");
        assert_eq!(a.len(), 20);
        assert_eq!(a, reversed_flags("seed 7 | grid 1 | backwards 0.5"));
        assert_ne!(a, reversed_flags("seed 8 | grid 1 | backwards 0.5"));
        assert!(a.iter().any(|r| *r) && a.iter().any(|r| !*r));
    }

    #[test]
    fn backwards_malformed_or_out_of_range_leaves_the_list_alone() {
        assert!(reversed_flags("grid 1 | backwards 1.5").iter().all(|r| !r));
        assert!(reversed_flags("grid 1 | backwards -0.1").iter().all(|r| !r));
        assert!(reversed_flags("grid 1 | backwards x").iter().all(|r| !r));
        assert!(reversed_flags("grid 1 | backwards 1 0").iter().all(|r| !r));
    }

    #[test]
    fn poly_four_against_three_divides_each_beat_and_merges() {
        let edits = evaluate(&parse("poly 4 against 3"), 500.0, 1000.0);
        let places: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        // Beat 1: 4 at 0,125,250,375 and 3 at 0,167,333; the shared 0 is one grain.
        // Beat 2 starts at 500, so the same pattern repeats there.
        assert_eq!(
            places,
            [0, 125, 167, 250, 333, 375, 500, 625, 667, 750, 833, 875]
        );
    }

    #[test]
    fn poly_cycle_starts_match_grid_beats_on_a_fractional_beat() {
        // 604.3 ms beat: 5 * 604.3 = 3021.5 and 35 * 604.3 = 21150.5 round up (3022, 21151).
        // Slot grids used to compute `60 * (604.3 / 12)` = 3021.4999999999995 -> 3021 and
        // `35 * 12 * (604.3 / 12)` = 21150.499999999996 -> 21150, so poly/euclid/pat beats
        // moved a millisecond from `grid 1`. Slot times are now `(index / slots) * cycle`.
        let total = 40.0 * 604.3;
        let places = |s: &str| -> Vec<i64> {
            evaluate(&parse(s), 604.3, total)
                .iter()
                .map(|e| e.place_ms)
                .collect()
        };
        let grid = places("grid 1");
        assert_eq!(grid[5], 3022);
        assert_eq!(grid[15], 9065);
        assert_eq!(grid[35], 21151);
        for script in [
            "poly 1 against 1",
            "poly 4 against 3",
            "poly 3 against 5",
            "euclid 3 12",
            "pat xxxxxx",
            "pat xxxxxxxx cyc 2",
        ] {
            let hits = places(script);
            for (beat, &at) in grid.iter().enumerate() {
                assert!(
                    hits.contains(&at),
                    "{script}: beat {} missing {at} ({hits:?})",
                    beat + 1
                );
            }
        }
        // `mute 1` matches the same canonical beat slots, so it removes all 40 beat starts.
        let full = places("poly 4 against 3");
        let muted = places("poly 4 against 3 | mute 1");
        assert_eq!(
            full.len() - muted.len(),
            40,
            "full {full:?} muted {muted:?}"
        );
    }

    #[test]
    fn pat_cycle_and_grid_beats_stay_on_the_grid_one_beat_product() {
        // 604.3 ms beat, a 12-slot pattern over a 3-beat cycle with a hit on slot 4 (beat 1 of
        // the cycle): beat 25 is slot 100 of the tiled grid. `(100 / 12) * (3 * 604.3)` was
        // 15107.5 -> 15108 while `grid 1`'s `25 * 604.3` is 15107.499999999998 -> 15107.
        let beat = 604.3;
        let total = 40.0 * beat;
        let places = |s: &str| -> Vec<i64> {
            evaluate(&parse(s), beat, total)
                .iter()
                .map(|e| e.place_ms)
                .collect()
        };
        let grid = places("grid 1");
        assert_eq!(grid[25], 15107);
        let pat = places("pat \"....x.......\" cyc 3");
        for (beat_idx, &at) in grid.iter().enumerate() {
            if beat_idx % 3 == 1 {
                assert!(pat.contains(&at), "beat {beat_idx} missing {at}: {pat:?}");
            }
        }
        // `grid 5` at 25 beats agrees too, and `mute 2` matches beat 2 of every 3-beat cycle
        // (slot 4, beat 25 included) so every hit is removed.
        assert_eq!(places("grid 5")[5], grid[25]);
        let muted = places("pat \"....x.......\" cyc 3 | mute 2");
        assert!(muted.is_empty(), "beat 25 not muted: {muted:?}");
    }

    #[test]
    fn poly_off_beat_ties_match_the_canonical_beat_slot_form() {
        // Beat 1002.9 ms, lcm 12: stream 3's third hit of cycle 1 is slot 20, so
        // (20 / 12) * 1002.9 = 1671.5 -> 1672. The old `(1 + 8/12) * 1002.9` gave
        // 1671.4999999999998 -> 1671, one millisecond off the mirror/mute grid.
        let edits = evaluate(&parse("poly 3 against 4"), 1002.9, 2005.8);
        let places: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert!(places.contains(&1672), "{places:?}");
        assert!(!places.contains(&1671), "{places:?}");
    }

    #[test]
    fn poly_three_streams_and_a_beat_the_source_does_not_cover() {
        let edits = evaluate(&parse("poly 2 against 2 against 3"), 500.0, 500.0);
        let places: Vec<i64> = edits.iter().map(|e| e.place_ms).collect();
        assert_eq!(places, [0, 167, 250, 333]);
        assert!(edits
            .iter()
            .all(|e| e.place_ms < 500 && e.source_ms == Some(e.place_ms)));
    }

    #[test]
    fn poly_malformed_leaves_the_list_alone() {
        // A grid list is 4 grains over 2000 ms; a bad poly statement must leave it as it is.
        let before = evaluate(&parse("grid 1"), 500.0, 2000.0).len();
        for bad in [
            "poly 4",
            "poly 4 3",
            "poly 4 x 3",
            "poly 0 against 3",
            "poly 4 against -3",
        ] {
            let script = format!("grid 1 | {bad}");
            assert_eq!(
                evaluate(&parse(&script), 500.0, 2000.0).len(),
                before,
                "{bad}"
            );
        }
    }

    #[test]
    fn a_poly_count_above_the_cap_is_refused_with_a_note() {
        // `poly 1000000007 against 3` used to build its list (and hang); the cap refuses it by name.
        let script = parse("grid 1 | poly 1000000007 against 3");
        let before = evaluate(&parse("grid 1"), 500.0, 2000.0).len();
        assert_eq!(evaluate(&script, 500.0, 2000.0).len(), before);
        assert!(script
            .notes
            .iter()
            .any(|n| n.contains(&POLY_MAX_HITS.to_string()) && n.contains("poly")));
        // The cap itself still places.
        let at_cap = format!("grid 1 | poly {POLY_MAX_HITS} against 3");
        assert!(!evaluate(&parse(&at_cap), 500.0, 2000.0).is_empty());
    }

    #[test]
    fn poly_more_streams_than_the_cap_are_dropped_with_a_note() {
        // A thousand copies of `1024` used to allocate 274 MB before dedup; the cap counts streams.
        let many = std::iter::repeat_n("1024", POLY_MAX_STREAMS + 1)
            .collect::<Vec<_>>()
            .join(" against ");
        let script = parse(&format!("grid 1 | poly {many}"));
        let before = evaluate(&parse("grid 1"), 500.0, 2000.0).len();
        assert_eq!(evaluate(&script, 500.0, 2000.0).len(), before);
        assert!(
            script
                .notes
                .iter()
                .any(|n| n.contains(&POLY_MAX_STREAMS.to_string()) && n.contains("poly")),
            "{:?}",
            script.notes
        );
        let at_cap = format!(
            "grid 1 | poly {}",
            std::iter::repeat_n("2", POLY_MAX_STREAMS)
                .collect::<Vec<_>>()
                .join(" against ")
        );
        assert!(!evaluate(&parse(&at_cap), 500.0, 2000.0).is_empty());
    }

    #[test]
    fn poly_streams_whose_lcm_overflows_are_dropped_with_a_note() {
        // Seven large streams used to panic in `lcm` (multiply overflow); the statement is
        // dropped with a note naming the combined cycle, and the previous list plays.
        let bad = "poly 1024 against 1023 against 1021 against 1019 against 1013 against 1009 against 1007";
        let script = parse(&format!("grid 1 | {bad}"));
        let before = evaluate(&parse("grid 1"), 500.0, 2000.0).len();
        assert_eq!(evaluate(&script, 500.0, 2000.0).len(), before);
        assert!(
            script
                .notes
                .iter()
                .any(|n| n.contains("combined cycle is too long") && n.contains("dropped")),
            "{:?}",
            script.notes
        );
    }

    #[test]
    fn bare_backwards_means_every_grain() {
        let flags = reversed_flags("grid 1 | backwards");
        assert!(!flags.is_empty());
        assert!(flags.iter().all(|r| *r));
        assert_eq!(flags, reversed_flags("grid 1 | backwards 1"));
    }

    #[test]
    fn bare_backwards_points_at_mirror_without_changing_the_list() {
        let (edited, notes) = evaluate_with_notes(&parse("grid 2 | backwards"), 500.0, 2000.0, &[]);
        assert!(edited.iter().all(|e| e.reversed));
        assert_eq!(
            edited,
            evaluate(&parse("grid 2 | backwards"), 500.0, 2000.0)
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains("reverses each grain's sound")
                    && n.contains("add 'mirror' to the script to reverse the order of hits")),
            "{notes:?}"
        );
        // `backwards P` names its probability and a one-grain list has no order to mirror.
        let (_, quiet) = evaluate_with_notes(&parse("grid 2 | backwards 0.5"), 500.0, 2000.0, &[]);
        assert!(quiet.is_empty(), "{quiet:?}");
        let (one, one_notes) =
            evaluate_with_notes(&parse("grid 2 | backwards"), 500.0, 1000.0, &[]);
        assert_eq!(one.len(), 1);
        assert!(
            !one_notes.iter().any(|n| n.contains("backwards")),
            "{one_notes:?}"
        );
    }

    #[test]
    fn backwards_does_not_touch_the_source_time() {
        let before: Vec<Option<i64>> = evaluate(&parse("grid 1 | pick random"), 500.0, 10_000.0)
            .iter()
            .map(|e| e.source_ms)
            .collect();
        let after: Vec<Option<i64>> = evaluate(
            &parse("grid 1 | pick random | backwards 0.5"),
            500.0,
            10_000.0,
        )
        .iter()
        .map(|e| e.source_ms)
        .collect();
        assert_eq!(before, after);
    }

    fn speeds(s: &str) -> Vec<i64> {
        evaluate(&parse(s), 500.0, 3000.0)
            .iter()
            .map(|e| e.speed_milli)
            .collect()
    }

    #[test]
    fn ss_sets_every_grain_speed_and_no_ss_leaves_one() {
        assert_eq!(speeds("grid 1 | ss 0.9"), vec![900; 6]);
        assert_eq!(
            speeds("grid 1 | speed 0.9"),
            vec![900; 6],
            "speed aliases ss"
        );
        assert_eq!(
            speeds("grid 1 | speed fast"),
            vec![1000; 6],
            "malformed speed leaves alone"
        );
    }

    #[test]
    fn ss_malformed_or_non_positive_leaves_the_speed_alone() {
        for bad in [
            "ss",
            "ss fast",
            "ss 0",
            "ss -1",
            "ss 0.0001",
            "ss 1 2",
            "ss inf",
        ] {
            assert_eq!(speeds(&format!("grid 1 | {bad}")), vec![1000; 6], "{bad}");
        }
    }

    #[test]
    fn snap_speed_is_grain_length_over_its_slot_and_keeps_the_places() {
        // tresillo at 500 ms: 8 slots of 125 ms. A 250 ms grain squeezes into a slot at speed 2.
        assert_eq!(
            speeds("grid 1 | slice 250 | pat tresillo | snap")[..3],
            [2000, 2000, 2000]
        );
        // a 250 ms grid grain in its 500 ms window: speed 0.5.
        assert_eq!(speeds("slice 250 | grid 1 | snap"), vec![500; 6]);
        let plain = evaluate(&parse("slice 250 | grid 1"), 500.0, 3000.0);
        let snapped = evaluate(&parse("slice 250 | grid 1 | snap"), 500.0, 3000.0);
        assert_eq!(
            plain.iter().map(|e| e.place_ms).collect::<Vec<_>>(),
            snapped.iter().map(|e| e.place_ms).collect::<Vec<_>>()
        );
    }

    #[test]
    fn snap_with_an_argument_or_no_list_cycle_leaves_speed_alone() {
        assert_eq!(speeds("slice 250 | grid 1 | snap 1"), vec![1000; 6]);
        assert_eq!(speeds("slice 250 | grid 1 | snap fast"), vec![1000; 6]);
        assert_eq!(evaluate(&parse("snap"), 500.0, 3000.0), Vec::new());
    }

    #[test]
    fn ss_does_not_move_the_grains() {
        let plain = evaluate(&parse("grid 1"), 500.0, 3000.0);
        let fast = evaluate(&parse("grid 1 | ss 2"), 500.0, 3000.0);
        let strip = |v: &[Edit]| {
            v.iter()
                .map(|e| (e.place_ms, e.source_ms))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&plain), strip(&fast));
    }

    #[test]
    fn stretch_half_doubles_every_placement_and_two_halves_them() {
        // grid 1 at 500 ms over 3000 ms: starts 0, 500, ..., 2500.
        assert_eq!(
            places("grid 1 | stretch 0.5", 3000.0),
            vec![0, 1000, 2000, 3000, 4000, 5000]
        );
        assert_eq!(
            places("grid 1 | stretch 2", 3000.0),
            vec![0, 250, 500, 750, 1000, 1250]
        );
    }

    #[test]
    fn stretch_rounds_once_after_the_placements_the_docs_worked_example() {
        // grid 1 | slice /2 | euclid 3 8 | stretch 0.5 over one window: 0, 188 (187.5 rounds up), 375
        // before stretch; 0, 376, 750 after.
        assert_eq!(
            places("grid 1 | euclid 3 8 | stretch 0.5", 500.0),
            vec![0, 376, 750]
        );
    }

    #[test]
    fn stretch_commutes_with_the_other_statements_and_repeats_multiply() {
        assert_eq!(
            evaluate(&parse("grid 1 | stretch 0.5 | ss 0.9"), 500.0, 3000.0),
            evaluate(&parse("grid 1 | ss 0.9 | stretch 0.5"), 500.0, 3000.0),
        );
        assert_eq!(
            places("grid 1 | stretch 2 | stretch 2", 3000.0),
            places("grid 1 | stretch 4", 3000.0),
        );
    }

    #[test]
    fn a_stretch_product_that_overflows_is_unchanged_with_a_note() {
        // `grid 1 | stretch 1e308 | stretch 1e308` used to make mix.stretch inf, report
        // "stretch inf" and pile every grain at 0; the second statement is dropped with a note.
        let script = parse("grid 1 | stretch 1e308 | stretch 1e308");
        let (list, notes) = evaluate_with_notes(&script, 500.0, 3000.0, &[]);
        assert_eq!(
            list,
            evaluate(&parse("grid 1 | stretch 1e308"), 500.0, 3000.0)
        );
        assert!(
            notes.iter().any(|n| n.contains("stretch 1e308")
                && n.contains("not finite")
                && n.contains("unchanged")),
            "{notes:?}"
        );
        assert!(
            !notes.iter().any(|n| n.contains("stretch inf")),
            "{notes:?}"
        );
    }

    #[test]
    fn stretch_inside_mix_is_whole_mix_and_malformed_leaves_the_list_alone() {
        assert_eq!(
            places("mix \"grid 1 | stretch 2\"", 3000.0),
            vec![0, 250, 500, 750, 1000, 1250]
        );
        for bad in [
            "stretch",
            "stretch fast",
            "stretch 0",
            "stretch -1",
            "stretch 0.5 2",
        ] {
            assert_eq!(
                places(&format!("grid 1 | {bad}"), 3000.0),
                places("grid 1", 3000.0),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_tiny_positive_stretch_is_a_factor_not_a_malformed_ratio() {
        // PROGRAM #1778: 0.0001 is positive, so it must not be called "not a ratio": it stretches
        // (the renderer's too-small refusal is gk-cli's job), and it raises no bad-argument note.
        let script = parse("grid 2 | stretch 0.0001");
        assert!(script.notes.is_empty(), "{:?}", script.notes);
        let (list, notes) = evaluate_with_notes(&script, 500.0, 3000.0, &[]);
        // grid 2 over 3000 ms starts at 0, 1000, 2000; / 0.0001 gives 0, 10^7, 2 * 10^7 ms:
        // the exact factor spreads them, nothing piles at 0, and no note is raised.
        let starts: Vec<i64> = list.iter().map(|e| e.place_ms).collect();
        assert_eq!(starts, [0, 10_000_000, 20_000_000]);
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn speed_below_half_a_thousandth_says_why_it_did_nothing() {
        // `ss` is stored in thousandths, so 0.0001 rounds to 0: the note names the rounding, not
        // a malformed argument.
        let script = parse("grid 2 | ss 0.0001");
        assert!(
            script.notes[0].contains("rounds to 0 thousandths"),
            "{:?}",
            script.notes
        );
        assert!(parse("grid 2 | ss 0.0005").notes.is_empty());
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn overflowing_slice_length_parses_and_overflowing_env_names_the_range() {
        let big = "999999999999999999999999999999";
        assert_eq!(
            parse_slice(&args(&[big]), 500.0),
            Some(Grain {
                len_ms: i64::MAX,
                env_pct: 8
            })
        );
        for (text, expected) in [
            (
                format!("slice 250 env {big}"),
                format!(
                    "'slice 250 env {big}' (statement 1): env is 0-50; you wrote {big} (try env 8); the slice is unchanged (dropped)"
                ),
            ),
            (
                format!("slice 250 env -{big}"),
                format!(
                    "'slice 250 env -{big}' (statement 1): env is 0-50; you wrote -{big} (try env 8); the slice is unchanged (dropped)"
                ),
            ),
            (
                format!("slice 250 env {big}%"),
                format!(
                    "'slice 250 env {big}%' (statement 1): env is 0-50; you wrote {big} (try env 8); the slice is unchanged (dropped)"
                ),
            ),
            (
                format!("slice 250 env {big} %"),
                format!(
                    "'slice 250 env {big} %' (statement 1): env is 0-50; you wrote {big} (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged (dropped)"
                ),
            ),
        ] {
            let s = parse(&text);
            assert_eq!(s.statements.len(), 0, "{text}");
            assert_eq!(s.notes, [expected], "{text}");
        }
    }

    #[test]
    fn unusable_relative_slice_lengths_name_what_is_wrong() {
        let big = "999999999999999999999999999999";
        let cases = [
            (
                format!("slice /{big}"),
                format!(
                    "'slice /{big}' (statement 1): slice /N is shorter than 1 ms, you wrote /{big} (try slice /4); the slice is unchanged (dropped)"
                ),
            ),
            (
                "slice /0".to_string(),
                "'slice /0' (statement 1): slice /N needs N above 0, not 0 (try slice /4); the slice is unchanged (dropped)".to_string(),
            ),
            (
                format!("slice /-{big}"),
                format!(
                    "'slice /-{big}' (statement 1): slice /N needs N above 0, not -{big} (try slice /4); the slice is unchanged (dropped)"
                ),
            ),
            (
                "slice /abc".to_string(),
                "'slice /abc' (statement 1): slice /N needs N as a positive whole number, not 'abc' (try slice /4); the slice is unchanged (dropped)".to_string(),
            ),
            (
                "slice /2001".to_string(),
                "'slice /2001' (statement 1): slice /N is shorter than 1 ms, you wrote /2001 (try slice /4); the slice is unchanged (dropped)".to_string(),
            ),
            (
                "slice *0".to_string(),
                "'slice *0' (statement 1): slice *N needs N above 0, not 0 (try slice *4); the slice is unchanged (dropped)".to_string(),
            ),
            (
                "slice *abc".to_string(),
                "'slice *abc' (statement 1): slice *N needs N as a positive whole number, not 'abc' (try slice *4); the slice is unchanged (dropped)".to_string(),
            ),
        ];
        for (text, expected) in cases {
            let s = parse(&text);
            assert_eq!(s.statements.len(), 0, "{text}");
            assert_eq!(s.notes, [expected], "{text}");
        }
        // The grid after the dropped slice still runs.
        let s = parse("slice /0 | grid 2");
        assert_eq!(s.statements.len(), 1);
        assert_eq!(s.notes.len(), 1);
    }

    #[test]
    fn a_relative_slice_too_tiny_at_the_real_beat_says_so_and_does_nothing() {
        // Parse validates `/N` with a dummy 1000 ms unit, so `/1021`..`/2000` survive parsing.
        // At the fixture's 510 ms beat they round to 0 ms and used to be silently ignored.
        let script = parse("slice /1021 | grid 1");
        assert!(
            script.notes.is_empty(),
            "parse accepts it: {:?}",
            script.notes
        );
        assert_eq!(script.statements.len(), 2);
        let (edits, notes) = evaluate_with_notes(&script, 510.0, 12000.0, &[]);
        assert_eq!(
            notes,
            ["'slice /1021' (statement 1): slice /N is shorter than 1 ms, you wrote /1021 (try slice /4); the slice is unchanged (dropped)"]
        );
        // The grid still runs with the default grain length, as for a parse-time dropped slice.
        assert_eq!(edits, evaluate(&parse("grid 1"), 510.0, 12000.0));

        // A slice alone is dropped, so it does not trigger the implicit filled grid.
        let (alone, alone_notes) = evaluate_with_notes(&parse("slice /1500"), 510.0, 12000.0, &[]);
        assert!(alone.is_empty());
        assert_eq!(alone_notes.len(), 1);

        // `/1020` is 0.5 ms at 510 ms and rounds to 1 ms; it stays silent and sets that length.
        let (rounded, rounded_notes) =
            evaluate_with_notes(&parse("slice /1020 | grid 1"), 510.0, 12000.0, &[]);
        assert!(rounded_notes.is_empty(), "{rounded_notes:?}");
        assert_eq!(
            rounded,
            evaluate(&parse("slice 1 | grid 1"), 510.0, 12000.0)
        );
    }

    #[test]
    fn slice_forms_parse_to_ms_beat_fractions_and_env() {
        // one beat is 500 ms here.
        assert_eq!(
            parse_slice(&args(&["250"]), 500.0),
            Some(Grain {
                len_ms: 250,
                env_pct: 8
            })
        );
        assert_eq!(
            parse_slice(&args(&["250ms"]), 500.0),
            Some(Grain {
                len_ms: 250,
                env_pct: 8
            })
        );
        assert_eq!(
            parse_slice(&args(&["/2"]), 500.0),
            Some(Grain {
                len_ms: 250,
                env_pct: 8
            })
        );
        assert_eq!(
            parse_slice(&args(&["*2"]), 500.0),
            Some(Grain {
                len_ms: 1000,
                env_pct: 8
            })
        );
        assert_eq!(
            parse_slice(&args(&["400", "env", "12%"]), 500.0),
            Some(Grain {
                len_ms: 400,
                env_pct: 12
            })
        );
        assert_eq!(
            parse_slice(&args(&["/4", "env", "0"]), 500.0),
            Some(Grain {
                len_ms: 125,
                env_pct: 0
            })
        );
    }

    #[test]
    fn slice_malformed_or_non_positive_keeps_the_setting() {
        for bad in [
            &["0"][..],
            &["/0"],
            &["*-1"],
            &["x"],
            &["250", "env"],
            &["250", "env", "51"],
            &["250", "env", "101"],
            &["250", "loud", "3"],
        ] {
            assert_eq!(parse_slice(&args(bad), 500.0), None, "{bad:?}");
        }
        // the grid after a bad slice keeps the default one-beat grain.
        let edits = evaluate(&parse("slice 0 | grid 2"), 500.0, 1000.0);
        assert_eq!(edits.len(), 1);
        assert_eq!((edits[0].len_ms, edits[0].env_pct), (500, 8));
    }

    #[test]
    fn slice_sets_grain_length_for_grids_and_placements_after_it() {
        let edits = evaluate(&parse("slice /2 env 0 | grid 2"), 500.0, 2000.0);
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().all(|e| e.len_ms == 250 && e.env_pct == 0));
        let hits = evaluate(&parse("slice 100 | euclid 3 8"), 500.0, 500.0);
        assert!(hits.iter().all(|e| e.len_ms == 100 && e.env_pct == 8));
        assert_eq!(hits.len(), 3);
    }

    #[test]
    fn grid_alone_puts_one_beat_grains_at_each_window_start() {
        // grid 2 at 500 ms: windows of 1000 ms over 2000 ms -> starts 0 and 1000.
        let places: Vec<i64> = evaluate(&parse("grid 2"), 500.0, 2000.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(places, [0, 1000]);
        // default N is 2; grid 1 gives one grain per beat.
        let dflt: Vec<i64> = evaluate(&parse("grid"), 500.0, 2000.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(dflt, [0, 1000]);
        let per_beat: Vec<i64> = evaluate(&parse("grid 1"), 500.0, 1500.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(per_beat, [0, 500, 1000]);
        // The bare form says what it means (novice PROGRAM #2548): same bytes as `grid 2`, plus a note.
        let (_, notes) = evaluate_with_notes(&parse("grid"), 500.0, 2000.0, &[]);
        assert_eq!(
            notes,
            ["'grid' with no number is 'grid 2' (two beats per window); write 'grid 1' for one grain per beat"]
        );
        let (_, explicit) = evaluate_with_notes(&parse("grid 2"), 500.0, 2000.0, &[]);
        assert!(explicit.is_empty(), "{explicit:?}");
        // Omitting the number with `fill` uses the two-beat default too, but keeps `fill`:
        // `grid fill` is `grid 2 fill`, not `grid 2`, and must say so (the render differs once
        // `slice` is shorter than a beat).
        let (filled_edits, filled_notes) =
            evaluate_with_notes(&parse("grid fill"), 500.0, 2000.0, &[]);
        assert!(!filled_edits.is_empty());
        assert_eq!(
            filled_notes,
            ["'grid fill' with no number is 'grid 2 fill' (a filled two-beat window); write 'grid 1 fill' for one window per beat"]
        );
        // A later replacement rewrites the fill note with the fill form too.
        let (_, replaced_notes) =
            evaluate_with_notes(&parse("grid fill | pat tresillo"), 500.0, 2000.0, &[]);
        assert_eq!(
            replaced_notes,
            ["'grid fill' with no number is 'grid 2 fill' (a filled two-beat window); a later pat replaces its list, so this grid has no effect"]
        );
        // With a short slice, `grid fill` and `grid 2 fill` match and `grid 2` does not.
        assert_eq!(
            evaluate(&parse("slice /3 | grid fill"), 500.0, 2000.0),
            evaluate(&parse("slice /3 | grid 2 fill"), 500.0, 2000.0)
        );
        assert_ne!(
            evaluate(&parse("slice /3 | grid fill"), 500.0, 2000.0),
            evaluate(&parse("slice /3 | grid 2"), 500.0, 2000.0)
        );
    }

    #[test]
    fn fill_uses_short_grains_without_leaving_a_tail_gap() {
        let edits = evaluate(&parse("slice /3 | grid 1 fill"), 500.0, 1100.0);
        let edges: Vec<_> = edits
            .iter()
            .map(|grain| (grain.place_ms, grain.place_ms + grain.len_ms))
            .collect();
        assert_eq!(
            edges,
            [
                (0, 167),
                (167, 333),
                (333, 500),
                (500, 667),
                (667, 833),
                (833, 1000),
                (1000, 1100)
            ]
        );
    }

    #[test]
    fn consecutive_slices_compose_and_use_a_filled_grid_by_default() {
        let edits = evaluate(&parse("slice /3 env 24 | slice *2"), 500.0, 1000.0);
        let lengths: Vec<_> = edits
            .iter()
            .map(|grain| (grain.place_ms, grain.len_ms))
            .collect();
        assert_eq!(lengths, [(0, 333), (333, 334), (667, 333)]);
        assert!(edits.iter().all(|grain| grain.env_pct == 24));
        let long = evaluate(&parse("slice *2 | grid 1 fill"), 500.0, 2000.0);
        assert_eq!(
            long.iter().map(|grain| grain.place_ms).collect::<Vec<_>>(),
            [0, 1000]
        );
    }

    #[test]
    fn fill_keeps_explicit_pattern_rests_and_bounds_the_number_of_grains() {
        let edits = evaluate(&parse("slice /4 | grid 1 fill | pat x..."), 500.0, 1500.0);
        assert_eq!(
            edits.iter().map(|grain| grain.place_ms).collect::<Vec<_>>(),
            [0, 500, 1000]
        );
        let (large, notes) = evaluate_with_notes(
            &parse("slice 1 | grid 1 fill"),
            500.0,
            (PAT_MAX_SLOTS + 1) as f64,
            &[],
        );
        assert!(large.is_empty());
        assert!(notes
            .iter()
            .any(|note| note.contains("filled grid exceeds")));
    }

    #[test]
    fn filled_grains_pick_source_positions_that_fit_the_whole_cut() {
        for script in [
            "seed 7 | slice /3 | grid 1 fill | pick random",
            "slice /3 | grid 1 fill | pick onset",
        ] {
            let edits = evaluate_with_onsets(&parse(script), 500.0, 1000.0, &[45, 995]);
            assert!(edits
                .iter()
                .all(|grain| { grain.source_ms.unwrap() + grain.len_ms <= 1000 }));
        }
    }

    #[test]
    fn grid_bad_or_zero_n_gives_no_grains_and_a_later_placement_replaces_the_list() {
        assert!(evaluate(&parse("grid 0"), 500.0, 2000.0).is_empty());
        assert!(evaluate(&parse("grid x"), 500.0, 2000.0).is_empty());
        // a malformed grid does not clear an earlier placement
        let kept: Vec<i64> = evaluate(&parse("grid 1 | euclid 3 8 | grid x"), 500.0, 500.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(kept, [0, 188, 375]);
        // euclid replaces the grid list, it does not add to it
        let replaced: Vec<i64> = evaluate(&parse("grid 1 | euclid 3 8"), 500.0, 500.0)
            .iter()
            .map(|e| e.place_ms)
            .collect();
        assert_eq!(replaced, [0, 188, 375]);
    }

    #[test]
    fn one_line_pipes_split_statements() {
        let s = parse("grid 2 | pick random | stretch 0.9");
        let ops: Vec<&str> = s.statements.iter().map(|x| x.op.as_str()).collect();
        assert_eq!(ops, ["grid", "pick", "stretch"]);
        assert_eq!(s.statements[1].args, ["random"]);
        assert!(s.notes.is_empty());
    }

    #[test]
    fn streaming_statements_match_split_statements() {
        // `parse` streams statements as slices of the input instead of building a `Vec` of
        // `String`s first; the stream must split exactly like `split_statements`.
        for src in [
            "",
            "\n",
            "a|b",
            "a|",
            "|a",
            "a||b",
            "a # c | d\nb",
            "mix \"a | mix \\\"b | c\\\"\" | grid 2",
            "a\\|b",
            "a|\r\nb\r\n",
            "grid 1\n# comment\npat tresillo\n",
            "  |  \n\t| x ",
            "é|ü # ö\nñ",
        ] {
            let normalized = normalize_newlines(src);
            let streamed: Vec<(usize, String)> = statements_lf(&normalized)
                .map(|(line, text)| (line, text.to_string()))
                .collect();
            assert_eq!(streamed, split_statements(src), "src={src:?}");
            assert_eq!(
                has_statements(src),
                !split_statements(src).is_empty(),
                "src={src:?}"
            );
        }
    }

    #[test]
    fn cr_and_crlf_line_endings_separate_statements_and_end_comments() {
        // Windows (CRLF) and classic Mac (lone CR) scripts must parse like LF scripts; `str::lines`
        // alone left a CR-only file as one statement, so a `#` comment swallowed the rest.
        let lf = parse("grid 1\n# comment\npat tresillo\n");
        for variant in [
            parse("grid 1\r\n# comment\r\npat tresillo\r\n"),
            parse("grid 1\r# comment\rpat tresillo\r"),
        ] {
            assert_eq!(variant.statements, lf.statements);
            assert_eq!(variant.notes, lf.notes);
        }
        let cr_only = parse("badop\rpat tresillo\r");
        assert_eq!(cr_only.statements.len(), 1);
        assert_eq!(cr_only.statements[0].op, "pat");
        assert!(cr_only.notes[0].contains("'badop'"));
        // A lone CR still marks a multi-line file, so notes name the line.
        let noted = parse("badop\rgrid 1\r");
        assert!(noted.notes[0].contains("line 1"), "{:?}", noted.notes);
        assert_eq!(noted.statements.len(), 1);
    }

    #[test]
    fn semicolon_is_not_a_separator_and_is_named() {
        // `grid 2` is valid, so blaming it (the old note) was misleading: say what is wrong.
        let s = parse("grid 2; pat tresillo");
        assert!(s.statements.is_empty());
        assert_eq!(
            s.notes,
            ["'grid 2; pat tresillo' (statement 1): ';' is not a separator (dropped); separate statements with | or a newline"]
        );
        let seed = parse("seed 7; grid 2");
        assert!(seed.statements.is_empty());
        assert!(seed.notes[0].contains("';' is not a separator"));
        // An escaped quote inside a quoted string does not close it: a `;` after the real
        // closing quote is still outside quotes and named as the separator.
        let escaped = parse("pat \"x\\\"x\"; grid 2");
        assert!(escaped.statements.is_empty());
        assert!(
            escaped.notes[0].contains("';' is not a separator"),
            "{:?}",
            escaped.notes
        );
        // A `;` inside a quoted slot string is data (a rest), not a separator.
        let quoted = parse("grid 1 | mix \"pat bembe | stretch 2\"");
        assert!(quoted.notes.is_empty());
        assert_eq!(quoted.statements.len(), 2);
        // The same after an escaped quote inside the quoted argument: still one string, data.
        let quoted_after_escape = parse("grid 1 | mix \"pat \\\"x;x\\\"\"");
        assert!(
            quoted_after_escape.notes.is_empty(),
            "{:?}",
            quoted_after_escape.notes
        );
        assert_eq!(quoted_after_escape.statements.len(), 2);
    }

    #[test]
    fn quoted_semicolon_is_data() {
        // Quoted arguments (`mix` scripts, slot strings) may hold a `;`: it is data there.
        let s = parse("grid 1 | mix \"pat x;x\"");
        assert!(s.statements.iter().any(|x| x.op == "mix"), "{:?}", s.notes);
        assert!(!s.notes.iter().any(|n| n.contains("not a separator")));
    }

    #[test]
    fn file_lines_and_comments() {
        let s = parse("seed 42 # the seed\ngrid 1\n# nothing here\neuclid 3 8\n");
        assert_eq!(s.statements.len(), 3);
        assert_eq!(s.statements[0].op, "seed");
        assert_eq!(s.statements[2].line, 4);
    }

    #[test]
    fn quoted_mix_keeps_its_pipe_and_is_one_word() {
        let s = parse("grid 1 | pat tresillo | mix \"pat bembe | stretch 2\"");
        assert_eq!(s.statements.len(), 3);
        assert_eq!(s.statements[2].op, "mix");
        assert_eq!(s.statements[2].args, ["\"pat bembe | stretch 2\""]);
    }

    #[test]
    fn unknown_operator_is_dropped_with_a_typo_hint() {
        let s = parse("grid 1 | eucld 3 8 | stretch 0.5");
        assert_eq!(s.statements.len(), 2);
        assert_eq!(
            s.notes,
            [
                "'eucld 3 8' (statement 2): unknown operator 'eucld' (dropped); did you mean 'euclid'?"
            ]
        );
    }

    #[test]
    fn unknown_operator_without_a_near_name_has_no_hint() {
        let s = parse("frobnicate 9");
        assert!(s.statements.is_empty());
        assert_eq!(
            s.notes,
            ["'frobnicate 9' (statement 1): unknown operator 'frobnicate' (dropped)"]
        );
    }

    #[test]
    fn a_malformed_slice_says_so_and_the_slice_stays() {
        let s = parse("grid 1 | slice 250% | slice 0 | slice 250 env 200 | slice 250 | slice /4");
        assert_eq!(s.statements.len(), 3, "grid, slice 250, slice /4 run");
        assert_eq!(s.notes.len(), 3);
        assert!(s.notes[0].starts_with("'slice 250%' (statement 2): slice takes a length"));
        assert!(s.notes[0].ends_with("the slice is unchanged (dropped)"));
        assert!(s.notes[1].starts_with(
            "'slice 0' (statement 3): slice length must be above 0, not 0 (e.g. slice 250)"
        ));
        assert!(s.notes[1].ends_with("the slice is unchanged (dropped)"));
        assert!(s.notes[2].starts_with(
            "'slice 250 env 200' (statement 4): env is 0-50; you wrote 200 (try env 8)"
        ));
        assert!(s.notes[2].ends_with("the slice is unchanged (dropped)"));
        // The note names the range and the value for a bad env (novice LANGUAGE #2813).
        let s = parse("grid 1 | slice 250 env 80");
        assert_eq!(
            s.notes,
            ["'slice 250 env 80' (statement 2): env is 0-50; you wrote 80 (try env 8); the slice is unchanged (dropped)"]
        );
        // Words after a complete slice statement are a missing `|`, not a bad length (#2812).
        for (script, statement, example) in [
            (
                "slice /2 grid 2",
                "'slice /2 grid 2' (statement 1)",
                "slice /2 | grid 2",
            ),
            (
                "slice /2 env 40 grid 2",
                "'slice /2 env 40 grid 2' (statement 1)",
                "slice /2 env 40 | grid 2",
            ),
            (
                "slice /2 speed 0.8",
                "'slice /2 speed 0.8' (statement 1)",
                "slice /2 | speed 0.8",
            ),
        ] {
            let s = parse(script);
            assert!(s.statements.is_empty(), "{script}");
            assert_eq!(s.notes.len(), 1, "{script}: {:?}", s.notes);
            assert!(s.notes[0].starts_with(statement), "{script}: {:?}", s.notes);
            assert!(
                s.notes[0].contains("separate statements with '|' or a newline"),
                "{script}: {:?}",
                s.notes
            );
            assert!(
                s.notes[0].contains(&format!("e.g. '{example}'")),
                "{script}: {:?}",
                s.notes
            );
            assert!(s.glued_placement, "{script}");
        }
        // A seed before the dropped statement does not blame the seed (#2816, the bot prepends one).
        let seeded = parse("seed 10445 | slice /2 grid 2");
        let (_, dropped_notes) = evaluate_with_notes(&seeded, 500.0, 2000.0, &[]);
        assert!(
            dropped_notes.iter().all(|n| !n.contains("seed 10445")),
            "{dropped_notes:?}"
        );
        // A suffix with a space says to attach it; an extra non-operator word keeps the form note.
        let s = parse("slice 250 ms | grid 2");
        assert!(
            s.notes[0].contains("write the 'ms' suffix attached: slice 250ms"),
            "{:?}",
            s.notes
        );
        let s = parse("slice 250 env 12 % | grid 2");
        assert!(
            s.notes[0].contains("write the '%' suffix attached: env 12%"),
            "{:?}",
            s.notes
        );
        // An out-of-range env with a spaced % names the value and the range first.
        let s = parse("slice 250 env 80 % | grid 2");
        assert!(
            s.notes[0].contains("env is 0-50; you wrote 80 (try env 8%)"),
            "{:?}",
            s.notes
        );
        for script in ["slice 250 foo | grid 2", "slice /2 40 | grid 2"] {
            let s = parse(script);
            assert!(
                s.notes[0].contains("slice takes a length in ms"),
                "{script}: {:?}",
                s.notes
            );
            assert!(
                !s.notes[0].contains("separate statements"),
                "{script}: {:?}",
                s.notes
            );
        }
    }

    #[test]
    fn slice_extra_words_are_named() {
        let s = parse("grid 2 | slice 250 foo");
        assert_eq!(
            s.notes,
            ["'slice 250 foo' (statement 2): slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8), got extra word 'foo' (write slice 250); the slice is unchanged (dropped)"]
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        let s = parse("grid 2 | slice /2 40");
        assert_eq!(
            s.notes,
            ["'slice /2 40' (statement 2): slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8), got extra word '40' (write slice /2); the slice is unchanged (dropped)"]
        );
        let s = parse("grid 2 | slice 250 env 8 foo");
        assert_eq!(
            s.notes,
            ["'slice 250 env 8 foo' (statement 2): slice takes a length in ms (slice 250), or /N or *N beats (slice /4), with an optional env PCT 0-50 (slice 250 env 8), got extra word 'foo' (write slice 250 env 8); the slice is unchanged (dropped)"]
        );
        let s = parse("slice abc foo");
        assert_eq!(
            s.notes,
            ["'slice abc foo' (statement 1): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)"]
        );
        let s = parse("slice 250 env abc foo");
        assert_eq!(
            s.notes,
            ["'slice 250 env abc foo' (statement 1): env takes a whole number 0-50, got 'abc' (try env 8); the slice is unchanged (dropped)"]
        );
    }

    #[test]
    fn a_bare_or_unknown_pick_or_slice_says_so() {
        // Found by probing odd scripts (porter 2026-12-10): these were silent no-ops.
        let s = parse("grid 1 | pick | pick 0 | pick random 2 | pick onset 3 | slice");
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(s.notes.len(), 5, "{:?}", s.notes);
        assert!(s.notes[0].starts_with("'pick' (statement 2): pick takes random or onset"));
        assert!(s.notes[1].starts_with("'pick 0' (statement 3): pick takes random or onset"));
        assert!(s.notes[2].starts_with(
            "'pick random 2' (statement 4): pick random takes no argument, got '2' (write pick random)"
        ));
        assert!(s.notes[3].starts_with(
            "'pick onset 3' (statement 5): pick onset takes no argument, got '3' (write pick onset)"
        ));
        assert!(s.notes[4].starts_with("'slice' (statement 6): slice takes a length"));
        assert_eq!(
            parse("pick foo").notes,
            ["'pick foo' (statement 1): pick takes random or onset, got 'foo' (pick random); the source positions are unchanged (dropped)"]
        );
        assert_eq!(
            parse("pick abc def").notes,
            ["'pick abc def' (statement 1): pick takes random or onset, got 'abc' (pick random); the source positions are unchanged (dropped)"]
        );
        // A malformed slice was already before the grid in `slice 0 | grid 1`; do not tell the
        // writer to move it when the argument is what stopped it.
        for script in ["slice 0 | grid 1", "pat x | slice 0", "grid 1 | slice"] {
            let s = parse(script);
            assert!(
                s.notes.iter().all(|n| !n.contains("put slice before grid")),
                "{script}: {:?}",
                s.notes
            );
        }
        assert!(parse("grid 1 | pick random | pick onset").notes.is_empty());
    }

    #[test]
    fn a_seed_after_every_operator_says_it_changes_nothing() {
        let (_, notes) =
            evaluate_with_notes(&parse("grid 2 | pick random | seed 7"), 500.0, 4000.0, &[]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("'seed 7' (statement 3) comes after every operator"),
            "{notes:?}"
        );
        // At the start it is quiet: it is the take's seed.
        let (_, quiet) =
            evaluate_with_notes(&parse("seed 7 | grid 2 | pick random"), 500.0, 4000.0, &[]);
        assert!(quiet.is_empty(), "{quiet:?}");
        // Alone (statement 1, nothing before it) it must not blame ordering or tell the user to
        // move it to the start it is already at; the problem is there is no placing operator
        // after it (novice PROGRAM #2621).
        let (_, alone) = evaluate_with_notes(&parse("seed 7"), 500.0, 4000.0, &[]);
        assert_eq!(alone.len(), 1, "{alone:?}");
        assert!(alone[0].contains("changes nothing on its own"), "{alone:?}");
        assert!(
            !alone[0].contains("comes after every operator"),
            "{alone:?}"
        );
        assert!(!alone[0].contains("move it to the start"), "{alone:?}");
        // A later statement that is only settings also leaves it with no operator after it.
        let (_, settings_only) = evaluate_with_notes(&parse("seed 7 | seed 9"), 500.0, 4000.0, &[]);
        assert_eq!(settings_only.len(), 2, "{settings_only:?}");
        assert!(
            settings_only[0].contains("changes nothing on its own"),
            "{settings_only:?}"
        );
        assert!(
            !settings_only[0].contains("comes after every operator"),
            "{settings_only:?}"
        );
        // A later operator that places nothing (an empty or dropped mix, a zero-hit euclid) does
        // not make the seed take effect, so the seed still gets its note. A later placement or
        // random transform that works keeps it quiet.
        for src in [
            "grid 1 | seed 7 | mix \"\"",
            "grid 1 | seed 7 | mix \"bogus 3\"",
            "grid 1 | seed 7 | euclid 0 8",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(
                notes.iter().any(|n| n.contains("'seed 7' (statement 2)")
                    && n.contains("no later operator uses the seed")),
                "{src}: {notes:?}"
            );
        }
        // A later draw on an empty list (or with no whole ms to pick from) takes no draw, so the
        // seed before it still warns and names the draw instead of staying quiet on syntax alone.
        for (src, draw) in [
            ("euclid 0 8 | seed 7 | pick random", "pick random"),
            ("euclid 0 8 | seed 7 | backwards", "backwards"),
            ("euclid 0 8 | seed 7 | backwards 0.5", "backwards 0.5"),
            ("grid 1 | seed 7 | euclid 0 8 | pick random", "pick random"),
            // A mix layer's inner draw that finds no grains is named too, including when the
            // layer later places grains without ever drawing (`pick random | grid 1`).
            (
                "grid 1 | seed 7 | mix \"euclid 0 8 | pick random\"",
                "pick random",
            ),
            (
                "grid 1 | seed 7 | mix \"euclid 0 8 | backwards 0.5\"",
                "backwards 0.5",
            ),
            (
                "grid 1 | seed 7 | mix \"pick random | grid 1\"",
                "pick random",
            ),
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(
                notes.iter().any(|n| n.contains("'seed 7' (statement 2)")
                    && n.contains(&format!("the later '{draw}' draws no grains"))),
                "{src}: {notes:?}"
            );
        }
        let (_, tiny) =
            evaluate_with_notes(&parse("grid 1 | seed 7 | pick random"), 500.0, 0.5, &[]);
        assert!(
            tiny.iter().any(|n| n.contains("'seed 7' (statement 2)")
                && n.contains("the later 'pick random' draws no grains")),
            "{tiny:?}"
        );
        // A mix whose inner draw runs uses the seed even if its final grains are muted away or a
        // later outer seed follows; the later seed does not shadow that real use.
        for src in [
            "grid 1 | seed 7 | mix \"grid 1 | backwards 0.5 | mute 1 2 3 4 5 6 7 8\"",
            "grid 1 | seed 7 | mix \"grid 1 | backwards 0.5 | mute 1 2 3 4 5 6 7 8\" | seed 9 | grid 1",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(
                !notes.iter().any(|n| n.contains("'seed 7'")),
                "{src}: {notes:?}"
            );
        }
        for src in [
            "grid 1 | seed 7 | mix \"grid 1\"",
            "grid 1 | seed 7 | pick random",
            "grid 1 | seed 7 | pat tresillo",
            "grid 1 | seed 7 | mix \"grid 1 | pick random | seed 9\"",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(
                !notes.iter().any(|n| n.contains("'seed 7'")),
                "{src}: {notes:?}"
            );
        }
        // A later seed replaces the earlier one before any operator uses it, at top level or
        // inside a later mix's quotes: the shadowed seed changes nothing and says so.
        for src in [
            "grid 1 | seed 7 | seed 9 | pick random",
            "grid 1 | seed 7 | mix \"grid 1 | seed 9 | pick random\"",
            "grid 1 | seed 7 | mix \"euclid 0 8 | pick random | seed 9 | grid 1\"",
            "grid 1 | seed 7 | mix \"euclid 0 8 | backwards | seed 9 | grid 1\"",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert!(
                notes.iter().any(|n| n.contains("'seed 7' (statement 2)")
                    && n.contains("a later seed replaces it before any operator uses it")),
                "{src}: {notes:?}"
            );
        }
    }

    #[test]
    fn a_slice_after_a_placement_says_it_changes_nothing() {
        let (_, notes) = evaluate_with_notes(&parse("grid 2 | slice 400"), 500.0, 4000.0, &[]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("'slice 400' (statement 2) comes after grid"),
            "{notes:?}"
        );
        // Before the placement it is the setting: quiet.
        let (_, quiet) = evaluate_with_notes(&parse("slice 400 | grid 2"), 500.0, 4000.0, &[]);
        assert!(quiet.is_empty(), "{quiet:?}");
        // Two slices in a row are the chaining form (`/2` of the previous length), not a misplaced
        // setting; a chained slice before the placement is a setting too: both are quiet.
        let (_, chained) =
            evaluate_with_notes(&parse("slice 250 | slice /2 | grid 1"), 500.0, 2000.0, &[]);
        assert!(chained.is_empty(), "{chained:?}");
        // A slice before a later placement shapes that placement; the earlier grid is replaced
        // silently, so the slice is not misplaced and the render matches the leading-slice form.
        let (between, consumed) =
            evaluate_with_notes(&parse("grid 1 | slice 100 | grid 2"), 500.0, 4000.0, &[]);
        assert!(consumed.is_empty(), "{consumed:?}");
        assert_eq!(
            between,
            evaluate(&parse("slice 100 | grid 2"), 500.0, 4000.0)
        );
        // A later statement that looks like a placement but places no grains (`euclid 0 8`, a mix
        // whose inner script is dropped or empty) does not consume the slice, so the position
        // note still prints: the bytes are exactly the earlier grid.
        for src in [
            "grid 2 | slice 400 | mix \"bogus 3\"",
            "grid 2 | slice 400 | mix \"\"",
            "grid 2 | slice 400 | mix \"seed 7\"",
        ] {
            let (edits, notes) = evaluate_with_notes(&parse(src), 500.0, 4000.0, &[]);
            assert_eq!(edits, evaluate(&parse("grid 2"), 500.0, 4000.0), "{src}");
            assert!(
                notes
                    .iter()
                    .any(|n| n.contains("'slice 400' (statement 2) comes after grid")),
                "{src}: {notes:?}"
            );
        }
        // A zero-hit euclid is a real placement that empties the list: the slice shaped no grain,
        // so it still earns the position note.
        let (empty, notes) = evaluate_with_notes(
            &parse("grid 2 | slice 400 | euclid 0 8"),
            500.0,
            4000.0,
            &[],
        );
        assert!(empty.is_empty(), "{empty:?}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains("'slice 400' (statement 2) comes after grid")),
            "{notes:?}"
        );
        // A clamped slice before a later placement that places nothing prints only the position
        // note and the empty mix's no-op note (no contradictory "plays to the source's end").
        let (_, clamped) = evaluate_with_notes(
            &parse("grid 2 | slice 999999 | mix \"\""),
            500.0,
            4000.0,
            &[],
        );
        assert_eq!(clamped.len(), 2, "{clamped:?}");
        assert!(
            clamped[0].contains("the quoted script is empty"),
            "{clamped:?}"
        );
        assert!(clamped[1].contains("comes after grid"), "{clamped:?}");
        assert!(
            !clamped[1].contains("longer than the source"),
            "{clamped:?}"
        );
    }

    #[test]
    fn evaluator_notes_count_dropped_statements_and_slice_names_the_surviving_placement() {
        // A dropped statement is still a written statement: runtime notes must number later
        // statements as written (`bogus 3 | grid 1 | seed 7` has seed 7 as statement 3).
        let (_, notes) =
            evaluate_with_notes(&parse("bogus 3 | grid 1 | slice 250"), 500.0, 4000.0, &[]);
        assert!(
            notes
                .iter()
                .any(|n| n.contains("'slice 250' (statement 3) comes after grid")),
            "{notes:?}"
        );
        let (_, notes) =
            evaluate_with_notes(&parse("grid 1 | bogus 3 | seed 7"), 500.0, 4000.0, &[]);
        assert!(
            notes.iter().any(|n| n.contains("'seed 7' (statement 3)")),
            "{notes:?}"
        );
        let (_, notes) =
            evaluate_with_notes(&parse("bogus 3 | pick random | grid 1"), 500.0, 4000.0, &[]);
        assert!(
            notes
                .iter()
                .any(|n| n.contains("'pick random' (statement 2)")),
            "{notes:?}"
        );
        // The slice-after note names the placement whose list actually plays, not the first one:
        // a later pat replaces grid, and a later grid replaces pat.
        let (_, notes) = evaluate_with_notes(
            &parse("grid 2 | pat tresillo | slice 250"),
            500.0,
            4000.0,
            &[],
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("'slice 250' (statement 3) comes after pat")
                && notes[0].contains("does not change pat's grains"),
            "{notes:?}"
        );
        let (_, notes) = evaluate_with_notes(
            &parse("pat tresillo | grid 2 | slice 250"),
            500.0,
            4000.0,
            &[],
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains("'slice 250' (statement 3) comes after grid")),
            "{notes:?}"
        );
        let (_, notes) = evaluate_with_notes(
            &parse("grid 1 | pat tresillo | mix \"pat bembe\" | slice 250"),
            500.0,
            4000.0,
            &[],
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains("'slice 250' (statement 4) comes after pat")),
            "{notes:?}"
        );
        // A mix as the only placement still names mix.
        let (_, notes) = evaluate_with_notes(
            &parse("mix \"pat tresillo\" | slice 250"),
            500.0,
            4000.0,
            &[],
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("'slice 250' (statement 2) comes after mix"),
            "{notes:?}"
        );
    }

    #[test]
    fn a_grain_transform_before_a_placement_says_it_changes_nothing() {
        // A grain transform applies to the list built so far. Written before any placement the
        // list is empty, so the statement used to be dropped silently while the later placement
        // filled the list; name the statement and where it belongs.
        for (script, written) in [
            ("pick random | grid 1", "pick random"),
            ("pick onset | grid 1", "pick onset"),
            ("backwards | grid 1", "backwards"),
            ("backwards 0.3 | grid 1", "backwards 0.3"),
            ("speed 0.9 | grid 1", "speed 0.9"),
            ("ss 0.9 | grid 1", "ss 0.9"),
            ("gain 0.5 | grid 1", "gain 0.5"),
            ("mirror | grid 1", "mirror"),
            ("snap | grid 1", "snap"),
        ] {
            let (edits, notes) = evaluate_with_notes(&parse(script), 500.0, 2000.0, &[]);
            assert!(!edits.is_empty(), "{script} still places grains");
            assert_eq!(notes.len(), 1, "one note for `{script}`: {notes:?}");
            assert!(
                notes[0].contains(&format!(
                    "'{written}' (statement 1): no grains placed yet, so it changes nothing; put it after a placement"
                )),
                "{notes:?}"
            );
        }
        // After a placement each transform is the normal quiet operation (with a probability so
        // bare `backwards`'s sound-vs-order hint does not add a second note).
        for script in [
            "grid 1 | pick random",
            "grid 1 | pick onset",
            "grid 1 | backwards 0.5",
            "grid 1 | speed 0.9",
            "grid 1 | gain 0.5",
            "grid 1 | mirror",
            "grid 1 | snap",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(script), 500.0, 2000.0, &[120]);
            assert!(notes.is_empty(), "`{script}`: {notes:?}");
        }
        // A transform between two placements is replaced by the later placement; that documented
        // silence (`grid 2 | pick onset | grid 3` is byte-identical to `grid 3`) stays quiet.
        let (_, between) =
            evaluate_with_notes(&parse("grid 2 | pick onset | grid 3"), 500.0, 2000.0, &[]);
        assert!(between.is_empty(), "{between:?}");
        // Inside a validated mix script the note names the inner mix statement.
        let (_, inner) =
            evaluate_with_notes(&parse("mix \"gain 0.5 | pat bembe\""), 500.0, 2000.0, &[]);
        assert_eq!(inner.len(), 1, "{inner:?}");
        assert!(
            inner[0].contains(
                "statement 1's inner mix: 'gain 0.5' (statement 1): no grains placed yet"
            ),
            "{inner:?}"
        );
    }

    #[test]
    fn mirror_and_snap_after_mix_only_say_there_is_no_window() {
        // A mix layer adds grains but does not set the window; without a placement outside the
        // quotes `mirror` and `snap` have nothing to reflect or snap to. They used to leave the
        // list alone silently; name the statement and where the placement belongs.
        for (script, written) in [
            ("mix \"pat x.x.\" | mirror", "mirror"),
            ("mix \"pat x.x.\" | snap", "snap"),
        ] {
            let plain = evaluate(&parse("mix \"pat x.x.\""), 500.0, 2000.0);
            let (edits, notes) = evaluate_with_notes(&parse(script), 500.0, 2000.0, &[]);
            assert_eq!(edits, plain, "`{script}` still leaves the list alone");
            assert_eq!(notes.len(), 1, "one note for `{script}`: {notes:?}");
            assert!(
                notes[0].contains(&format!(
                    "'{written}' (statement 2): no window outside mix, so it changes nothing"
                )),
                "{notes:?}"
            );
        }
        // A placement outside the quotes sets the window, so both apply and stay quiet.
        for script in [
            "grid 1 | mix \"pat x.x.\" | mirror",
            "grid 1 | mix \"pat x.x.\" | snap",
        ] {
            let (_, notes) = evaluate_with_notes(&parse(script), 500.0, 2000.0, &[]);
            assert!(notes.is_empty(), "`{script}`: {notes:?}");
        }
        // Inside the quotes the layer's own placement sets its window, so both work quietly.
        for script in ["mix \"pat x.x. | mirror\"", "mix \"pat x.x. | snap\""] {
            let (_, notes) = evaluate_with_notes(&parse(script), 500.0, 2000.0, &[]);
            assert!(notes.is_empty(), "`{script}`: {notes:?}");
        }
    }

    #[test]
    fn slice_before_mix_reaches_the_layer_and_slice_after_mix_says_it_changes_nothing() {
        // `slice` is a setting for later statements, and a mix layer's placements are later
        // statements: the layer inherits the enclosing grain length and taper.
        let mixed = evaluate(&parse("slice 200 | grid 1 | mix \"grid 1\""), 500.0, 2000.0);
        assert_eq!(mixed.len(), 8);
        assert!(mixed.iter().all(|e| e.len_ms == 200), "{mixed:?}");
        // A slice inside the quoted script overrides it for that layer only.
        let split = evaluate(
            &parse("slice 200 | grid 1 | mix \"slice 300 | grid 1\""),
            500.0,
            2000.0,
        );
        assert_eq!(split.iter().filter(|e| e.len_ms == 200).count(), 4);
        assert_eq!(split.iter().filter(|e| e.len_ms == 300).count(), 4);
        // A slice after a mix with no placement before it fixes no grains: say so instead of
        // silently doing nothing (a mix is a placement for this warning).
        let (_, notes) = evaluate_with_notes(
            &parse("mix \"pat tresillo\" | slice 200"),
            500.0,
            2000.0,
            &[],
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("'slice 200' (statement 2) comes after mix"),
            "{notes:?}"
        );
        let (_, quiet) = evaluate_with_notes(
            &parse("slice 200 | mix \"pat tresillo\""),
            500.0,
            2000.0,
            &[],
        );
        assert!(quiet.is_empty(), "{quiet:?}");
    }

    #[test]
    fn a_slice_only_mix_quote_adds_nothing_and_keeps_top_level_slice_fill() {
        // Oracle answer (b), 2026-12-22: a mix adds the quoted script's placements; slice is not
        // a placement, so a slice-only inner script fills no implicit grid.
        let (grid, grid_notes) = evaluate_with_notes(&parse("grid 2"), 500.0, 2000.0, &[]);
        let (with_mix, notes) =
            evaluate_with_notes(&parse("grid 2 | mix \"slice 100\""), 500.0, 2000.0, &[]);
        assert_eq!(with_mix, grid, "the slice-only mix must add no edits");
        assert!(grid_notes.is_empty(), "{grid_notes:?}");
        assert_eq!(
            notes,
            ["'mix \"slice 100\"' (statement 2): the quoted script placed no grains, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix \"pat tresillo\")"],
            "{notes:?}"
        );
        let (alone, alone_notes) =
            evaluate_with_notes(&parse("mix \"slice 100\""), 500.0, 2000.0, &[]);
        assert!(alone.is_empty(), "{alone:?}");
        assert_eq!(alone_notes.len(), 1, "{alone_notes:?}");
        assert!(
            alone_notes[0].contains("the quoted script placed no grains"),
            "{alone_notes:?}"
        );
        // Top-level `slice` still fills the implicit two-beat grid.
        let filled = evaluate(&parse("slice 100"), 500.0, 2000.0);
        assert_eq!(filled.len(), 20);
        assert!(filled.iter().all(|e| e.len_ms == 100), "{filled:?}");
        // A slice inside a quoted placement still sets that placement's grain length.
        let layered = evaluate(
            &parse("slice 200 | grid 1 | mix \"slice 300 | pat tresillo\""),
            500.0,
            2000.0,
        );
        assert!(
            layered.iter().any(|e| e.len_ms == 300),
            "slice inside the quote sets length: {layered:?}"
        );
        assert!(gk_can_place(&parse("mix \"slice 300 | pat tresillo\"")));
        assert!(!gk_can_place(&parse("mix \"slice 200\"")));
    }

    fn gk_can_place(script: &Script) -> bool {
        can_place(script)
    }

    #[test]
    fn a_degenerate_euclid_grid_or_seed_says_so() {
        // Found by probing odd scripts (porter 2026-12-10): these emptied the list or kept the seed silently.
        let s = parse("grid 1 | euclid 3 0 | euclid 9 8 | seed x | seed");
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(s.notes.len(), 4, "{:?}", s.notes);
        assert!(s.notes[0].starts_with(
            "'euclid 3 0' (statement 2): euclid steps must be between 1 and 1024 (you wrote 0)"
        ));
        assert!(s.notes[1].starts_with(
            "'euclid 9 8' (statement 3): euclid hits must be between 0 and 8 (you wrote 9)"
        ));
        assert!(s.notes[2].starts_with(
            "'seed x' (statement 4): seed must be a non-negative whole number, got 'x'"
        ));
        assert!(s.notes[3].starts_with("'seed' (statement 5): seed takes one whole number"));
        let g = parse("grid 0 | grid x");
        assert_eq!(g.statements.len(), 0, "{:?}", g.statements);
        assert!(g.notes[0].starts_with(
            "'grid 0' (statement 1): grid needs a whole number of beats above 0 (you wrote 0)"
        ));
        assert!(g.notes[1]
            .starts_with("'grid x' (statement 2): grid needs a whole number of beats, not 'x'"));
        // Valid forms stay silent, and zero hits is a rest, not an error.
        assert!(parse("seed 7 | grid | euclid 0 8").notes.is_empty());
    }

    #[test]
    fn overflowing_integer_arguments_say_too_large_not_whole_number() {
        // An all-digit word that does not fit i64/u64 is an integer that is out of range, not a
        // malformed word: the note must say too large/small or name the range.
        let big = "999999999999999999999999999999";
        let neg = format!("-{big}");
        let seed = parse(&format!("seed {big} | seed {neg} | seed -5"));
        assert_eq!(seed.statements.len(), 0);
        assert_eq!(
            seed.notes[0],
            format!(
                "'seed {big}' (statement 1): seed is too large, not '{big}' (e.g. seed 7); the seed is unchanged (dropped)"
            )
        );
        assert!(
            seed.notes[1].contains("seed must be a non-negative whole number, not '-999"),
            "{:?}",
            seed.notes
        );
        assert!(
            seed.notes[2].contains("seed must be a non-negative whole number, not '-5'"),
            "{:?}",
            seed.notes
        );
        let grid = parse(&format!("grid {big} | grid {neg}"));
        assert_eq!(grid.statements.len(), 0);
        assert_eq!(
            grid.notes[0],
            format!(
                "'grid {big}' (statement 1): grid needs a whole number of beats, {big} is too large (write grid 2); the list is unchanged (dropped)"
            )
        );
        assert_eq!(
            grid.notes[1],
            format!(
                "'grid {neg}' (statement 2): grid needs a whole number of beats above 0 (you wrote {neg}); write grid 2; the list is unchanged (dropped)"
            )
        );
        let euclid = parse(&format!("euclid {big} 8 | euclid 3 {big} | euclid 3 {neg}"));
        assert_eq!(euclid.statements.len(), 0);
        assert_eq!(
            euclid.notes[0],
            format!(
                "'euclid {big} 8' (statement 1): euclid hits must be between 0 and 8 (you wrote {big}); try euclid 8 8; the list is unchanged (dropped)"
            )
        );
        assert_eq!(
            euclid.notes[1],
            format!(
                "'euclid 3 {big}' (statement 2): euclid steps must be between 1 and 1024 (you wrote {big}); try euclid 3 1024; the list is unchanged (dropped)"
            )
        );
        assert!(
            euclid.notes[2].contains(&format!(
                "euclid steps must be between 1 and 1024 (you wrote {neg}); try euclid 1 1"
            )),
            "{:?}",
            euclid.notes
        );
        let pat = parse(&format!("pat x..x rot {big} | pat x..x rot {neg}"));
        assert_eq!(pat.statements.len(), 0);
        assert!(
            pat.notes[0].contains(&format!("'rot' is too large, got '{big}'")),
            "{:?}",
            pat.notes
        );
        assert!(
            pat.notes[1].contains(&format!("'rot' is too small, got '{neg}'")),
            "{:?}",
            pat.notes
        );
    }

    #[test]
    fn bad_seed_words_are_named_and_fractional_or_negative_say_so() {
        let s = parse("seed abc | seed 1.5 | seed -1.5 | seed abc foo | seed 7 | seed 0");
        assert_eq!(s.notes.len(), 4, "{:?}", s.notes);
        assert_eq!(
            s.notes,
            [
                "'seed abc' (statement 1): seed must be a non-negative whole number, got 'abc' (e.g. seed 7); the seed is unchanged (dropped)",
                "'seed 1.5' (statement 2): seed must be a non-negative whole number, got '1.5' (e.g. seed 7); the seed is unchanged (dropped)",
                "'seed -1.5' (statement 3): seed must be a non-negative whole number, not '-1.5' (e.g. seed 7); the seed is unchanged (dropped)",
                "'seed abc foo' (statement 4): seed must be a non-negative whole number, got 'abc' (e.g. seed 7); the seed is unchanged (dropped)",
            ]
        );
        assert!(parse("seed 7 | grid 2 | seed 0")
            .notes
            .iter()
            .all(|n| !n.contains("seed must")));
    }

    #[test]
    fn seed_extra_word_keeps_the_first_word_note() {
        for (script, expected) in [
            (
                "seed 1e400 foo",
                "seed must be a finite non-negative whole number, got '1e400'",
            ),
            (
                "seed -1 foo",
                "seed must be a non-negative whole number, not '-1'",
            ),
            (
                "seed 999999999999999999999999999999 foo",
                "seed is too large, not '999999999999999999999999999999'",
            ),
            (
                "seed 1.5 foo",
                "seed must be a non-negative whole number, got '1.5'",
            ),
        ] {
            let s = parse(script);
            assert_eq!(s.notes.len(), 1, "{script}: {:?}", s.notes);
            assert!(s.notes[0].contains(expected), "{script}: {:?}", s.notes);
            assert!(s.statements.is_empty(), "{script}");
        }
        let extra = parse("seed 7 foo");
        assert_eq!(
            extra.notes,
            ["'seed 7 foo' (statement 1): seed takes one whole number, got extra word 'foo' (seed 7); the seed is unchanged (dropped)"]
        );
    }

    #[test]
    fn bad_euclid_and_grid_arguments_name_the_word_and_one_fix() {
        // Novice findings #2802 and #2803: the note names which argument is wrong, quotes what
        // was written (including a spelled-out number), and suggests a rewrite that would work.
        let e = parse("grid 2 | euclid 3");
        assert_eq!(
            e.notes,
            ["'euclid 3' (statement 2): euclid needs 2 numbers, hits and steps (you wrote 1 number); try euclid 3 8; the list is unchanged (dropped)"]
        );
        let e = parse("euclid 3 8 extra");
        assert_eq!(
            e.notes,
            ["'euclid 3 8 extra' (statement 1): euclid takes 2 numbers, hits and steps, got extra word 'extra' (try euclid 3 8); the list is unchanged (dropped)"]
        );
        let e = parse("euclid abc");
        assert_eq!(
            e.notes,
            ["'euclid abc' (statement 1): euclid needs 2 numbers, hits and steps; got 'abc' (try euclid 3 8); the list is unchanged (dropped)"]
        );
        let e = parse("euclid 3 99999999");
        assert_eq!(
            e.notes,
            ["'euclid 3 99999999' (statement 1): euclid steps must be between 1 and 1024 (you wrote 99999999); try euclid 3 1024; the list is unchanged (dropped)"]
        );
        let e = parse("euclid 9 8");
        assert_eq!(
            e.notes,
            ["'euclid 9 8' (statement 1): euclid hits must be between 0 and 8 (you wrote 9); try euclid 8 8; the list is unchanged (dropped)"]
        );
        let e = parse("euclid -1 8");
        assert_eq!(
            e.notes,
            ["'euclid -1 8' (statement 1): euclid hits must be between 0 and 8 (you wrote -1); try euclid 0 8; the list is unchanged (dropped)"]
        );
        let e = parse("euclid two 8");
        assert!(
            e.notes[0].contains("euclid hits must be a whole number, not the word 'two'"),
            "{:?}",
            e.notes
        );
        let e = parse("euclid 3 two");
        assert!(
            e.notes[0].contains("euclid steps must be a whole number, not the word 'two'"),
            "{:?}",
            e.notes
        );
        let e = parse("euclid a b");
        assert!(
            e.notes[0].contains("euclid hits and steps must be whole numbers, not 'a', not 'b'"),
            "{:?}",
            e.notes
        );
        let g = parse("grid two");
        assert_eq!(
            g.notes,
            ["'grid two' (statement 1): grid needs a whole number of beats, not the word 'two' (write grid 2); the list is unchanged (dropped)"]
        );
        let g = parse("grid two fill");
        assert_eq!(
            g.notes,
            ["'grid two fill' (statement 1): grid needs a whole number of beats, not the word 'two' (write grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid 2.5");
        assert_eq!(
            g.notes,
            ["'grid 2.5' (statement 1): grid needs a whole number of beats, not '2.5' (write grid 2); the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 3");
        assert_eq!(
            g.notes,
            ["'grid 2 3' (statement 1): grid takes one number of beats and an optional fill, got extra word '3' (write grid 2 or grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid 1 foo");
        assert_eq!(
            g.notes,
            ["'grid 1 foo' (statement 1): grid takes one number of beats and an optional fill, got extra word 'foo' (write grid 2 or grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid abc foo");
        assert_eq!(
            g.notes,
            ["'grid abc foo' (statement 1): grid needs a whole number of beats, not 'abc' (write grid 2); the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 3 fill");
        assert_eq!(
            g.notes,
            ["'grid 2 3 fill' (statement 1): grid takes one number of beats and an optional fill, got extra word '3' (write grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 fill foo");
        assert_eq!(
            g.notes,
            ["'grid 2 fill foo' (statement 1): grid takes one number of beats and an optional fill, got extra word 'foo' (write grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 fill 3");
        assert_eq!(
            g.notes,
            ["'grid 2 fill 3' (statement 1): grid takes one number of beats and an optional fill, got extra word '3' (write grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid fill 3");
        assert_eq!(
            g.notes,
            ["'grid fill 3' (statement 1): fill goes after the number of beats (write grid 3 fill, not grid fill 3); the list is unchanged (dropped)"]
        );
        let g = parse("grid fill foo");
        assert_eq!(
            g.notes,
            ["'grid fill foo' (statement 1): grid needs a whole number of beats, not 'foo' (write grid 2 fill); the list is unchanged (dropped)"]
        );
        let g = parse("grid fill 3 foo");
        assert_eq!(
            g.notes,
            ["'grid fill 3 foo' (statement 1): fill goes after the number of beats (write grid 3 fill), got extra word 'foo'; the list is unchanged (dropped)"]
        );
        let g = parse("grid fill 2 fill");
        assert_eq!(
            g.notes,
            ["'grid fill 2 fill' (statement 1): fill goes after the number of beats (write grid 2 fill), got extra word 'fill'; the list is unchanged (dropped)"]
        );
        let g = parse("grid fill foo bar");
        assert_eq!(
            g.notes,
            ["'grid fill foo bar' (statement 1): grid needs a whole number of beats, not 'foo' (write grid 2 fill); the list is unchanged (dropped)"]
        );
    }

    #[test]
    fn backwards_first_word_beats_later_non_finite_word() {
        for (script, expected) in [
            (
                "backwards 2 1e400",
                "'backwards 2 1e400' (statement 1): backwards must be a probability 0..1, got 2 (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
            (
                "backwards abc 1e400",
                "'backwards abc 1e400' (statement 1): backwards takes a probability 0..1, got 'abc' (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
            (
                "backwards 1e400 2",
                "'backwards 1e400 2' (statement 1): backwards must be a finite probability 0..1, got '1e400' (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
            (
                "backwards 1 1e400",
                "'backwards 1 1e400' (statement 1): backwards takes a probability 0..1, got extra word '1e400' (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert!(s.statements.is_empty(), "{script}: {:?}", s.statements);
            assert_eq!(s.notes, [expected], "{script}");
        }
    }

    #[test]
    fn a_bad_argument_to_backwards_ss_or_mirror_says_so() {
        let s = parse("grid 1 | backwards 2 | backwards 1.5 | backwards x | ss 0 | mirror 3");
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'backwards 2' (statement 2): backwards must be a probability 0..1, got 2 (e.g. backwards 0.5); the grains are unchanged (dropped)",
                "'backwards 1.5' (statement 3): backwards must be a probability 0..1, got 1.5 (e.g. backwards 0.5); the grains are unchanged (dropped)",
                "'backwards x' (statement 4): backwards takes a probability 0..1, got 'x' (e.g. backwards 0.5); the grains are unchanged (dropped)",
                "'ss 0' (statement 5): speed must be above 0, got 0 (e.g. speed 0.9); the speeds are unchanged (dropped)",
                "'mirror 3' (statement 6): mirror takes no argument, got '3' (write mirror); the list is unchanged (dropped)",
            ]
        );
        for (script, expected) in [
            (
                "backwards 0.5 foo",
                "'backwards 0.5 foo' (statement 1): backwards takes a probability 0..1, got extra word 'foo' (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
            (
                "backwards x y",
                "'backwards x y' (statement 1): backwards takes a probability 0..1, got 'x' (e.g. backwards 0.5); the grains are unchanged (dropped)",
            ),
            (
                "snap 1",
                "'snap 1' (statement 1): snap takes no argument, got '1' (write snap); the list is unchanged (dropped)",
            ),
            (
                "seed 7 foo",
                "'seed 7 foo' (statement 1): seed takes one whole number, got extra word 'foo' (seed 7); the seed is unchanged (dropped)",
            ),
            (
                "mix \"grid 1\" foo",
                "'mix \"grid 1\" foo' (statement 1): mix takes one quoted script, got extra word 'foo' (mix \"grid 2 | pat bembe\"); the list is unchanged (dropped)",
            ),
            (
                "mix grid 2",
                "'mix grid 2' (statement 1): mix takes one quoted script, got 'grid' (mix \"grid 2 | pat bembe\"); the list is unchanged (dropped)",
            ),
            (
                "mix \"grid 1",
                "'mix \"grid 1' (statement 1): mix takes one quoted script, the script has no closing quote (mix \"grid 2 | pat bembe\"); the list is unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert_eq!(s.notes, [expected], "{script}");
        }
        // Zero or negative gain/stretch/speed name the value instead of only the form.
        for (script, expected) in [
            (
                "gain 0",
                "'gain 0' (statement 1): gain must be above 0, got 0 (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ),
            (
                "stretch -1",
                "'stretch -1' (statement 1): stretch must be above 0, got -1 (stretch 0.5 is slower/longer, stretch 2 is faster/shorter); the length is unchanged (dropped)",
            ),
            (
                "speed 0",
                "'speed 0' (statement 1): speed must be above 0, got 0 (e.g. speed 0.9); the speeds are unchanged (dropped)",
            ),
            (
                "gain 0.5 foo",
                "'gain 0.5 foo' (statement 1): gain takes one positive number, got extra word 'foo' (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ),
            (
                "stretch 0.5 2",
                "'stretch 0.5 2' (statement 1): stretch takes one positive ratio, got extra word '2' (stretch 0.5 is slower/longer, stretch 2 is faster/shorter); the length is unchanged (dropped)",
            ),
            (
                "speed 0.9 2",
                "'speed 0.9 2' (statement 1): speed takes one positive ratio, got extra word '2' (e.g. speed 0.9); the speeds are unchanged (dropped)",
            ),
            (
                "gain abc",
                "'gain abc' (statement 1): gain takes one positive number, got 'abc' (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ),
            (
                "stretch abc",
                "'stretch abc' (statement 1): stretch takes one positive ratio, got 'abc' (stretch 0.5 is slower/longer, stretch 2 is faster/shorter); the length is unchanged (dropped)",
            ),
            (
                "speed abc",
                "'speed abc' (statement 1): speed takes one positive ratio, got 'abc' (e.g. speed 0.9); the speeds are unchanged (dropped)",
            ),
            (
                "gain abc foo",
                "'gain abc foo' (statement 1): gain takes one positive number, got 'abc' (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ),
            (
                "gain 0 foo",
                "'gain 0 foo' (statement 1): gain must be above 0, got 0 (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert_eq!(s.notes, [expected], "{script}");
        }
        for (script, expected) in [
            (
                "band 0 3000",
                "'band 0 3000' (statement 1): band frequencies must be above 0 Hz, got 0 (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band 3000 200",
                "'band 3000 200' (statement 1): band needs low < high, got 3000 200 (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band 200",
                "'band 200' (statement 1): band takes two frequencies in Hz with low < high (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band 200 abc",
                "'band 200 abc' (statement 1): band frequencies must be numbers, got 'abc' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band xyz 3000",
                "'band xyz 3000' (statement 1): band frequencies must be numbers, got 'xyz' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band abc def",
                "'band abc def' (statement 1): band frequencies must be numbers, got 'abc' and 'def' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band abc def foo",
                "'band abc def foo' (statement 1): band frequencies must be numbers, got 'abc' and 'def' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band 200 3000 foo",
                "'band 200 3000 foo' (statement 1): band takes two frequencies in Hz with low < high, got extra word 'foo' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ),
            (
                "band raw foo",
                "'band raw foo' (statement 1): band raw takes no argument, got 'foo' (write band raw); the band is unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert_eq!(s.notes, [expected], "{script}");
        }
    }

    #[test]
    fn a_non_finite_option_word_is_named_as_out_of_range() {
        let s = parse(
            "grid 1 | gain 1e400 | stretch nan | speed inf | backwards 1e400 | band 1e400 3000 | gain abc | gain 0",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'gain 1e400' (statement 2): gain must be a finite value > 0, got '1e400' (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
                "'stretch nan' (statement 3): stretch must be a finite value > 0, got 'nan' (stretch 0.5 is slower/longer, stretch 2 is faster/shorter); the length is unchanged (dropped)",
                "'speed inf' (statement 4): speed must be a finite value > 0, got 'inf' (e.g. speed 0.9); the speeds are unchanged (dropped)",
                "'backwards 1e400' (statement 5): backwards must be a finite probability 0..1, got '1e400' (e.g. backwards 0.5); the grains are unchanged (dropped)",
                "'band 1e400 3000' (statement 6): band must be two finite frequencies in Hz with low < high, got '1e400' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
                "'gain abc' (statement 7): gain takes one positive number, got 'abc' (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
                "'gain 0' (statement 8): gain must be above 0, got 0 (e.g. gain 0.5 or gain 2); the gains are unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn a_non_finite_whole_number_option_is_named_as_out_of_range() {
        let s = parse(
            "grid 1 | pat x rot 1e400 | grid nan | euclid nan 8 | euclid 3 inf | mute 1e400 | poly 1e400 | slice /1e400 | slice 250 env inf | seed 1e400",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'pat x rot 1e400' (statement 2): bad pat option: 'rot' must be a finite whole number, got '1e400' (dropped); check the pat options: cyc C, rot N, acc K1,K2,...",
                "'grid nan' (statement 3): grid needs a finite whole number of beats, got 'nan' (write grid 2); the list is unchanged (dropped)",
                "'euclid nan 8' (statement 4): euclid hits must be a finite whole number, got 'nan' (write e.g. euclid 3 8); the list is unchanged (dropped)",
                "'euclid 3 inf' (statement 5): euclid steps must be a finite whole number, got 'inf' (write e.g. euclid 3 8); the list is unchanged (dropped)",
                "'mute 1e400' (statement 6): mute beats must be finite whole numbers, got '1e400' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'poly 1e400' (statement 7): poly counts must be finite whole numbers between 1 and 1024, got '1e400' (poly 4 against 3); the list is unchanged (dropped)",
                "'slice /1e400' (statement 8): slice /N needs N as a positive finite whole number, got '1e400' (try slice /4); the slice is unchanged (dropped)",
                "'slice 250 env inf' (statement 9): env must be a finite whole number 0-50, got 'inf' (try env 8); the slice is unchanged (dropped)",
                "'seed 1e400' (statement 10): seed must be a finite non-negative whole number, got '1e400' (e.g. seed 7); the seed is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn mute_bad_beat_values_are_named_with_the_1_based_rule() {
        let s = parse(
            "grid 1 | mute 0 | mute -1 | mute 1.5 | mute 2,x | mute , | mute 99999999999999999999 | mute -99999999999999999999",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'mute 0' (statement 2): mute beats start at 1, got 0 (mute 1 or mute 2,4); the list is unchanged (dropped)",
                "'mute -1' (statement 3): mute beats start at 1, got -1 (mute 1 or mute 2,4); the list is unchanged (dropped)",
                "'mute 1.5' (statement 4): mute beats must be whole numbers, got '1.5' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute 2,x' (statement 5): mute beats must be whole numbers, got 'x' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute ,' (statement 6): mute needs at least one beat number (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute 99999999999999999999' (statement 7): mute beats must be whole numbers, 99999999999999999999 is too large (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute -99999999999999999999' (statement 8): mute beats start at 1, got -99999999999999999999 (mute 1 or mute 2,4); the list is unchanged (dropped)",
            ]
        );
        // Spaces around commas are ignored: `mute 1, 2` is `mute 1,2`; a bad token is still named
        // with the spaces trimmed.
        let spaced = parse("grid 1 | mute 1, 2");
        assert_eq!(spaced.statements.len(), 2, "{:?}", spaced.notes);
        assert!(spaced.notes.is_empty(), "{:?}", spaced.notes);
        assert_eq!(
            evaluate(&spaced, 500.0, 2000.0),
            evaluate(&parse("grid 1 | mute 1,2"), 500.0, 2000.0)
        );
        assert_eq!(parse("grid 1 | mute 1 , 2").notes, Vec::<String>::new());
        let bad = parse("grid 1 | mute 2, nan");
        assert_eq!(
            bad.notes,
            ["'mute 2, nan' (statement 2): mute beats must be finite whole numbers, got 'nan' (mute 2 or mute 2,4); the list is unchanged (dropped)"]
        );
    }

    #[test]
    fn mute_names_the_first_bad_beat_and_rejects_empty_commas() {
        let s = parse(
            "grid 1 | mute 0 nan | mute 1.5 inf | mute 2,x 0 | mute 1, | mute ,1 | mute 1,,2 | mute 1, 2 | mute 1 , 2",
        );
        assert_eq!(s.statements.len(), 3, "grid and the two spaced lists run");
        assert_eq!(
            s.notes,
            [
                "'mute 0 nan' (statement 2): mute beats start at 1, got 0 (mute 1 or mute 2,4); the list is unchanged (dropped)",
                "'mute 1.5 inf' (statement 3): mute beats must be whole numbers, got '1.5' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute 2,x 0' (statement 4): mute beats must be whole numbers, got 'x' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute 1,' (statement 5): mute beats are numbers separated by commas with no empty entry (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute ,1' (statement 6): mute beats are numbers separated by commas with no empty entry (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'mute 1,,2' (statement 7): mute beats are numbers separated by commas with no empty entry (mute 2 or mute 2,4); the list is unchanged (dropped)",
            ]
        );
        assert_eq!(s.statements[1].args, ["1,", "2"]);
        assert_eq!(s.statements[2].args, ["1", ",", "2"]);
    }

    #[test]
    fn a_non_finite_slice_length_or_mute_list_token_is_named() {
        let s = parse(
            "grid 1 | slice 1e400 | slice nanms | slice inf env 8 | mute 2,nan | slice 1e400 env 99",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'slice 1e400' (statement 2): slice length must be a finite whole number of ms, got '1e400' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice nanms' (statement 3): slice length must be a finite whole number of ms, got 'nan' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice inf env 8' (statement 4): slice length must be a finite whole number of ms, got 'inf' (e.g. slice 250); the slice is unchanged (dropped)",
                "'mute 2,nan' (statement 5): mute beats must be finite whole numbers, got 'nan' (mute 2 or mute 2,4); the list is unchanged (dropped)",
                "'slice 1e400 env 99' (statement 6): slice length must be a finite whole number of ms, got '1e400' (e.g. slice 250); the slice is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn a_non_finite_slice_env_value_says_it_must_be_finite() {
        for (script, expected) in [
            (
                "grid 1 | slice 250 env nan",
                "'slice 250 env nan' (statement 2): env must be a finite whole number 0-50, got 'nan' (try env 8); the slice is unchanged (dropped)",
            ),
            (
                "grid 1 | slice 250 env 1e400%",
                "'slice 250 env 1e400%' (statement 2): env must be a finite whole number 0-50, got '1e400' (try env 8); the slice is unchanged (dropped)",
            ),
            (
                "grid 1 | slice 250 env inf %",
                "'slice 250 env inf %' (statement 2): env must be a finite whole number 0-50, got 'inf' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged (dropped)",
            ),
            (
                "grid 1 | slice abc env inf",
                "'slice abc env inf' (statement 2): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert_eq!(s.statements.len(), 1, "{script}");
            assert_eq!(s.notes, [expected], "{script}");
        }
    }

    #[test]
    fn a_bad_or_missing_slice_env_value_is_named() {
        let s = parse(
            "grid 1 | slice 250 env abc | slice 250 env | slice 250 env % | slice 250 env abc% | slice 250 env abc %",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'slice 250 env abc' (statement 2): env takes a whole number 0-50, got 'abc' (try env 8); the slice is unchanged (dropped)",
                "'slice 250 env' (statement 3): env needs a percentage 0-50 (try env 8); the slice is unchanged (dropped)",
                "'slice 250 env %' (statement 4): env needs a percentage 0-50 (try env 8); the slice is unchanged (dropped)",
                "'slice 250 env abc%' (statement 5): env takes a whole number 0-50, got 'abc' (try env 8); the slice is unchanged (dropped)",
                "'slice 250 env abc %' (statement 6): env takes a whole number 0-50, got 'abc' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn invalid_slice_length_is_named_before_env() {
        let s = parse(
            "grid 1 | slice 0 env 60 | slice 0 env xyz | slice 1e400 env 99 | slice /0 env 60 | slice /abc env xyz | slice 250 env 60",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'slice 0 env 60' (statement 2): slice length must be above 0, not 0 (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 0 env xyz' (statement 3): slice length must be above 0, not 0 (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 1e400 env 99' (statement 4): slice length must be a finite whole number of ms, got '1e400' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice /0 env 60' (statement 5): slice /N needs N above 0, not 0 (try slice /4); the slice is unchanged (dropped)",
                "'slice /abc env xyz' (statement 6): slice /N needs N as a positive whole number, not 'abc' (try slice /4); the slice is unchanged (dropped)",
                "'slice 250 env 60' (statement 7): env is 0-50; you wrote 60 (try env 8); the slice is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn malformed_slice_length_is_named_before_env() {
        let s = parse("grid 1 | slice abc env 200 | slice abc env 12 % | slice abc env 99");
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'slice abc env 200' (statement 2): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice abc env 12 %' (statement 3): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice abc env 99' (statement 4): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn malformed_euclid_hits_are_named_before_non_finite_steps() {
        for (script, expected) in [
            (
                "euclid abc inf",
                "'euclid abc inf' (statement 1): euclid hits must be a whole number, not 'abc' (write e.g. euclid 3 8); the list is unchanged (dropped)",
            ),
            (
                "euclid nan inf",
                "'euclid nan inf' (statement 1): euclid hits and steps must be finite whole numbers, got 'nan' and 'inf' (write e.g. euclid 3 8); the list is unchanged (dropped)",
            ),
            (
                "euclid 3 inf",
                "'euclid 3 inf' (statement 1): euclid steps must be a finite whole number, got 'inf' (write e.g. euclid 3 8); the list is unchanged (dropped)",
            ),
        ] {
            let s = parse(script);
            assert!(s.statements.is_empty(), "{script}: {:?}", s.statements);
            assert_eq!(s.notes, [expected], "{script}");
        }
    }

    #[test]
    fn euclid_first_bad_word_beats_later_overflow_or_non_finite() {
        let big = "99999999999999999999";
        let neg = format!("-{big}");
        for (script, expected) in [
            (
                format!("euclid {big} inf"),
                format!(
                    "'euclid {big} inf' (statement 1): euclid hits must be a whole number, {big} is too large (write e.g. euclid 3 8); the list is unchanged (dropped)"
                ),
            ),
            (
                format!("euclid {neg} inf"),
                format!(
                    "'euclid {neg} inf' (statement 1): euclid hits must be a whole number, {neg} is too small (write e.g. euclid 3 8); the list is unchanged (dropped)"
                ),
            ),
            (
                format!("euclid {big} abc"),
                format!(
                    "'euclid {big} abc' (statement 1): euclid hits must be a whole number, {big} is too large (write e.g. euclid 3 8); the list is unchanged (dropped)"
                ),
            ),
            (
                format!("euclid abc {big}"),
                "'euclid abc 99999999999999999999' (statement 1): euclid hits must be a whole number, not 'abc' (write e.g. euclid 3 8); the list is unchanged (dropped)".to_string(),
            ),
            (
                format!("euclid {big} {big}"),
                format!(
                    "'euclid {big} {big}' (statement 1): euclid hits must be a whole number, {big} is too large (write e.g. euclid 3 8); the list is unchanged (dropped)"
                ),
            ),
        ] {
            let s = parse(&script);
            assert!(s.statements.is_empty(), "{script}: {:?}", s.statements);
            assert_eq!(s.notes, [expected], "{script}");
        }
        // A parseable but out-of-range steps word keeps the range note with a valid rewrite.
        let s = parse(&format!("euclid {big} 8"));
        assert!(s.notes[0].contains(&format!(
            "euclid hits must be between 0 and 8 (you wrote {big}); try euclid 8 8"
        )));
    }

    #[test]
    fn fractional_and_non_positive_slice_lengths_are_named() {
        let s = parse(
            "grid 1 | slice 2.5 | slice 2.5ms | slice 0 | slice -5 | slice 250 env 12.5 | slice 250 env 12.5 % | slice 1e3 | slice 250.0 | slice 2.5 env 99 | slice abc",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'slice 2.5' (statement 2): slice length must be a whole number of ms, got '2.5' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 2.5ms' (statement 3): slice length must be a whole number of ms, got '2.5' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 0' (statement 4): slice length must be above 0, not 0 (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice -5' (statement 5): slice length must be above 0, not -5 (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 250 env 12.5' (statement 6): env takes a whole number 0-50, got '12.5' (try env 8); the slice is unchanged (dropped)",
                "'slice 250 env 12.5 %' (statement 7): env takes a whole number 0-50, got '12.5' (try env 8%); write the '%' suffix attached: env 12% (not env 12 %); the slice is unchanged (dropped)",
                "'slice 1e3' (statement 8): slice length must be a whole number of ms, got '1e3' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 250.0' (statement 9): slice length must be a whole number of ms, got '250.0' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice 2.5 env 99' (statement 10): slice length must be a whole number of ms, got '2.5' (e.g. slice 250); the slice is unchanged (dropped)",
                "'slice abc' (statement 11): slice length must be a whole number of ms, got 'abc' (e.g. slice 250); the slice is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn poly_bad_counts_and_dangling_against_are_named() {
        let s = parse(
            "grid 1 | poly 4 against | poly against 3 | poly 4 3 | poly 4.5 against 3 | poly 0 against 3 | poly 1025 against 3 | poly 4 foo 3 | poly 99999999999999999999 against 3 | poly 4 against 3",
        );
        assert_eq!(s.statements.len(), 2, "grid and the valid poly run");
        assert_eq!(
            s.notes,
            [
                "'poly 4 against' (statement 2): poly needs a count after 'against' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly against 3' (statement 3): poly needs a count before 'against' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 3' (statement 4): poly separates counts with 'against' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4.5 against 3' (statement 5): poly counts must be whole numbers between 1 and 1024, got '4.5' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 0 against 3' (statement 6): poly count must be between 1 and 1024, got 0 (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 1025 against 3' (statement 7): poly count must be between 1 and 1024, got 1025 (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 foo 3' (statement 8): poly joins counts with 'against', got 'foo' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 99999999999999999999 against 3' (statement 9): poly counts must be whole numbers between 1 and 1024, got '99999999999999999999' (poly 4 against 3); the list is unchanged (dropped)",
            ]
        );
        let s = parse(
            "grid 1 | poly 4 against 3 foo | poly 4 against 3 5 | poly 0 against 3 foo | poly 4 against 3 foo against 2 | poly 4 5 6",
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
        assert_eq!(
            s.notes,
            [
                "'poly 4 against 3 foo' (statement 2): poly takes counts joined by 'against', got extra word 'foo' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 against 3 5' (statement 3): poly takes counts joined by 'against', got extra word '5' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 0 against 3 foo' (statement 4): poly count must be between 1 and 1024, got 0 (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 against 3 foo against 2' (statement 5): poly joins counts with 'against', got 'foo' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 5 6' (statement 6): poly separates counts with 'against' (poly 4 against 3); the list is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn poly_bad_count_is_named_before_the_separator() {
        let s = parse(
            "poly abc 3 | poly 0 3 | poly 4against 3 | poly 4,against 3 | poly 4.5 3 | poly 4 3",
        );
        assert!(s.statements.is_empty(), "{:?}", s.statements);
        assert_eq!(
            s.notes,
            [
                "'poly abc 3' (statement 1): poly counts must be whole numbers between 1 and 1024, got 'abc' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 0 3' (statement 2): poly count must be between 1 and 1024, got 0 (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4against 3' (statement 3): poly counts must be whole numbers between 1 and 1024, got '4against' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4,against 3' (statement 4): poly counts must be whole numbers between 1 and 1024, got '4,against' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4.5 3' (statement 5): poly counts must be whole numbers between 1 and 1024, got '4.5' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 3' (statement 6): poly separates counts with 'against' (poly 4 against 3); the list is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn poly_first_bad_word_beats_later_non_finite() {
        let big = "99999999999999999999";
        for (script, expected) in [
            (
                "poly abc 1e400".to_string(),
                "'poly abc 1e400' (statement 1): poly counts must be whole numbers between 1 and 1024, got 'abc' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                "poly 0 1e400".to_string(),
                "'poly 0 1e400' (statement 1): poly count must be between 1 and 1024, got 0 (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                format!("poly {big} 1e400"),
                format!(
                    "'poly {big} 1e400' (statement 1): poly counts must be whole numbers between 1 and 1024, got '{big}' (poly 4 against 3); the list is unchanged (dropped)"
                ),
            ),
            (
                "poly 1e400 against abc".to_string(),
                "'poly 1e400 against abc' (statement 1): poly counts must be finite whole numbers between 1 and 1024, got '1e400' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                "poly 4 against 1e400".to_string(),
                "'poly 4 against 1e400' (statement 1): poly counts must be finite whole numbers between 1 and 1024, got '1e400' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                "poly against 1e400".to_string(),
                "'poly against 1e400' (statement 1): poly needs a count before 'against' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                "poly 4 1e400".to_string(),
                "'poly 4 1e400' (statement 1): poly separates counts with 'against' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
            (
                "poly 4 against 3 1e400".to_string(),
                "'poly 4 against 3 1e400' (statement 1): poly takes counts joined by 'against', got extra word '1e400' (poly 4 against 3); the list is unchanged (dropped)".to_string(),
            ),
        ] {
            let s = parse(&script);
            assert!(s.statements.is_empty(), "{script}: {:?}", s.statements);
            assert_eq!(s.notes, [expected], "{script}");
        }
    }

    #[test]
    fn band_extra_and_non_finite_words_name_the_first_mistake() {
        let s = parse(
            "band raw nan | band raw 1e400 | band 200 3000 nan | band 200 100 nan | band abc 1e400 | band 0 inf",
        );
        assert!(s.statements.is_empty(), "{:?}", s.statements);
        assert_eq!(
            s.notes,
            [
                "'band raw nan' (statement 1): band raw takes no argument, got 'nan' (write band raw); the band is unchanged (dropped)",
                "'band raw 1e400' (statement 2): band raw takes no argument, got '1e400' (write band raw); the band is unchanged (dropped)",
                "'band 200 3000 nan' (statement 3): band takes two frequencies in Hz with low < high, got extra word 'nan' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
                "'band 200 100 nan' (statement 4): band needs low < high, got 200 100 (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
                "'band abc 1e400' (statement 5): band frequencies must be numbers, got 'abc' (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
                "'band 0 inf' (statement 6): band frequencies must be above 0 Hz, got 0 (band 200 3000), or raw to turn it off; the band is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn poly_comma_or_slash_between_counts_names_against() {
        let s = parse("poly 2,4 | poly 2/4/6 | poly 4 against 3,5 | poly 2, | poly 2,x");
        assert!(s.statements.is_empty(), "all five are dropped");
        assert_eq!(
            s.notes,
            [
                "'poly 2,4' (statement 1): poly joins counts with 'against', got ',' in '2,4' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 2/4/6' (statement 2): poly joins counts with 'against', got '/' in '2/4/6' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 4 against 3,5' (statement 3): poly joins counts with 'against', got ',' in '3,5' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 2,' (statement 4): poly counts must be whole numbers between 1 and 1024, got '2,' (poly 4 against 3); the list is unchanged (dropped)",
                "'poly 2,x' (statement 5): poly counts must be whole numbers between 1 and 1024, got '2,x' (poly 4 against 3); the list is unchanged (dropped)",
            ]
        );
    }

    #[test]
    fn a_glued_operator_after_euclid_poly_or_grid_suggests_a_pipe() {
        let e = parse("euclid 3 8 mute 1");
        assert_eq!(
            e.notes,
            ["'euclid 3 8 mute 1' (statement 1): euclid takes 2 numbers, hits and steps, got extra word 'mute' (try euclid 3 8); 'mute' is an operator, put it after '|': 'euclid 3 8 | mute 1'; the list is unchanged (dropped)"]
        );
        let p = parse("poly 4 against 3 mute 1");
        assert_eq!(
            p.notes,
            ["'poly 4 against 3 mute 1' (statement 1): poly joins counts with 'against', got 'mute' (poly 4 against 3); 'mute' is an operator, put it after '|': 'poly 4 against 3 | mute 1'; the list is unchanged (dropped)"]
        );
        let p = parse("poly 4 against 3 mute");
        assert_eq!(
            p.notes,
            ["'poly 4 against 3 mute' (statement 1): poly takes counts joined by 'against', got extra word 'mute' (poly 4 against 3); 'mute' is an operator, put it after '|': 'poly 4 against 3 | mute'; the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 mute 1");
        assert_eq!(
            g.notes,
            ["'grid 2 mute 1' (statement 1): grid takes one number of beats and an optional fill, got extra word 'mute' (write grid 2 or grid 2 fill); 'mute' is an operator, put it after '|': 'grid 2 | mute 1'; the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 fill mute 1");
        assert_eq!(
            g.notes,
            ["'grid 2 fill mute 1' (statement 1): grid takes one number of beats and an optional fill, got extra word 'mute' (write grid 2 fill); 'mute' is an operator, put it after '|': 'grid 2 fill | mute 1'; the list is unchanged (dropped)"]
        );
        let g = parse("grid 2 mute fill");
        assert_eq!(
            g.notes,
            ["'grid 2 mute fill' (statement 1): grid takes one number of beats and an optional fill, got extra word 'mute' (write grid 2 fill); 'mute' is an operator, put it after '|': 'grid 2 fill | mute'; the list is unchanged (dropped)"]
        );
        // A non-operator extra word keeps the old note without a pipe suggestion.
        let e = parse("euclid 3 8 extra");
        assert!(!e.notes[0].contains("is an operator"), "{:?}", e.notes);
    }

    #[test]
    fn a_glued_operator_or_setting_after_other_statements_suggests_a_pipe() {
        for (script, rewrite) in [
            ("gain 2 mute 1", "gain 2 | mute 1"),
            ("stretch 2 seed 7", "stretch 2 | seed 7"),
            ("speed 0.9 mute 1", "speed 0.9 | mute 1"),
            ("band 200 3000 mute 1", "band 200 3000 | mute 1"),
            ("band raw mute 1", "band raw | mute 1"),
            ("seed 7 mute 1", "seed 7 | mute 1"),
            ("backwards 0.5 mute 1", "backwards 0.5 | mute 1"),
            ("pick random mute 1", "pick random | mute 1"),
            ("mirror mute 1", "mirror | mute 1"),
            ("mute 1 gain 2", "mute 1 | gain 2"),
            ("mix \"grid 2\" mute 1", "mix \"grid 2\" | mute 1"),
        ] {
            let s = parse(script);
            assert_eq!(s.notes.len(), 1, "{script}: {:?}", s.notes);
            assert!(
                s.notes[0].contains(&format!("put it after '|': '{rewrite}'")),
                "{script}: {:?}",
                s.notes
            );
            assert!(s.statements.is_empty(), "{script}");
        }
        // A non-operator extra word keeps the old note without a pipe suggestion.
        for script in [
            "gain 0.5 foo",
            "band raw foo",
            "seed 7 foo",
            "backwards 0.5 foo",
            "pick random foo",
            "mirror foo",
            "mute 1 foo",
        ] {
            let s = parse(script);
            assert_eq!(s.notes.len(), 1, "{script}: {:?}", s.notes);
            assert!(
                !s.notes[0].contains("put it after '|'"),
                "{script}: {:?}",
                s.notes
            );
        }
    }

    #[test]
    fn common_wrong_words_point_at_the_right_operator() {
        let s = parse("grid 1 | slower 2 | reverse 0.5 | flip");
        assert_eq!(
            s.notes,
            [
                "'slower 2' (statement 2): unknown operator 'slower' (dropped); did you mean 'stretch'?",
                "'reverse 0.5' (statement 3): unknown operator 'reverse' (dropped); did you mean 'backwards'?",
                "'flip' (statement 4): unknown operator 'flip' (dropped); did you mean 'mirror'?",
            ]
        );
    }

    #[test]
    fn two_edits_do_not_suggest_a_unrelated_two_letter_operator() {
        // A whole-word rewrite of a short name is not a typo; `zz`/`98`/`中文` are two edits from `ss`.
        for op in ["x", "zz", "98", "中文", "аа"] {
            let s = parse(&format!("grid 1 | {op}"));
            assert_eq!(s.notes.len(), 1, "{op}: {:?}", s.notes);
            assert!(
                !s.notes[0].contains("did you mean"),
                "{op} should get no suggestion: {:?}",
                s.notes
            );
        }
        // One edit still suggests at any length, and two edits when a name is long enough.
        let s = parse("grid 1 | pik | sli | gridd");
        assert_eq!(
            s.notes,
            [
                "'pik' (statement 2): unknown operator 'pik' (dropped); did you mean 'pick'?",
                "'sli' (statement 3): unknown operator 'sli' (dropped); did you mean 'slice'?",
                "'gridd' (statement 4): unknown operator 'gridd' (dropped); did you mean 'grid'?",
            ]
        );
    }

    #[test]
    fn standalone_pat_option_words_point_at_pat() {
        let s = parse("grid 2 | rot 1 | grid 2 | cyc 2 | acc 3,-3");
        assert_eq!(
            s.notes,
            [
                "'rot 1' (statement 2): unknown operator 'rot' (dropped); rot is a pat option: pat tresillo rot 1",
                "'cyc 2' (statement 4): unknown operator 'cyc' (dropped); cyc is a pat option: pat tresillo cyc 2",
                "'acc 3,-3' (statement 5): unknown operator 'acc' (dropped); acc is a pat option: pat tresillo acc 3,-3",
            ]
        );
        assert_eq!(s.statements.len(), 2, "the two grids run");
    }

    #[test]
    fn env_after_a_placement_points_at_slice() {
        let s = parse("grid 2 | env 8");
        assert_eq!(s.statements.len(), 1, "the grid still runs");
        assert_eq!(
            s.notes,
            [
                "'env 8' (statement 2): unknown operator 'env' (dropped); env is not a setting of its own: write it after slice, e.g. 'slice 250 env 8', before the placement"
            ]
        );
    }

    #[test]
    fn cut_words_say_what_to_write_instead() {
        let s = parse("grid 1 | shuffle | repeat 2 | layer | random | sparse");
        assert_eq!(
            s.notes,
            [
                "'shuffle' (statement 2): unknown operator 'shuffle' (dropped); not an operator: 'seed N' makes the draws reproducible; there is no shuffle step",
                "'repeat 2' (statement 3): unknown operator 'repeat' (dropped); not in v1: there is no whole-line repeat; to play a pattern twice, write its slots twice and double its cycle, e.g. 'pat x..x..x.x..x..x. cyc 2'",
                "'layer' (statement 4): unknown operator 'layer' (dropped); use 'mix \"...\"' to layer a second script",
                "'random' (statement 5): unknown operator 'random' (dropped); not an operator: 'pick random' chooses source positions at random (seeded by 'seed N')",
                "'sparse' (statement 6): unknown operator 'sparse' (dropped); no 'sparse' operator: use a smaller K in 'euclid K N', a longer cycle for the same hits ('pat x... cyc 2'), or 'mute' beats you do not want",
            ]
        );
        assert_eq!(s.statements.len(), 1, "only grid runs");
    }

    #[test]
    fn dropped_note_in_a_file_also_gives_the_line() {
        let s = parse("grid 1\n\nslice 250\neucld 3 8\n");
        assert_eq!(s.statements.len(), 2);
        assert_eq!(
            s.notes,
            [
                "'eucld 3 8' (statement 3, line 4): unknown operator 'eucld' (dropped); did you mean 'euclid'?"
            ]
        );
    }

    #[test]
    fn every_v1_operator_is_known() {
        // 15 operators plus the `ss` legacy alias for `speed` (16 names).
        assert_eq!(OPERATORS.len(), 16);
        assert!(OPERATORS.contains(&"speed") && OPERATORS.contains(&"ss"));
        assert!(OPERATORS.contains(&"band"));
        assert!(OPERATORS.contains(&"gain"));
    }

    #[test]
    fn band_sets_the_render_band_and_raw_turns_it_off() {
        let band = |s: &str| evaluate_with_band(&parse(s), 500.0, 2000.0, &[]).1;
        assert_eq!(band("grid 1"), None);
        assert_eq!(
            band("band 200 3000 | grid 1"),
            Some(Band {
                low: 200.0,
                high: 3000.0
            })
        );
        assert_eq!(band("band 200 3000 | band raw | grid 1"), None);
        // The band does not change the edit list: it is the renderer's step.
        assert_eq!(
            places("band 200 3000 | grid 1", 2000.0),
            places("grid 1", 2000.0)
        );
        // A malformed band is dropped with a note and keeps the old band.
        let s = parse("band 200 3000 | band 3000 200");
        assert_eq!(s.notes.len(), 1, "{:?}", s.notes);
        assert!(
            s.notes[0].contains("the band is unchanged"),
            "{:?}",
            s.notes
        );
        assert_eq!(
            band("band 200 3000 | band 3000 200"),
            Some(Band {
                low: 200.0,
                high: 3000.0
            })
        );
        // The band is one render-wide setting shared with `mix` (like `stretch`): the last statement wins.
        assert_eq!(
            band("band 200 3000 | grid 1 | mix \"band raw | pat bembe\""),
            None
        );
    }

    fn places(s: &str, total: f64) -> Vec<i64> {
        evaluate(&parse(s), 500.0, total)
            .iter()
            .map(|e| e.place_ms)
            .collect()
    }

    #[test]
    fn mute_drops_only_the_grains_on_the_listed_beats_of_each_window() {
        // tresillo over 2 beats (cycle 1000 ms): hits 0, 375, 750 per cycle; mute 1 drops offset 0.
        assert_eq!(
            places("grid 1 | pat tresillo | mute 1", 2000.0),
            [375, 750, 1375, 1750]
        );
        // mute 2 drops the grains on beat 2 (offset 500), none here.
        assert_eq!(
            places("grid 1 | pat tresillo | mute 2", 2000.0),
            [0, 375, 750, 1000, 1375, 1750]
        );
    }

    #[test]
    fn mute_past_the_window_or_without_a_window_says_so() {
        let notes = |src: &str| {
            let mut mix = MixSettings {
                stretch: 1.0,
                band: None,
            };
            let mut notes = Vec::new();
            let s = parse(src);
            let _ = run(
                &s,
                500.0,
                2000.0,
                &[],
                RunStart {
                    seed: 0,
                    grain: Grain::default_for(500.0),
                    length_ms: 500.0,
                    in_mix: false,
                    resolve_ranges: true,
                },
                &mut mix,
                &mut notes,
            );
            notes
        };
        // grid 1 windows are one beat (500 ms here), so beat 2 (offset 500) is past the window.
        let n = notes("grid 1 | mute 2");
        assert_eq!(n.len(), 1, "{n:?}");
        assert_eq!(
            n[0],
            "'mute 2': beat 2 is past the window (it has beats 1 to 1); that beat is ignored"
        );
        // A beat inside the window that removed nothing says so: tresillo's hits are 0, 375, 750 ms in a
        // 1000 ms cycle, so no hit sits on beat 2 (500 ms) and `mute 2` leaves all six grains (LANGUAGE #2230).
        let n = notes("grid 1 | pat tresillo | mute 2");
        assert_eq!(n.len(), 1, "{n:?}");
        assert_eq!(
            n[0],
            "'mute 2': no grain starts on that beat, so nothing was removed (the window has beats 1 to 2; a hit between beats stays)"
        );
        // grid 2 has one grain per window, at its start: mute 2 removes nothing.
        assert_eq!(notes("grid 2 | mute 2").len(), 1);
        // A beat that does remove grains says nothing.
        assert!(notes("grid 1 | pat tresillo | mute 1").is_empty());
        // Beats inside the window say nothing when they took a grain.
        assert!(notes("grid 1 | mute 1").is_empty());
        // A mixed list notes only the beat past the window; the grains are unchanged by the note.
        assert_eq!(notes("grid 1 | mute 1,2").len(), 1);
        assert_eq!(
            notes("mute 2"),
            ["'mute 2': mute needs a grid, euclid, poly or pat before it; the list is unchanged"]
        );
        // `mix` adds layers but does not change the window: the outer `grid 1` stays 1 beat even
        // though the inner `pat` is 2 beats, and a bare `mix` leaves no window at all.
        assert_eq!(
            notes("grid 1 | mix \"pat x... cyc 2\" | mute 2"),
            ["'mute 2': beat 2 is past the window (it has beats 1 to 1); that beat is ignored"]
        );
        assert_eq!(
            notes("mix \"pat tresillo\" | mute 1"),
            ["'mute 1': mute needs a grid, euclid, poly or pat before it; the list is unchanged"]
        );
        assert_eq!(places("grid 1 | mute 2", 2000.0).len(), 4);
    }

    #[test]
    fn slice_longer_than_the_source_says_so_and_keeps_the_bytes() {
        let run_notes = |src: &str| {
            let mut mix = MixSettings {
                stretch: 1.0,
                band: None,
            };
            let mut notes = Vec::new();
            let s = parse(src);
            let _ = run(
                &s,
                500.0,
                2000.0,
                &[],
                RunStart {
                    seed: 0,
                    grain: Grain::default_for(500.0),
                    length_ms: 500.0,
                    in_mix: false,
                    resolve_ranges: true,
                },
                &mut mix,
                &mut notes,
            );
            notes
        };
        let n = run_notes("slice 999999999999 | grid 2");
        assert_eq!(n.len(), 1, "{n:?}");
        assert_eq!(
            n[0],
            "'slice 999999999999': slice is longer than the source (2000 ms); it plays to the source's end"
        );
        // A positive all-digit length too large for i64 is a huge slice, not a malformed form:
        // it clamps to the source with the same note as any other slice longer than the source.
        for (word, big) in [
            ("999999999999999999999999999", "999999999999999999999999999"),
            (
                "999999999999999999999999999ms",
                "999999999999999999999999999ms",
            ),
            (
                "*999999999999999999999999999",
                "*999999999999999999999999999",
            ),
        ] {
            let n = run_notes(&format!("slice {word} | grid 2"));
            assert_eq!(
                n,
                [format!(
                    "'slice {big}': slice is longer than the source (2000 ms); it plays to the source's end"
                )],
                "{word}"
            );
        }
        // A clamped slice after the last placement reaches no grain: print only the position
        // note, not "it plays to the source's end" beside "it does not change grid's grains"
        // (novice PROGRAM #2718). A placement after the slice consumes it, so only the length
        // note stays: the later placement's grains get the slice, so "put slice before grid" is
        // false there.
        let after = run_notes("grid 1 | pat tresillo | slice 999999999");
        assert_eq!(after.len(), 1, "{after:?}");
        assert!(
            after[0].contains("'slice 999999999' (statement 3) comes after pat"),
            "{after:?}"
        );
        assert!(!after[0].contains("longer than the source"), "{after:?}");
        let later = run_notes("grid 1 | slice 999999999 | grid 2");
        assert_eq!(later.len(), 1, "{later:?}");
        assert!(later[0].contains("longer than the source"), "{later:?}");
        assert!(!later[0].contains("comes after"), "{later:?}");
        // A run that ends with no grains writes nothing, so "it plays to the source's end" is
        // false: a zero-hit euclid, a mute that takes every grain, or a mix layer that adds none
        // drops the length note (the slice itself is still clamped).
        assert!(run_notes("slice 999999999999 | euclid 0 8").is_empty());
        assert!(run_notes("slice 999999999999 | grid 1 | mute 1").is_empty());
        assert!(run_notes("slice 999999999999 | mute 1").is_empty());
        assert!(run_notes("grid 1 | slice 999999999999 | pat x... | mute 1").is_empty());
        // A later grid replaces the earlier grid's overflow note, shifting the clamped note's
        // index; the stale index must not keep the length note alive when the run ends empty (#2817).
        let grid_replaced = run_notes("grid 24 | slice 999999999999 | grid 2 | mute 1,2");
        assert!(grid_replaced.is_empty(), "{grid_replaced:?}");
        // A pat replacing the grid keeps the rewritten grid note (no "1 grain"), and the clamped
        // length note is still dropped when mute leaves no grains (#2817/#2868).
        let pat_replaced =
            run_notes("grid 24 | slice 999999999999 | mix \"pat tresillo\" | pat x | mute 1");
        assert_eq!(pat_replaced.len(), 1, "{pat_replaced:?}");
        assert!(
            pat_replaced[0].contains("a later pat replaces its list"),
            "{pat_replaced:?}"
        );
        assert!(
            !pat_replaced[0].contains("plays to the source's end"),
            "{pat_replaced:?}"
        );
        let mixed_euclid = run_notes("slice 999999999999 | mix \"euclid 0 8\"");
        assert_eq!(mixed_euclid.len(), 1, "{mixed_euclid:?}");
        assert!(
            mixed_euclid[0].contains("the quoted script placed no grains"),
            "{mixed_euclid:?}"
        );
        assert!(
            !mixed_euclid[0].contains("longer than the source")
                && !mixed_euclid[0].contains("plays to the source's end"),
            "{mixed_euclid:?}"
        );
        let mixed = run_notes("grid 1 | mix \"slice 999999999999 | euclid 0 8\"");
        assert_eq!(mixed.len(), 1, "{mixed:?}");
        assert!(
            mixed[0].contains("the quoted script placed no grains"),
            "{mixed:?}"
        );
        assert!(
            !mixed[0].contains("longer than the source")
                && !mixed[0].contains("plays to the source's end"),
            "{mixed:?}"
        );
        // A slice that fits, or exactly the source, says nothing.
        assert!(run_notes("slice 2000 | grid 2").is_empty());
        assert!(run_notes("slice 250 | grid 2").is_empty());
        // The grains are the same with or without the note: the renderer stops at the source's end.
        assert_eq!(
            places("slice 999999999999 | grid 2", 2000.0),
            places("slice 2000 | grid 2", 2000.0)
        );
        // The length is clamped too, not just noted: a grain can only ever read the source, and a
        // huge length would otherwise make the renderer plan a buffer for it (novice PROGRAM #2269:
        // `slice 5000000 | grid 1` on 24 s hung past 120 s and 1.3 GiB).
        let lengths = |src: &str| -> Vec<i64> {
            evaluate(&parse(src), 500.0, 2000.0)
                .iter()
                .map(|e| e.len_ms)
                .collect()
        };
        assert_eq!(
            lengths("slice 999999999999 | grid 2"),
            lengths("slice 2000 | grid 2")
        );
        assert!(lengths("slice 999999999999 | grid 2")
            .iter()
            .all(|&l| l == 2000));
        // On a source that is not a whole number of ms, a grain clamped to it rounds up: at 50 ms the
        // 20.5 ms source needs 21 ms of grain to reach its last frame (44100 Hz: 904 frames).
        let lengths_half = |src: &str| -> Vec<i64> {
            evaluate(&parse(src), 500.0, 20.5)
                .iter()
                .map(|e| e.len_ms)
                .collect()
        };
        assert!(lengths_half("slice 999999999999 | grid 2")
            .iter()
            .all(|&l| l == 21));
    }

    #[test]
    fn mute_matches_rounded_beat_times_on_a_fractional_cycle() {
        // 395 ms beat, jhaptal cycle 2.5 beats = 987.5 ms: beat 2 of cycle 0 is 395 ms but of
        // cycle 1 is 1382.5 -> 1383; the old offset-vs-integer-base match rounded 395.5 to 396
        // and kept half the beat-2 hits.
        let places_at = |s: &str, beat: f64, total: f64| -> Vec<i64> {
            evaluate(&parse(s), beat, total)
                .iter()
                .map(|e| e.place_ms)
                .collect()
        };
        let full = places_at("pat jhaptal", 395.0, 6000.0);
        let muted = places_at("pat jhaptal | mute 2", 395.0, 6000.0);
        assert_eq!(full.len() - muted.len(), 6, "full {full:?} muted {muted:?}");
        for gone in [395, 1383, 2370, 3358, 4345, 5333] {
            assert!(full.contains(&gone) && !muted.contains(&gone), "{gone}");
        }
        // A cycle boundary rounded down (every odd cycle of 1.001 beats at 395 ms) is still the
        // cycle's beat 1: `mute 1` empties the list, not just the cycles whose start is exact.
        assert_eq!(places_at("pat x... cyc 1.001", 395.0, 6000.0)[1], 395);
        assert!(places_at("pat x... cyc 1.001 | mute 1", 395.0, 6000.0).is_empty());
    }

    #[test]
    fn mute_matches_a_half_ms_beat_tie_in_the_slot_domain() {
        // 604.3 ms beat, 2-beat cycle, 8 slots of 151.075 ms: cycle 7's beat-2 hit is slot 60,
        // `60 * 151.075 = 9064.5 -> 9065`. Computing `7 * 1208.6 + 604.3` gave 9064.499999999998
        // and rounded to 9064, so `mute 2` kept that one grain. Every beat-2 hit must go.
        let places_at = |s: &str| -> Vec<i64> {
            evaluate(&parse(s), 604.3, 20.0 * 604.3)
                .iter()
                .map(|e| e.place_ms)
                .collect()
        };
        let full = places_at("pat xxxxxxxx cyc 2");
        let muted = places_at("pat xxxxxxxx cyc 2 | mute 2");
        assert!(full.contains(&9065), "{full:?}");
        assert_eq!(
            full.len() - muted.len(),
            10,
            "full {full:?} muted {muted:?}"
        );
        assert!(!muted.contains(&9065), "{muted:?}");
        for c in 0..10 {
            let beat2 = (c as f64 * 1208.6 + 604.3).round() as i64;
            assert!(!muted.contains(&beat2), "cycle {c}: {beat2}");
        }
    }

    #[test]
    fn mute_malformed_or_without_a_cycle_leaves_the_list_alone() {
        assert_eq!(places("grid 1 | pat tresillo | mute 0", 2000.0).len(), 6);
        assert_eq!(places("grid 1 | pat tresillo | mute x", 2000.0).len(), 6);
        // grid 1 windows are one beat long, so beat 1 of each window is every grain: mute 1 drops all.
        assert!(places("grid 1 | mute 1", 2000.0).is_empty());
        assert_eq!(places("grid 1 | mute 2", 2000.0).len(), 4);
        assert!(places("mute 1", 2000.0).is_empty());
    }

    #[test]
    fn mirror_tresillo_reverses_the_order_of_hits_inside_its_cycle() {
        // x..x..x. over 8 slots of 125 ms (2 beats at 500 ms): hits 0, 375, 750 become 125, 500, 875.
        assert_eq!(
            places("pat tresillo | mirror", 2000.0),
            [125, 500, 875, 1125, 1500, 1875]
        );
    }

    #[test]
    fn mirror_twice_gives_the_list_back() {
        assert_eq!(
            places("pat tresillo | mirror | mirror", 2000.0),
            places("pat tresillo", 2000.0)
        );
    }

    #[test]
    fn mirror_euclid_three_of_eight_over_one_beat() {
        // euclid 3 8 at 500 ms (slots of 62.5 ms): hits 0, 187.5, 375 become 63, 250, 438.
        assert_eq!(places("euclid 3 8 | mirror", 500.0), [63, 250, 438]);
    }

    #[test]
    fn mirror_grid_is_unchanged_and_no_cycle_leaves_the_list_alone() {
        assert_eq!(places("grid 1 | mirror", 2000.0), places("grid 1", 2000.0));
        assert!(places("mirror", 2000.0).is_empty());
        // A mix does not set the window, so a script whose only placement is inside `mix` has
        // no cycle for mirror to reflect in.
        assert_eq!(
            places("mix \"pat tresillo\" | mirror", 2000.0),
            places("mix \"pat tresillo\"", 2000.0)
        );
    }

    #[test]
    fn mirror_keeps_direction_and_source_time() {
        let edits = evaluate(&parse("pat tresillo | backwards 1 | mirror"), 500.0, 1000.0);
        assert!(edits.iter().all(|e| e.reversed));
        let src: Vec<Option<i64>> = edits.iter().map(|e| e.source_ms).collect();
        // Sorted by output time: the grain that now lands first was cut from the last hit.
        assert_eq!(src, [Some(750), Some(375), Some(0)]);
    }

    #[test]
    fn mirror_with_an_argument_is_dropped() {
        assert_eq!(
            places("pat tresillo | mirror 2", 2000.0),
            places("pat tresillo", 2000.0)
        );
    }

    #[test]
    fn mirror_stays_inside_the_cycle_for_a_mixed_layer_with_another_cycle() {
        // The outer `grid 1` cycle is 500 ms (one slot); the inner `pat ... cyc 4` has a hit at
        // 125 ms, a quarter of the outer cycle. Reflecting past slot 0 used to log -125 ms
        // (`grid 1 | mix "pat xx.............. cyc 4" | mirror` logged -302 on the beat fixture),
        // which the renderer silently clamped to 0. It now reflects within the cycle: 125 -> 375.
        let source = "grid 1 | mix \"pat xx.............. cyc 4\"";
        let one = parse(&format!("{source} | mirror"));
        let edits = evaluate(&one, 500.0, 2000.0);
        assert!(edits.iter().all(|e| e.place_ms >= 0), "{edits:?}");
        assert!(edits.iter().any(|e| e.place_ms == 375), "{edits:?}");
        assert!(!edits.iter().any(|e| e.place_ms == 125), "{edits:?}");
        // Mirror is still an involution over the merged list (the mixed grain goes back to 125).
        let twice = parse(&format!("{source} | mirror | mirror"));
        let original = evaluate(&parse(source), 500.0, 2000.0);
        assert_eq!(evaluate(&twice, 500.0, 2000.0), original);
    }

    #[test]
    fn mirror_dense_slots_stay_inside_their_cycle_and_double_back() {
        // euclid 1000 1000 at a 395 ms beat has a 0.395 ms slot. A hit at a cycle start used to
        // reflect to cycle - slot, round up to the next cycle's start, extend the list past the
        // source, and drift another cycle on the second mirror.
        // Six whole cycles (2370 ms): a partial last cycle would drop reflections past the end.
        let total = 6.0 * 395.0_f64;
        let original = evaluate(&parse("euclid 1000 1000"), 395.0, total);
        let once = evaluate(&parse("euclid 1000 1000 | mirror"), 395.0, total);
        let twice = evaluate(&parse("euclid 1000 1000 | mirror | mirror"), 395.0, total);
        let last_cycle_end = total.round() as i64;
        assert!(
            once.iter().all(|e| e.place_ms <= last_cycle_end),
            "{once:?}"
        );
        assert_eq!(once.len(), original.len());
        assert_eq!(twice, original);
    }

    #[test]
    fn mirror_twice_is_the_list_back_at_a_fractional_beat() {
        for beat in [500.0, 603.9, 604.3] {
            // Two complete cycles: the last cycle must not be cut off, or a reflection past the
            // source end is dropped (see mirror_drops_reflections_past_the_source_end).
            let total = 8.0 * beat;
            let back = evaluate(&parse("pat tresillo cyc 4 | mirror | mirror"), beat, total);
            let original = evaluate(&parse("pat tresillo cyc 4"), beat, total);
            assert_eq!(back, original, "beat {beat}");
            let once = evaluate(&parse("pat tresillo cyc 4 | mirror"), beat, total);
            assert!(
                once.iter().all(|e| e.place_ms >= 0),
                "beat {beat}: {once:?}"
            );
        }
    }

    #[test]
    fn mirror_twice_is_the_list_back_for_fractional_cycles() {
        // Cycles whose slots round non-uniformly (166.5 ms, 500.5 ms, 197.5 ms at the beat):
        // a cycle-start hit rounded down (or a .5-ms boundary) used to land in the previous
        // cycle on the second mirror or drift 1 ms per mirror.
        for (beat, cyc) in [(500.0, 0.333), (500.0, 1.001), (395.0, 0.5)] {
            let total = 4.0 * beat * cyc;
            let script = parse(&format!("pat x.x. cyc {cyc} | mirror | mirror"));
            let back = evaluate(&script, beat, total);
            let original = evaluate(&parse(&format!("pat x.x. cyc {cyc}")), beat, total);
            assert_eq!(back, original, "beat {beat}, cyc {cyc}");
            let once = evaluate(&parse(&format!("pat x.x. cyc {cyc} | mirror")), beat, total);
            assert_eq!(once.len(), original.len(), "beat {beat}, cyc {cyc}");
            assert!(
                once.iter().all(|e| e.place_ms >= 0),
                "beat {beat}, cyc {cyc}"
            );
        }
    }

    #[test]
    fn mirror_drops_reflections_past_the_source_end_and_clips_fill() {
        // 12 s at a 510 ms beat ends 780 ms into a 1020 ms tresillo cycle: the cycle's slot-0 hit
        // at 11220 ms reflects to 12113 ms, past the source, and used to extend the render.
        let original = evaluate(&parse("pat tresillo"), 510.0, 12000.0);
        let mirrored = evaluate(&parse("pat tresillo | mirror"), 510.0, 12000.0);
        assert_eq!(original.len(), 36);
        assert!(mirrored.iter().all(|e| e.place_ms < 12000), "{mirrored:?}");
        assert!(!mirrored.iter().any(|e| e.place_ms == 12113));
        // A filled grid reflects slots the same way and keeps every fill inside the source.
        let filled = evaluate(&parse("slice 300 | grid 2 fill | mirror"), 510.0, 11800.0);
        assert!(!filled.is_empty());
        for e in &filled {
            assert!(e.place_ms < 11800, "{e:?}");
            let span = e.fill_ms.expect("filled grain");
            assert!(span > 0 && e.place_ms + span <= 11800, "{e:?}");
        }
        assert!(filled
            .iter()
            .any(|e| e.place_ms == 11730 && e.fill_ms == Some(70)));
    }

    #[test]
    fn mirror_keeps_filled_slots_contiguous_when_rounded_widths_differ() {
        // At a 510 ms beat `slice 32 | grid 1 fill` has 16 slots per beat whose rounded widths
        // alternate 32/31 ms (`b_4 = 128`, `b_11 = 351`). A grain used to carry its old fill to
        // the reflected place, so the reversed slots left 1 ms gaps and overlaps in the timeline.
        let original = evaluate(&parse("slice 32 | grid 1 fill"), 510.0, 5100.0);
        let once = evaluate(&parse("slice 32 | grid 1 fill | mirror"), 510.0, 5100.0);
        let twice = evaluate(
            &parse("slice 32 | grid 1 fill | mirror | mirror"),
            510.0,
            5100.0,
        );
        for (name, list) in [("original", &original), ("mirrored", &once)] {
            assert_eq!(list.len(), 160, "{name}");
            let mut end = 0;
            for e in list {
                assert_eq!(e.place_ms, end, "{name}: gap or overlap at {e:?}");
                end = e.place_ms + e.fill_ms.expect("filled grain");
            }
            assert_eq!(end, 5100, "{name}: covers the source timeline");
        }
        assert_eq!(twice, original);
    }

    #[test]
    fn parse_notes_are_capped_with_a_count_and_every_dropped_statement_counted() {
        let script = parse(&"a|".repeat(MAX_SCRIPT_NOTES + 25));
        assert_eq!(
            script.notes.len(),
            MAX_SCRIPT_NOTES + 1,
            "{:?}",
            script.notes
        );
        assert!(script.notes[0].contains("unknown operator 'a'"));
        assert_eq!(
            script.notes[MAX_SCRIPT_NOTES],
            "25 more note(s) not shown: the script has more than 100 notes; fix the first ones or split the script"
        );
        assert_eq!(script.dropped_count, MAX_SCRIPT_NOTES + 25);
        assert_eq!(script.last_dropped, MAX_SCRIPT_NOTES + 25);
        // A script at the cap keeps every note with no summary line.
        let at_cap = parse(&"a|".repeat(MAX_SCRIPT_NOTES));
        assert_eq!(at_cap.notes.len(), MAX_SCRIPT_NOTES);
        assert!(!at_cap.notes.iter().any(|n| n.contains("not shown")));
    }

    #[test]
    fn script_with_more_than_max_statements_is_flagged_and_refused() {
        let mut at_cap = "mirror|".repeat(MAX_SCRIPT_STATEMENTS - 1);
        at_cap.push_str("mirror");
        let ok = parse(&at_cap);
        assert_eq!(ok.statements.len(), MAX_SCRIPT_STATEMENTS);
        assert!(!ok.too_many_statements);
        assert_eq!(ok.statement_limit_refusal(), None);

        let mut over = "mirror|".repeat(MAX_SCRIPT_STATEMENTS);
        over.push_str("mirror");
        let refused = parse(&over);
        assert_eq!(refused.statements.len(), MAX_SCRIPT_STATEMENTS);
        assert!(refused.too_many_statements);
        let msg = refused.statement_limit_refusal().expect("refusal");
        assert!(msg.contains("more than 100000 statements"), "{msg}");
    }

    #[test]
    fn a_mix_inner_script_counts_toward_the_statement_cap_and_cannot_bypass_it() {
        // The inner parse used to be truncated at 100000 statements and run, dropping `grid 2`.
        let mut inner_over = String::from("mix \"");
        inner_over.push_str(&"mirror|".repeat(MAX_SCRIPT_STATEMENTS));
        inner_over.push_str("grid 2\"");
        let refused = parse(&inner_over);
        assert!(refused.too_many_statements);
        let msg = refused.statement_limit_refusal().expect("refusal");
        assert!(msg.contains("more than 100000 statements"), "{msg}");

        // Outer and inner statements share one cap: 99998 slice fillers + 1 mix + 1 inner
        // statement is exactly 100000 and runs; one more filler is refused before evaluation.
        let mut at_cap = "slice 1|".repeat(MAX_SCRIPT_STATEMENTS - 2);
        at_cap.push_str("mix \"grid 2\"");
        let ok = parse(&at_cap);
        assert!(!ok.too_many_statements, "{:?}", ok.notes);
        assert_eq!(ok.statements.len(), MAX_SCRIPT_STATEMENTS - 1);
        assert!(!evaluate(&ok, 500.0, 4000.0).is_empty());

        let mut over = "slice 1|".repeat(MAX_SCRIPT_STATEMENTS - 1);
        over.push_str("mix \"grid 2\"");
        let refused = parse(&over);
        assert!(refused.too_many_statements);
        let msg = refused.statement_limit_refusal().expect("refusal");
        assert!(msg.contains("more than 100000 statements"), "{msg}");
    }

    #[test]
    fn cap_notes_folds_capped_layers_and_prefixed_summaries_into_one_summary() {
        let mut first: Vec<String> = (0..150).map(|i| format!("parse {i}")).collect();
        cap_notes(&mut first);
        assert_eq!(first.len(), MAX_SCRIPT_NOTES + 1);
        assert_eq!(first[MAX_SCRIPT_NOTES], note_summary(50));

        let mut second: Vec<String> = (0..150).map(|i| format!("run {i}")).collect();
        cap_notes(&mut second);
        let mut combined: Vec<String> = first.into_iter().chain(second).collect();
        cap_notes(&mut combined);
        assert_eq!(combined.len(), MAX_SCRIPT_NOTES + 1, "{combined:?}");
        assert!(combined[0].starts_with("parse 0"));
        assert_eq!(combined[MAX_SCRIPT_NOTES], note_summary(200));

        // A summary that a `mix` layer prefixed still counts its suppressed notes.
        let mut notes: Vec<String> = (0..MAX_SCRIPT_NOTES).map(|i| format!("keep {i}")).collect();
        notes.push(format!("statement 2's inner mix: {}", note_summary(50)));
        cap_notes(&mut notes);
        assert_eq!(notes.len(), MAX_SCRIPT_NOTES + 1);
        assert_eq!(notes[MAX_SCRIPT_NOTES], note_summary(50));
    }

    #[test]
    fn evaluation_notes_are_capped_and_many_statements_stay_linear() {
        // `mirror` before any placement raises one note per statement; the cap keeps the output
        // bounded and the running `placement_before` flag keeps this from rescanning the prefix.
        let script = parse(&"mirror|".repeat(2000));
        assert_eq!(script.statements.len(), 2000);
        let (list, notes) = evaluate_with_notes(&script, 500.0, 4000.0, &[]);
        assert!(list.is_empty());
        assert_eq!(notes.len(), MAX_SCRIPT_NOTES + 1, "{notes:?}");
        assert!(notes[0].contains("'mirror' (statement 1): no grains placed yet"));
        assert_eq!(
            notes[MAX_SCRIPT_NOTES],
            "1900 more note(s) not shown: the script has more than 100 notes; fix the first ones or split the script"
        );
        // The precomputed flag keeps the old meaning: after a placement the transform is quiet.
        let (_, quiet) =
            evaluate_with_notes(&parse("grid 1 | mirror | mirror"), 500.0, 4000.0, &[]);
        assert!(quiet.is_empty(), "{quiet:?}");
    }

    #[test]
    fn cap_note_keeps_both_ends_and_cuts_on_a_char_boundary() {
        let short = "grid needs a whole number".to_string();
        assert_eq!(cap_note(short.clone()), short);

        // Multibyte text across both cut points: the result must stay valid UTF-8, bounded, and
        // keep the statement start and the diagnosis tail.
        let mut long = String::from("note: 'bogus ");
        long.push_str(&"中".repeat(4_000));
        long.push_str("' (statement 1): unknown operator 'bogus' (dropped)");
        assert!(long.len() > MAX_NOTE_BYTES);
        let capped = cap_note(long.clone());
        assert!(capped.len() <= MAX_NOTE_BYTES, "len {}", capped.len());
        assert!(capped.starts_with("note: 'bogus "), "{capped}");
        assert!(
            capped.ends_with("unknown operator 'bogus' (dropped)"),
            "{capped}"
        );
        assert!(capped.contains("bytes omitted"), "{capped}");
        // Capping a capped note changes nothing, so parse then eval caps stay one bound.
        assert_eq!(cap_note(capped.clone()), capped);
    }

    #[test]
    fn a_long_dropped_statement_note_is_bounded() {
        let text = format!("bogus {}", "a".repeat(200_000));
        let script = parse(&text);
        assert_eq!(script.notes.len(), 1);
        let note = &script.notes[0];
        assert!(note.len() <= MAX_NOTE_BYTES, "note len {}", note.len());
        assert!(note.starts_with("'bogus aaa"), "{note}");
        assert!(
            note.contains("unknown operator 'bogus' (dropped)"),
            "{note}"
        );
        assert!(note.contains("bytes omitted"), "{note}");
    }
}
