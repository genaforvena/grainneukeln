//! Cyclic pattern engine: `pat`, `cyc`, `rot`, `acc` on the amc line (port of
//! `automixer/iterators/patterns.py`, the parser only).
//!
//! The Python module is the one resolver both the CLI and the TUI call. This port keeps that
//! shape: `resolve_pattern` returns `(pattern, cycle_beats, accents)` with rotation applied to
//! both the slot list and the accent map. The named library is the Python `NAMED_PATTERNS` table,
//! entry for entry (the notes are kept short here; the Python file is the long form).
//!
//! Not ported here: `describe` (a TUI listing string) and the render that consumes the pattern
//! (the quantized mixer's cycle timing is a separate render seam).

/// Hit glyphs of a slot string (Python `HIT_CHARS`).
const HIT_CHARS: &str = "xX1#o";
/// Rest glyphs of a slot string (Python `REST_CHARS`).
const REST_CHARS: &str = ".-_0";
/// Separators ignored inside a slot string (Python `IGNORE_CHARS`).
const IGNORE_CHARS: &str = " \t|,;";

/// One library entry: slot string, beats per cycle, optional dB accent map (cycled over the pattern).
pub struct Named {
    pub name: &'static str,
    pub pat: &'static str,
    pub cyc: f64,
    pub acc: Option<&'static str>,
    /// Python `note`: the one-line description `amc pat list` prints.
    pub note: &'static str,
}

/// Python `NAMED_PATTERNS`, in source order. Each entry is an accent skeleton, not a transcription.
pub const NAMED_PATTERNS: &[Named] = &[
    Named {
        name: "tresillo",
        pat: "x..x..x.",
        cyc: 2.0,
        acc: None,
        note: "3+3+2 — the ubiquitous West African / Cuban cell",
    },
    Named {
        name: "cinquillo",
        pat: "x.xx.xx.",
        cyc: 2.0,
        acc: None,
        note: "the tresillo's filled-in 5-stroke cousin",
    },
    Named {
        name: "bembe",
        pat: "x.xx.x.xx.x.",
        cyc: 4.0,
        acc: Some("0,-9,-5"),
        note: "the 7-stroke standard bell (Ewe/Yoruba 12/8) — E(7,12) at its canonical rotation, accented on the triplet heads",
    },
    Named {
        name: "bell6",
        pat: "x.xx.x",
        cyc: 2.0,
        acc: None,
        note: "the short bell — the standard bell's 6-pulse cousin",
    },
    Named {
        name: "clave32",
        pat: "x..x..x...x.x...",
        cyc: 4.0,
        acc: None,
        note: "son clave, 3-2",
    },
    Named {
        name: "clave23",
        pat: "..x.x...x..x..x.",
        cyc: 4.0,
        acc: None,
        note: "son clave, 2-3 (clave32 rotated by half a cycle)",
    },
    Named {
        name: "rumba32",
        pat: "x..x...x..x.x...",
        cyc: 4.0,
        acc: None,
        note: "rumba clave, 3-2",
    },
    Named {
        name: "bossa",
        pat: "x..x..x...x..x..",
        cyc: 4.0,
        acc: None,
        note: "bossa-nova clave",
    },
    Named {
        name: "shiko",
        pat: "x...x.x...x.x...",
        cyc: 4.0,
        acc: None,
        note: "shiko bell (Nigeria)",
    },
    Named {
        name: "soukous",
        pat: "x..x..x...xx....",
        cyc: 4.0,
        acc: None,
        note: "soukous bell (Congo)",
    },
    Named {
        name: "gnawa",
        pat: "xxxxxxxxxxxx",
        cyc: 4.0,
        acc: Some("0,-11,-8"),
        note: "qraqeb — a continuous 12/8 triplet stream carried entirely by accent",
    },
    Named {
        name: "maqsum",
        pat: "xx.xx.x.",
        cyc: 2.0,
        acc: Some("0,-8,-8,-8,0,-8,-8,-8"),
        note: "Egyptian maqsum — DUM on 1 and 5, taks between",
    },
    Named {
        name: "teental",
        pat: "xxxxxxxxxxxxxxxx",
        cyc: 4.0,
        acc: Some("0,-8,-8,-8,-3,-8,-8,-8,-14,-11,-11,-11,-3,-8,-8,-8"),
        note: "tintal, 16 matras (4+4+4+4) — sam on 1, KHALI (open) at 9",
    },
    Named {
        name: "jhaptal",
        pat: "xxxxxxxxxx",
        cyc: 2.5,
        acc: Some("0,-8,-3,-8,-8,-14,-11,-3,-8,-8"),
        note: "jhaptal, 10 matras (2+3+2+3) — khali at 6",
    },
    Named {
        name: "rupak",
        pat: "xxxxxxx",
        cyc: 1.75,
        acc: Some("-12,-9,-9,0,-8,-3,-8"),
        note: "rupak, 7 matras (3+2+2) — begins on khali, sam is unaccented",
    },
    Named {
        name: "keherwa",
        pat: "xxxxxxxx",
        cyc: 2.0,
        acc: Some("0,-8,-8,-8,-12,-8,-8,-8"),
        note: "keherwa, 8 matras (4+4) — khali at 5",
    },
    Named {
        name: "dadra",
        pat: "xxxxxx",
        cyc: 1.5,
        acc: Some("0,-8,-8,-12,-8,-8"),
        note: "dadra, 6 matras (3+3)",
    },
    Named {
        name: "adi",
        pat: "x...x.x.",
        cyc: 2.0,
        acc: None,
        note: "Carnatic adi tala clap pattern, 8 aksharas (4+2+2)",
    },
    Named {
        name: "khandachapu",
        pat: "x.x..",
        cyc: 1.25,
        acc: None,
        note: "Carnatic khanda chapu, 5 (2+3)",
    },
    Named {
        name: "misrachapu",
        pat: "x..x.x.",
        cyc: 1.75,
        acc: None,
        note: "Carnatic misra chapu, 7 (3+2+2)",
    },
    Named {
        name: "colotomic",
        pat: "x.x.x.x.x.x.x.x.",
        cyc: 4.0,
        acc: Some("0,-14,-9,-14,-5,-14,-9,-14,-5,-14,-9,-14,-5,-14,-9,-14"),
        note: "Javanese colotomic punctuation — gong on 1, kenong on the 4s, kempul between",
    },
    Named {
        name: "aksak9",
        pat: "+2,2,2,3",
        cyc: 2.25,
        acc: None,
        note: "9/8 aksak (2+2+2+3) — Turkish/Uzbek/Balkan limping meter",
    },
    Named {
        name: "aksak7",
        pat: "+2,2,3",
        cyc: 1.75,
        acc: None,
        note: "7/8 aksak (2+2+3)",
    },
    Named {
        name: "aksak5",
        pat: "+2,3",
        cyc: 1.25,
        acc: None,
        note: "5/8 aksak (2+3)",
    },
    Named {
        name: "jajinmori",
        pat: "x..x..x..x..",
        cyc: 4.0,
        acc: Some("0,-12,-12,-6,-12,-12,-3,-12,-12,-6,-12,-12"),
        note: "Korean 12/8 janggu cycle — four triplet groups, accent on 1 and 7",
    },
    Named {
        name: "buleria",
        pat: "..x..x.x.x.x",
        cyc: 4.0,
        acc: Some("-12,-12,-3,-12,-12,-3,-12,0,-12,-3,-12,-3"),
        note: "flamenco compas of 12 — accents on 12, 3, 6, 8, 10, written from beat 1 so the cycle's strongest stroke (12) lands last",
    },
    Named {
        name: "freylekhs",
        pat: "+3,3,2",
        cyc: 2.0,
        acc: None,
        note: "klezmer freylekhs/bulgar — the 3+3+2 of an 8/8 dance bar (the tresillo cell reached from the Ashkenazi side, not the Caribbean one)",
    },
    Named {
        name: "polka2",
        pat: "x.x.",
        cyc: 1.0,
        acc: Some("0,-12,-6,-12"),
        note: "duple 2/4 dance pulse — polka, csardas, kamarinskaya",
    },
    Named {
        name: "reel",
        pat: "x...x...",
        cyc: 2.0,
        acc: Some("0,-12,-8,-12,-4,-12,-8,-12"),
        note: "Irish/Scots reel — straight 4/4, the bar's two halves unequal in weight",
    },
    Named {
        name: "jig",
        pat: "x..x..",
        cyc: 2.0,
        acc: Some("0,-12,-12,-4,-12,-12"),
        note: "double jig — 6/8, two dotted beats",
    },
    Named {
        name: "polska",
        pat: "+3,2,3",
        cyc: 2.0,
        acc: None,
        note: "Swedish/Norwegian polska — three beats of DELIBERATELY uneven length, the shape a euclidean generator can never produce",
    },
    Named {
        name: "tarantella",
        pat: "xxxxxx",
        cyc: 2.0,
        acc: Some("0,-10,-10,-4,-10,-10"),
        note: "southern Italian tarantella — a continuous 6/8 tambourine stream carried by accent, like gnawa one ring west",
    },
    Named {
        name: "waltz3",
        pat: "x..",
        cyc: 1.0,
        acc: Some("0,-10,-10"),
        note: "3/4 — waltz, laendler",
    },
    Named {
        name: "habanera",
        pat: "x..x.x.x",
        cyc: 2.0,
        acc: Some("0,-12,-12,-5,-12,-8,-12,-8"),
        note: "habanera/tango cell — dotted quarter, eighth, two quarters; the lineage fado and tango share",
    },
    Named {
        name: "surdo",
        pat: "xx",
        cyc: 1.0,
        acc: Some("-10,0"),
        note: "Brazilian surdo — the essential inversion: the DOWNBEAT is the weak one and the stroke that carries samba lands on 2",
    },
    Named {
        name: "sesquialtera",
        pat: "x..xx.x.xx..",
        cyc: 4.0,
        acc: Some("0,-12,-12,-4,-4,-12,-6,-12,-4,-6,-12,-12"),
        note: "the 6/8-against-3/4 hemiola of son jarocho / huapango — the union of both groupings' accents in one 12-pulse cycle",
    },
    Named {
        name: "huayno",
        pat: "x.xx",
        cyc: 1.0,
        acc: Some("0,-12,-6,-8"),
        note: "Andean huayno — eighth plus two sixteenths, the limp that names the dance",
    },
    Named {
        name: "sheshohasht",
        pat: "x..x.x",
        cyc: 2.0,
        acc: Some("0,-12,-12,-4,-12,-6"),
        note: "Persian shesh-o-hasht — the 6/8 dombak figure",
    },
];

/// Python `describe(name)`: one `amc pat list` row without the two-space indent. Glyphs, hit count and
/// length, `cyc`, an `acc` marker and the note, in Python's column widths.
pub fn describe(entry: &Named) -> Result<String, String> {
    let pat = parse_pattern(entry.pat)?;
    let glyphs: String = pat
        .iter()
        .map(|&v| if v != 0 { 'x' } else { '.' })
        .collect();
    let hits = pat.iter().filter(|&&v| v != 0).count();
    let acc = if entry.acc.is_some() {
        "  acc"
    } else {
        "     "
    };
    Ok(format!(
        "{:<12} {:<18} {:>2}/{:<3} cyc {}{}  {}",
        entry.name,
        glyphs,
        hits,
        pat.len(),
        entry.cyc,
        acc,
        entry.note
    ))
}

/// The `amc pat list` table: every named pattern, sorted by name (Python `sorted(NAMED_PATTERNS)`).
pub fn pattern_list() -> Result<Vec<String>, String> {
    let mut sorted: Vec<&Named> = NAMED_PATTERNS.iter().collect();
    sorted.sort_by_key(|n| n.name);
    sorted
        .into_iter()
        .map(|n| describe(n).map(|row| format!("  {row}")))
        .collect()
}

/// The user-facing pattern reference: the named library rows plus the slot-string alphabet and
/// the `pat` options. One source for `gk patterns`, the REPL `:patterns` command and a `pat list`
/// note, so all three say the same thing.
pub fn pattern_help() -> String {
    let mut out = format!(
        "Built-in pattern names for `pat NAME` ({} entries, cycle in beats):\n",
        NAMED_PATTERNS.len()
    );
    match pattern_list() {
        Ok(rows) => {
            for row in rows {
                out.push_str(&row);
                out.push('\n');
            }
        }
        Err(e) => out.push_str(&format!("  (pattern table unavailable: {e})\n")),
    }
    out.push_str(
        "Slot string for `pat SLOTS`: hits x X 1 # o, rests . - _ 0; spaces, | , ; are ignored.\n\
         Additive meter: `pat +2,2,3`. Options: `cyc C` (beats), `rot N` (slots), `acc K1,K2,...` (dB).\n\
         Ranges: `pat tresillo @ 25..50` touches only that part (`@` percent, s seconds or b beats);\n\
         add `from C..D` to read material from another part, e.g. `pat tresillo @ 0..25 from 50..75`.\n",
    );
    out
}

fn named(name: &str) -> Option<&'static Named> {
    let key = name.trim().to_lowercase();
    NAMED_PATTERNS.iter().find(|n| n.name == key)
}

/// The longest pattern accepted, in slots. A pattern is a `Vec<u8>` of one byte per slot, so an
/// additive meter like `+9999999999,1` would build a ten-gigabyte vector before any note could be said.
pub const MAX_PATTERN_SLOTS: usize = 1 << 20;

/// Python `additive(groups)`: one hit at the head of each group (`[2,2,2,3]` -> `x.x.x.x..`).
pub fn additive(groups: &[i64]) -> Result<Vec<u8>, String> {
    if groups.is_empty() || groups.iter().any(|g| *g <= 0) {
        return Err(format!("additive groups must all be >= 1, got {groups:?}"));
    }
    let total: i64 = groups.iter().sum();
    if total > MAX_PATTERN_SLOTS as i64 {
        return Err(format!(
            "pattern too long: {total} slots, the limit is {MAX_PATTERN_SLOTS}"
        ));
    }
    let mut pattern = Vec::with_capacity(total as usize);
    for g in groups {
        pattern.push(1);
        pattern.extend(std::iter::repeat_n(0, (*g - 1) as usize));
    }
    Ok(pattern)
}

/// Python `parse_pattern(spec)`: an additive meter `+2,2,3`, a library name (case-insensitive), or
/// a slot string (`x..x`, `10010010`). Errors are the Python `PatternError` messages.
pub fn parse_pattern(spec: &str) -> Result<Vec<u8>, String> {
    let raw = spec.trim();
    if raw.is_empty() {
        return Err("empty pattern".to_string());
    }
    if let Some(rest) = raw.strip_prefix('+') {
        let groups: Result<Vec<i64>, String> = rest
            .replace(';', ",")
            .split(',')
            .filter(|g| !g.trim().is_empty())
            .map(|g| {
                g.trim()
                    .parse::<i64>()
                    .map_err(|_| format!("unknown pattern {raw:?}: {g:?} is not a group size"))
            })
            .collect();
        return additive(&groups?);
    }
    if let Some(entry) = named(raw) {
        return parse_pattern(entry.pat);
    }
    let mut pattern = Vec::new();
    for ch in raw.chars() {
        if IGNORE_CHARS.contains(ch) {
            continue;
        }
        if HIT_CHARS.contains(ch) {
            pattern.push(1);
        } else if REST_CHARS.contains(ch) {
            pattern.push(0);
        } else {
            return Err(format!(
                "unknown pattern {raw:?}: not a library name or slot string; {ch:?} is not a slot character \
                 (hits {HIT_CHARS:?}, rests {REST_CHARS:?})"
            ));
        }
    }
    if pattern.is_empty() {
        return Err(format!("pattern {raw:?} has no slots"));
    }
    if !pattern.contains(&1) {
        return Err(format!(
            "pattern {raw:?} has no hits — a silent cycle renders nothing"
        ));
    }
    Ok(pattern)
}

/// Python `parse_accents(spec)`: a comma/semicolon list of dB gains, 0 = full strength.
pub fn parse_accents(spec: &str) -> Result<Vec<f64>, String> {
    let raw = spec.trim();
    if raw.is_empty() {
        return Err("empty accent map".to_string());
    }
    let mut out = Vec::new();
    for tok in raw.replace(';', ",").split(',') {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        let v: f64 = match tok.parse() {
            Ok(v) => v,
            Err(_) => {
                // `acc 0, -6 extra` and `acc 1 2`: a token with a space is either an extra
                // word after valid numbers (`extra`) or numbers missing their comma.
                let pieces: Vec<&str> = tok.split_whitespace().collect();
                if pieces.len() > 1 {
                    if let Some(bad) = pieces
                        .iter()
                        .find(|p| !p.parse::<f64>().is_ok_and(|v| v.is_finite()))
                    {
                        if bad.parse::<f64>().is_ok_and(|v| !v.is_finite()) {
                            return Err(format!(
                                "accent map {raw:?}: {bad:?} is not a finite dB number"
                            ));
                        }
                        return Err(format!(
                            "accent map {raw:?}: {bad:?} is not a dB number (acc K1,K2,...)"
                        ));
                    }
                    return Err(format!(
                        "accent map {raw:?}: entries need commas between numbers, got {tok:?} (acc 0,-6)"
                    ));
                }
                return Err(format!("accent map {raw:?}: {tok:?} is not a dB number"));
            }
        };
        if !v.is_finite() {
            return Err(format!(
                "accent map {raw:?}: {tok:?} is not a finite dB number"
            ));
        }
        out.push(v);
    }
    if out.is_empty() {
        return Err(format!("accent map {raw:?} has no values"));
    }
    Ok(out)
}

/// Python `rotate(seq, r)`: left rotation by `r` (negative goes right), `r` taken modulo the length.
pub fn rotate<T: Clone>(seq: &[T], r: i64) -> Vec<T> {
    if seq.is_empty() {
        return Vec::new();
    }
    let k = r.rem_euclid(seq.len() as i64) as usize;
    let mut out = seq[k..].to_vec();
    out.extend_from_slice(&seq[..k]);
    out
}

/// `(pattern, cycle_beats, accents)` as returned by [`resolve_pattern`].
pub type Resolved = (Vec<u8>, f64, Option<Vec<f64>>);

/// Python `resolve_pattern(pat_spec, cyc, rot, acc)`: `(pattern, cycle_beats, accents)`, with the
/// rotation applied to both the pattern and the accent map. `cyc` and `acc` fall back to the named
/// entry only where the caller passed nothing, so an explicit value always wins.
pub fn resolve_pattern(
    pat_spec: &str,
    cyc: Option<f64>,
    rot: i64,
    acc: Option<&str>,
) -> Result<Resolved, String> {
    let pattern = parse_pattern(pat_spec)?;
    let entry = named(pat_spec);
    let cyc = cyc.or(entry.map(|e| e.cyc));
    let cycle_beats = cyc.unwrap_or(1.0);
    if !(cycle_beats.is_finite() && cycle_beats > 0.0) {
        return Err(format!("cyc must be a finite value > 0, got {cycle_beats}"));
    }
    let acc_spec = acc.or(entry.and_then(|e| e.acc));
    let mut accents = match acc_spec {
        Some(spec) => Some(parse_accents(spec)?),
        None => None,
    };
    // Cycle a short map up to the pattern length BEFORE rotating, so a rotation never shears the
    // map against the pattern it travels with.
    if let Some(map) = accents.as_mut() {
        if map.len() != pattern.len() {
            let cycled: Vec<f64> = (0..pattern.len()).map(|i| map[i % map.len()]).collect();
            *map = cycled;
        }
    }
    let (pattern, accents) = if rot != 0 {
        (rotate(&pattern, rot), accents.map(|a| rotate(&a, rot)))
    } else {
        (pattern, accents)
    };
    Ok((pattern, cycle_beats, accents))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(s: &str) -> Vec<u8> {
        s.chars().map(|c| if c == 'x' { 1 } else { 0 }).collect()
    }

    #[test]
    fn an_additive_meter_past_the_slot_cap_is_an_error_not_a_huge_allocation() {
        // +9999999999,1 used to build a ten-gigabyte vector here and hang every caller.
        let err = additive(&[9999999999, 1]).expect_err("over the cap");
        assert!(err.contains("pattern too long"), "{err}");
        assert!(parse_pattern("+9999999999,1").is_err());
        // At the cap is accepted: 1048576 slots.
        assert_eq!(
            additive(&[MAX_PATTERN_SLOTS as i64]).unwrap().len(),
            MAX_PATTERN_SLOTS
        );
    }

    #[test]
    fn grammar_matches_python_test_patterns_section_1() {
        assert_eq!(parse_pattern("x..x..x.").unwrap(), [1, 0, 0, 1, 0, 0, 1, 0]);
        assert_eq!(parse_pattern("10010010").unwrap(), [1, 0, 0, 1, 0, 0, 1, 0]);
        assert_eq!(parse_pattern("x--x--x-").unwrap(), [1, 0, 0, 1, 0, 0, 1, 0]);
        assert_eq!(
            parse_pattern("x..x | ..x.").unwrap(),
            [1, 0, 0, 1, 0, 0, 1, 0]
        );
        assert_eq!(parse_pattern("+3,3,2").unwrap(), [1, 0, 0, 1, 0, 0, 1, 0]);
        assert_eq!(
            additive(&[2, 2, 2, 3]).unwrap(),
            [1, 0, 1, 0, 1, 0, 1, 0, 0]
        );
        assert_eq!(
            parse_pattern("tresillo").unwrap(),
            parse_pattern("TRESILLO").unwrap()
        );
        assert!(parse_pattern("zzz").is_err());
        assert!(parse_pattern("........").is_err());
    }

    #[test]
    fn library_is_well_formed() {
        assert!(NAMED_PATTERNS.len() >= 15);
        for n in NAMED_PATTERNS {
            let pat = parse_pattern(n.pat).unwrap_or_else(|e| panic!("{}: {e}", n.name));
            assert!(pat.contains(&1), "{}: no hits", n.name);
            assert!(n.cyc > 0.0, "{}: cyc <= 0", n.name);
            if let Some(acc) = n.acc {
                let len = parse_accents(acc).unwrap().len();
                assert!(
                    len == pat.len() || pat.len().is_multiple_of(len),
                    "{}",
                    n.name
                );
            }
        }
    }

    #[test]
    fn named_shapes() {
        assert_eq!(parse_pattern("bembe").unwrap(), bits("x.xx.x.xx.x."));
        let hits: Vec<usize> = parse_pattern("clave32")
            .unwrap()
            .iter()
            .enumerate()
            .filter(|(_, v)| **v == 1)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(hits, [0, 3, 6, 10, 12]);
        let teental = parse_pattern("teental").unwrap();
        assert_eq!(teental.len(), 16);
        assert!(teental.iter().all(|v| *v == 1));
    }

    #[test]
    fn rotation_moves_pattern_and_accents_together() {
        assert_eq!(rotate(&[1, 0, 0, 1], 1), [0, 0, 1, 1]);
        assert_eq!(rotate(&[1, 0, 0, 1], 0), [1, 0, 0, 1]);
        assert_eq!(rotate(&[1, 0, 0, 1], 5), rotate(&[1, 0, 0, 1], 1));
        assert_eq!(rotate(&[1, 0, 0, 1], -1), [1, 1, 0, 0]);
        let (p0, _, a0) = resolve_pattern("bembe", None, 0, None).unwrap();
        let (pr, _, ar) = resolve_pattern("bembe", None, 2, None).unwrap();
        assert_eq!(pr, rotate(&p0, 2));
        assert_eq!(ar.unwrap(), rotate(&a0.unwrap(), 2));
    }

    #[test]
    fn resolve_uses_library_defaults_only_when_unset() {
        let (_, cyc, acc) = resolve_pattern("bembe", None, 0, None).unwrap();
        assert_eq!(cyc, 4.0);
        assert_eq!(acc.unwrap().len(), 12);
        let (_, cyc, _) = resolve_pattern("bembe", Some(2.0), 0, None).unwrap();
        assert_eq!(cyc, 2.0);
        assert!(resolve_pattern("x..x", Some(0.0), 0, None).is_err());
    }

    #[test]
    fn non_finite_accents_and_cycle_are_rejected() {
        // `pat tresillo acc nan` used to parse NaN and render a silent all-zero WAV with exit 0.
        for bad in ["nan", "NaN", "inf", "-inf", "infinity", "0,nan"] {
            assert!(
                parse_accents(bad).is_err(),
                "accent map {bad:?} must be rejected"
            );
        }
        assert!(resolve_pattern("x..x", Some(f64::NAN), 0, None).is_err());
        assert!(resolve_pattern("x..x", Some(f64::INFINITY), 0, None).is_err());
        assert_eq!(parse_accents("0,-9,-5").unwrap(), [0.0, -9.0, -5.0]);
        assert!(parse_accents("0, -6 extra")
            .unwrap_err()
            .contains("\"extra\" is not a dB number"));
        assert!(parse_accents("1 2")
            .unwrap_err()
            .contains("entries need commas between numbers"));
    }
}
