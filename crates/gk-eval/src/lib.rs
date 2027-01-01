//! gk script evaluation and grain rendering, pure Rust.
//!
//! One script over one source: the source is analysed once ([`analyse`]), the script becomes an
//! edit list (gk-lang), and the list is played into one output buffer ([`render`]). This is the
//! seam the CLI (`gk -e`, `gk run`, `gk repl`) and a wasm build (`gk-web`) share: it does no file
//! I/O, so the caller decides where the WAV goes and what to do with the notes.
//!
//! The beat grid comes from the M1 beat list, `pick onset` reads the source's onset list
//! (gk-onset, raw positions), and grain speed is applied with gk-stretch's pitch-keeping
//! `change_tempo`.

use gk_audio::Audio;
use gk_lang::Edit;

/// The longest output [`render`] builds: 2^26 frames (about 25 min at 44.1 kHz, 512 MiB as f32
/// stereo). It bounds the render buffer on a small host: the old 2^29 ceiling let
/// `grid 1 | stretch 0.0005` on a 12 s 22050 Hz mono clip ask for a 2,069,216,980-byte f32 buffer
/// and abort with `memory allocation ... failed` when memory was capped. A `stretch` factor is
/// exact, so any positive factor reaches this check; a moderate factor on a short clip passes.
/// The limit bounds a runaway factor, not a real mix.
/// (A browser has a tighter memory budget than this; gk-web checks its own.)
pub const MAX_RENDER_FRAMES: usize = 1 << 26;

/// The most frames all stretched grains of one render may add up to: 2^22 frames (about 95 s of
/// grain audio at 44.1 kHz, ~1.5 s of release phase-vocoder work on the dev host). The output end
/// alone does not bound this: `grid 1 | speed 0.0005` on a 1 s 8 kHz clip planned only 4M output
/// frames but asked two grains to stretch to 4M frames each (8M total, 3.1 s release); on a long
/// clip with many grains the total grows unbounded. Past this cap the run is refused with both
/// numbers instead of spending minutes in `change_tempo`.
pub const MAX_STRETCH_FRAMES: usize = 1 << 22;

/// Frames one grain takes after its per-grain `speed` (0 when speed is unity, so no stretch work).
fn stretched_grain_frames(e: &Edit, rate: u32) -> usize {
    if e.speed_milli <= 0 || e.speed_milli == 1000 {
        return 0;
    }
    let input = gk_lang::ms_to_frames(e.len_ms.max(1), rate) as f64;
    let out = (input / (e.speed_milli as f64 / 1000.0)).round_ties_even();
    if !out.is_finite() || out >= usize::MAX as f64 {
        usize::MAX
    } else {
        out as usize
    }
}

/// Refuse a script whose stretched grains together pass [`MAX_STRETCH_FRAMES`].
fn check_stretch_work<'a>(
    edits: impl IntoIterator<Item = &'a Edit>,
    rate: u32,
) -> Result<(), String> {
    let mut total: usize = 0;
    for e in edits {
        let frames = stretched_grain_frames(e, rate);
        total = total.saturating_add(frames);
        if total > MAX_STRETCH_FRAMES {
            return Err(format!(
                "speed is too small: the stretched grains total {total} frames ({} s at {rate} Hz), past the {MAX_STRETCH_FRAMES}-frame stretch-work limit; use a larger speed",
                total / rate as usize
            ));
        }
    }
    Ok(())
}

/// Refuse a script whose every grain that would play rounds to 0 frames after `speed` (e.g.
/// `grid 2 | speed 1e300` or `speed 1000000`): `change_tempo` returned an empty grain for each
/// and the run wrote a silent file with exit 0. `gk lib --speed` already refuses this, naming the
/// grain frames and rate; the script render now says the same before allocating or writing.
fn check_speed_does_not_drop_every_grain<'a>(
    source_frames: usize,
    edits: impl IntoIterator<Item = &'a Edit>,
    rate: u32,
    window_ms: Option<i64>,
) -> Result<(), String> {
    let mut playing = 0usize;
    let mut first_input = 0usize;
    let mut any_survives = false;
    for e in edits {
        if window_ms.is_some_and(|limit| e.place_ms >= limit) {
            continue;
        }
        let start = e.source_ms.unwrap_or(e.place_ms);
        if start < 0 {
            continue;
        }
        let start_f = gk_lang::ms_to_frames(start, rate);
        if start_f >= source_frames {
            continue;
        }
        let want = gk_lang::ms_to_frames(e.len_ms.max(1), rate).max(1);
        let input = want.min(source_frames - start_f);
        let out = if e.speed_milli > 0 && e.speed_milli != 1000 {
            (input as f64 / (e.speed_milli as f64 / 1000.0)).round_ties_even()
        } else {
            input as f64
        };
        playing += 1;
        if playing == 1 {
            first_input = input;
        }
        if out >= 1.0 {
            any_survives = true;
        }
    }
    if playing > 0 && !any_survives {
        return Err(format!(
            "speed is too large: every grain would round to 0 frames at {rate} Hz (the first plays {first_input} input frames); use a smaller speed"
        ));
    }
    Ok(())
}

/// What a script needs from its source, computed once per source (a REPL session reuses it).
pub struct Analysis {
    pub total_ms: f64,
    pub beat_ms: f64,
}

/// The beat grid: the M1 beat list, then the grid's beat interval (beat_grid_floor gives 500 ms for noise).
pub fn analyse(source: &Audio) -> Analysis {
    let total_ms = source.frames() as f64 * 1000.0 / f64::from(source.sample_rate);
    let beats = gk_grid::beats::beats_ms(source);
    let grid = gk_grid::grid_ms(&beats, total_ms.round_ties_even());
    let beat_ms = gk_grains::beat_interval(&grid) as f64;
    Analysis { total_ms, beat_ms }
}

/// What one script run produced in memory: the rendered audio (already shaped, not yet levelled:
/// the caller levels and writes it as it does for every amc render), its edit list, the grain
/// count and every note (dropped statements, unapplied speed, ...).
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub audio: Audio,
    pub edits: Vec<Edit>,
    pub grains: usize,
    pub notes: Vec<String>,
}

/// Parse, evaluate and render one script over `source`. An `Err` carries its exit code and
/// message; notes come back in the `Ok` (and are folded into the message for the statements
/// dropped before a failure). `dump_wanted` only changes the message: a failed run says the
/// grain log was not written.
pub fn run_script(
    text: &str,
    source: &Audio,
    an: &Analysis,
    dump_wanted: bool,
) -> Result<Outcome, (u8, String)> {
    run_script_window(text, source, an, dump_wanted, None)
}

/// Whether `p` was dropped during evaluation (not at parse): its range-resolution note is in
/// `notes` with the same `'<written>' (statement N...)` prefix and the `(dropped)` suffix. Used
/// so the closing refusal says the statement was dropped instead of claiming it put no hits.
fn eval_dropped(notes: &[String], p: &gk_lang::Stmt) -> bool {
    let prefix = format!("'{}' (statement {}", p.written, p.number);
    notes.iter().any(|n| {
        n.strip_prefix(&prefix).is_some_and(|rest| {
            (rest.starts_with(')') || rest.starts_with(',')) && n.ends_with("(dropped)")
        })
    })
}

/// Render only the first `window_ms` of a script (the web page's auto-preview): the script is
/// evaluated over the whole source exactly as [`run_script`] does (same grid, seed and draws),
/// then only edits placed before the window are rendered, into a window-length buffer. A
/// snippet is a preview of the full take's start — it levels differently (loudness is global)
/// and ends mid-grain where the full take continues; it is never the full take. `None` renders
/// the whole take, byte-identical to [`run_script`].
pub fn run_script_window(
    text: &str,
    source: &Audio,
    an: &Analysis,
    dump_wanted: bool,
    window_ms: Option<i64>,
) -> Result<Outcome, (u8, String)> {
    let Evaluated {
        edits,
        band,
        onsets,
        mut notes,
    } = evaluate(text, source, an)?;
    if edits.is_empty() {
        let script = gk_lang::parse(text);
        let (total_ms, beat_ms) = (an.total_ms, an.beat_ms);
        let mut msg = if mute_removed_everything(&script, beat_ms, total_ms, &onsets) {
            "mute removed every grain: nothing to write".to_string()
        } else if !(beat_ms.is_finite() && beat_ms > 0.0) {
            // No beat interval (a source under the floor grid's 1 s, novice PROGRAM #2615):
            // every placement came out empty, so blaming a missing placement the user
            // already wrote (`grid 2`) is wrong — name the missing beat instead.
            format!(
                "no beat was found in a {:.1} s source; nothing written",
                total_ms / 1000.0
            )
        } else if let Some(p) = script
            .statements
            .iter()
            .rev()
            .find(|s| matches!(s.op.as_str(), "grid" | "euclid" | "pat" | "poly" | "mix"))
        {
            // A placement was written and ran but placed nothing: do not tell the user to add
            // a placement. Name the statement and why (`euclid 0 8` is a valid rest; a pattern
            // whose hits start past the source places none; an empty `mix` layer adds none).
            let stmt = if p.args.is_empty() {
                p.op.clone()
            } else {
                format!("{} {}", p.op, p.args.join(" "))
            };
            // Notes for a refused ranged placement quote only its arguments, so keep that text
            // for matching them; the closing line names the statement as written (with its range).
            let written = if p.range.is_some() {
                p.written.clone()
            } else {
                stmt.clone()
            };
            // A placement refused at the 65536-grain cap never ran: its note above says the list
            // is unchanged, so do not add the false "put no hits inside this source" claim.
            let cap_refused = notes.iter().any(|n| {
                n.contains("more than 65536")
                    && n.contains("the list is unchanged")
                    && (n.starts_with(&format!("'{stmt}':"))
                        || (p.op == "grid" && p.args.is_empty() && n.starts_with("'grid 2':")))
            });
            // Likewise a cycle too long to represent never ran: do not claim it put no hits
            // inside the source.
            let cycle_refused = notes.iter().any(|n| {
                n.contains("the cycle is too long to represent at this tempo")
                    && n.contains("the list is unchanged")
                    && n.starts_with(&format!("'{stmt}':"))
            });
            // A ranged placement dropped when its range was resolved (empty, reversed, outside
            // the track, empty after snapping, no beat grid) never ran: its note above says
            // `(dropped)`, so do not claim it put no hits inside its range.
            let dropped_at_eval = eval_dropped(&notes, p);
            if cap_refused {
                format!(
                    "the script placed no grains: '{written}' was refused at the 65536-grain cap; nothing written"
                )
            } else if cycle_refused {
                format!(
                    "the script placed no grains: '{written}' was refused: its cycle is too long to represent at this tempo; nothing written"
                )
            } else if dropped_at_eval {
                format!(
                    "the script placed no grains: '{written}' was dropped above; fix it and run again; nothing written"
                )
            } else if p.op == "euclid"
                && p.args.first().and_then(|w| w.parse::<i64>().ok()) == Some(0)
            {
                format!(
                    "the script placed no grains: '{written}' has 0 hits (a rest; write hits > 0 for grains); nothing written"
                )
            } else if p.op == "mix" {
                format!("the script placed no grains: '{written}' added no grains; nothing written")
            } else if p.range.is_some() {
                format!(
                    "the script placed no grains: '{written}' put no hits inside its range in this {} ms source; nothing written",
                    total_ms.round() as i64
                )
            } else {
                format!(
                    "the script placed no grains: '{written}' put no hits inside this {} ms source; nothing written",
                    total_ms.round() as i64
                )
            }
        } else if script.glued_placement {
            // Checked before last_dropped_placement, matching placement_error_for_seconds: a
            // glued line both triggers the glue flag and records a dropped placement, and the
            // separator advice is the one that fits both statements.
            "the script placed no grains: the dropped statement above glues two statements; separate them with '|'; nothing written"
                .to_string()
        } else if let Some(dropped) = &script.last_dropped_placement {
            // The user wrote a placement, but it was dropped at parse (bad pattern, bad args):
            // do not tell them to add a placement they already wrote. The note above says why.
            format!(
                "the script placed no grains: '{dropped}' was dropped above; fix it and run again; nothing written"
            )
        } else {
            "the script placed no grains: add a placement (grid, euclid, pat, poly, ...); nothing written"
                .to_string()
        };
        // A --dump-grains path is not written on this failure: say so, or its absence looks like a bug.
        if dump_wanted {
            msg.push_str(" (the grain log was not written)");
        }
        let msg = gk_lang::cap_note(msg);
        // The notes so far (a dropped statement, ...) stay in the message: a failed run never hides them.
        // They come first, so the reason reads after the line that caused it.
        let mut full = String::new();
        for note in &notes {
            full.push_str(&format!("note: {note}\n"));
        }
        full.push_str(&msg);
        return Err((2, full));
    }
    // A window past the last grain renders the whole take; only grains inside the window are
    // kept (and reported), so the preview's edit list is the full list filtered by place.
    let (audio, kept) = match window_ms {
        None => {
            let mut render_notes = Vec::new();
            let audio = render(source, &edits, band, &mut render_notes).map_err(|msg| (2, msg))?;
            notes.extend(render_notes);
            (audio, edits.len())
        }
        Some(window_ms) if window_ms >= edits.iter().map(|e| e.place_ms).max().unwrap_or(0) => {
            let mut render_notes = Vec::new();
            let audio = render(source, &edits, band, &mut render_notes).map_err(|msg| (2, msg))?;
            notes.extend(render_notes);
            (audio, edits.len())
        }
        Some(window_ms) => {
            let kept_edits: Vec<Edit> = edits
                .iter()
                .filter(|e| e.place_ms < window_ms)
                .cloned()
                .collect();
            let mut render_notes = Vec::new();
            let audio = render_window(source, &kept_edits, band, window_ms, &mut render_notes)
                .map_err(|msg| (2, msg))?;
            notes.extend(render_notes);
            (audio, kept_edits.len())
        }
    };
    // Render notes join the parse and evaluation notes of the same run, so keep the one cap.
    gk_lang::cap_notes(&mut notes);
    Ok(Outcome {
        audio,
        edits,
        grains: kept,
        notes,
    })
}

/// The same script without its `mute` statements: when that places grains, the muted script
/// removed every one of them (`pat x....... | mute 1`).
fn mute_removed_everything(
    script: &gk_lang::Script,
    beat_ms: f64,
    total_ms: f64,
    onsets: &[i64],
) -> bool {
    if !script.statements.iter().any(|s| s.op == "mute") {
        return false;
    }
    let unmuted = gk_lang::Script {
        statements: script
            .statements
            .iter()
            .filter(|s| s.op != "mute")
            .map(|s| gk_lang::Stmt {
                number: s.number,
                line: s.line,
                op: s.op.clone(),
                args: s.args.clone(),
                written: s.written.clone(),
                range: s.range.clone(),
                from: s.from.clone(),
            })
            .collect(),
        notes: Vec::new(),
        is_file: script.is_file,
        dropped_count: 0,
        last_dropped: 0,
        glued_placement: false,
        last_dropped_placement: None,
        too_many_statements: false,
    };
    !gk_lang::evaluate_with_onsets(&unmuted, beat_ms, total_ms, onsets).is_empty()
}

/// One script turned into what the render needs: its edit list, its band (if any), the onset
/// list it may reference, and the notes of the parse and evaluation.
pub struct Evaluated {
    pub edits: Vec<Edit>,
    pub band: Option<gk_lang::Band>,
    pub onsets: Vec<i64>,
    pub notes: Vec<String>,
}

/// Whether `text` has no statements (blank lines and comments only): the empty script that the
/// evaluator refuses as `the script is empty`. Exposed so `gk --record` can refuse before it
/// records a take.
pub fn script_is_empty(text: &str) -> bool {
    !gk_lang::has_statements(text)
}

/// The refusal a script that cannot place any grain earns before a source is read or a take
/// recorded: the parse notes for its dropped statements followed by the evaluator's own
/// `the script placed no grains: add a placement ...` line (`bogus 3`, `pick random`, `;`).
/// `None` when the script can place grains: a placement, a `slice` (which with no placement
/// fills an implicit two-beat grid), a `euclid` with hits > 0, or a `mix` whose inner script can.
/// The placements and `mute` are evaluated on a synthetic 500 ms beat and the requested
/// recording length (10 s when unknown) so a script that places syntactically but empties itself
/// (`pat x....... | mute 1`, `grid 2 | mute 1`) is refused here too, before the mic is opened.
/// Exposed so `gk --record` refuses before opening the mic and creates no `recordings/`.
pub fn placement_error(text: &str) -> Option<String> {
    placement_error_for_seconds(text, None)
}

/// `placement_error` with the length of the take the user asked for (`--record SECONDS`): the
/// synthetic source is that long, so a dense placement that fits in a short take
/// (`--record 1 -e 'pat x cyc 0.0003'`, 6667 slots) is not refused because it would overflow on
/// a default 10 s one. `None` means the pre-check cannot rule the script out (a slot overflow
/// or a `pat` cycle past the synthetic clamp depends on the measured beat and source), so the
/// actual run after recording reports it with its own note.
pub fn placement_error_for_seconds(text: &str, seconds: Option<f64>) -> Option<String> {
    let script = gk_lang::parse(text);
    if let Some(msg) = script.statement_limit_refusal() {
        return Some(msg);
    }
    // Placements and mutes depend on beat numbers, not the measured length; any positive beat
    // and a non-empty source classify a script that empties itself.
    const BEAT_MS: f64 = 500.0;
    const TOTAL_MS: f64 = 10_000.0;
    // A `pat` with a long cycle can place its first hit after 10 s (`pat ....x cyc 30` places its
    // hits at 12 s on a longer source), so look far enough for one cycle of the longest pattern.
    // Bounded at 16384 beats (over two hours at 500 ms): past any allowed recording, and a grid
    // still stays well under the 65536-grain cap.
    const MAX_SYNTHETIC_BEATS: f64 = 16_384.0;
    let base_ms = seconds
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(TOTAL_MS, |s| (s * 1000.0).min(3_600_000.0));
    let max_cycle = gk_lang::max_pat_cycle_beats(&script);
    let total_ms = base_ms.max((max_cycle.min(MAX_SYNTHETIC_BEATS) + 1.0) * BEAT_MS);
    let can_place = gk_lang::can_place(&script);
    // Evaluate even when `can_place` is false: a `mix` layer that places nothing still raises
    // inner notes (e.g. `mix "bogus 1"` names the unknown operator) that explain the refusal.
    // But a range resolves against the source length and beat grid; on this synthetic 10 s /
    // 500 ms source those notes can be false (`@ 0s..100s` on a 12 s track is valid, and a
    // range on a short no-grid track would be dropped). A script with no placement still
    // cannot place, so ignore its range clauses while keeping its other notes (an unknown
    // operator inside a `mix`, a transform before any placement).
    let evaluate = |total: f64| {
        if can_place || !gk_lang::has_any_range(&script) {
            gk_lang::evaluate_with_notes(&script, BEAT_MS, total, &[])
        } else {
            gk_lang::evaluate_with_notes_ignoring_ranges(&script, BEAT_MS, total, &[])
        }
    };
    let (edits, mut eval_notes) = evaluate(total_ms);
    if !edits.is_empty() {
        return None;
    }
    // A ranged placement's hits depend on the measured beat: range snapping and the
    // grid/pattern windows both scale with it, so the synthetic 500 ms beat cannot prove the
    // placement places nothing on the real take (on a 2 s take `grid 4 @ 75..100` places none
    // at a 500 ms beat but one at 1600 ms at a 400 ms beat). Leave it to the run after the take
    // only while some ranged placement's range can still resolve on the requested take length.
    if seconds.is_some() && gk_lang::has_ranged_placement(&script) {
        if gk_lang::ranged_placement_may_resolve(&script, base_ms) {
            return None;
        }
        // Every ranged placement is dropped on a take this long whatever the beat; quote the
        // requested take length in its range note, not the pattern-extended synthetic total.
        if base_ms != total_ms {
            let (base_edits, base_notes) = evaluate(base_ms);
            if !base_edits.is_empty() {
                return None;
            }
            eval_notes = base_notes;
        }
    }
    if can_place {
        // A slot overflow or a cycle past the clamp is a property of the synthetic source, not
        // proof the script places nothing on the real take (a shorter source or another beat can
        // fit it): let the run after recording give the evaluator's note.
        let capped = gk_lang::PAT_MAX_SLOTS.to_string();
        if max_cycle > MAX_SYNTHETIC_BEATS
            || eval_notes
                .iter()
                .any(|n| n.contains(&capped) || n.contains("too long to represent"))
        {
            return None;
        }
    }
    let mut all_notes: Vec<String> = script
        .notes
        .iter()
        .chain(eval_notes.iter())
        .cloned()
        .collect();
    gk_lang::cap_notes(&mut all_notes);
    let mut full = String::new();
    for note in &all_notes {
        full.push_str(&format!("note: {note}\n"));
    }
    if mute_removed_everything(&script, BEAT_MS, total_ms, &[]) {
        full.push_str("mute removed every grain: nothing to write");
        return Some(full);
    }
    let reason = match script
        .statements
        .iter()
        .rev()
        .find(|s| matches!(s.op.as_str(), "grid" | "euclid" | "pat" | "poly" | "mix"))
    {
        Some(p) => {
            let stmt = if p.args.is_empty() {
                p.op.clone()
            } else {
                format!("{} {}", p.op, p.args.join(" "))
            };
            let written = if p.range.is_some() {
                p.written.clone()
            } else {
                stmt
            };
            if eval_dropped(&all_notes, p) {
                format!(
                    "the script placed no grains: '{written}' was dropped above; fix it and run again; nothing written"
                )
            } else if p.op == "euclid"
                && p.args.first().and_then(|w| w.parse::<i64>().ok()) == Some(0)
            {
                format!(
                    "the script placed no grains: '{written}' has 0 hits (a rest; write hits > 0 for grains); nothing written"
                )
            } else if p.op == "mix" {
                format!(
                    "the script placed no grains: '{written}' added no grains; nothing written"
                )
            } else if p.range.is_some() {
                format!(
                    "the script placed no grains: '{written}' put no hits inside its range in this {} ms source; nothing written",
                    total_ms.round() as i64
                )
            } else {
                format!(
                    "the script placed no grains: '{written}' put no hits in one cycle; nothing written"
                )
            }
        }
        None if script.glued_placement => {
            "the script placed no grains: the dropped statement above glues two statements; separate them with '|'; nothing written"
                .to_string()
        }
        None => match &script.last_dropped_placement {
            // The user wrote a placement, but it was dropped at parse (bad pattern, bad args):
            // do not tell them to add a placement they already wrote. The note above says why.
            Some(dropped) => format!(
                "the script placed no grains: '{dropped}' was dropped above; fix it and run again; nothing written"
            ),
            None => "the script placed no grains: add a placement (grid, euclid, pat, poly, ...); nothing written"
                .to_string(),
        },
    };
    full.push_str(&gk_lang::cap_note(reason));
    Some(full)
}

/// The refusal for a script that cannot place a grain on any source, decidable from its text
/// alone: empty (blank/comment only) or without any placement-capable statement (`bogus 3`,
/// `pick random`, `;`, `mix ""`, `euclid 0 8`). `None` when the outcome depends on the source
/// (a placement that may fall past a short source, `mute`, a collapsing `stretch`), so
/// `gk -e`/`gk run` can refuse a doomed script before resolving SOURCE (a download or YouTube
/// search) without taking the evaluator's source-length-specific note.
pub fn text_only_refusal(text: &str) -> Option<String> {
    let script = gk_lang::parse(text);
    if let Some(msg) = script.statement_limit_refusal() {
        return Some(msg);
    }
    if script_is_empty(text) {
        let mut full = String::new();
        for note in &script.notes {
            full.push_str(&format!("note: {note}\n"));
        }
        full.push_str(
            "the script is empty: add a placement (grid, euclid, pat, poly, ...); nothing written",
        );
        return Some(full);
    }
    if gk_lang::can_place(&script) {
        return None;
    }
    // A `stretch` can collapse every start to 0 ms only in a short source and the evaluator
    // names that with the real length; leave it to the run after SOURCE.
    if script.statements.iter().any(|s| s.op == "stretch") {
        return None;
    }
    placement_error(text)
}

/// The statement number a note names (`'<written>' (statement N...)`), if any.
fn note_statement_number(note: &str) -> Option<usize> {
    // An inner-mix note is wrapped as `statement N's inner mix: <inner note>`: N is the outer
    // statement the note belongs to; the inner note's own `(statement M)` number must not win.
    if let Some(rest) = note.strip_prefix("statement ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with("'s inner mix: ") {
            return digits.parse().ok();
        }
    }
    // The last `(statement N` is the note's own suffix, after the quoted written text, so
    // written text containing `(statement ` cannot be mistaken for the number.
    let rest = note.rsplit_once("(statement ")?.1;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Put per-statement notes in written statement order. Parse notes and evaluation notes are
/// raised in separate passes, so without this an evaluation note for statement 1 printed after a
/// parse note for statement 3. Stable, so notes for one statement keep their order, and notes
/// with no statement number stay at the end.
fn notes_in_statement_order(notes: &mut [String]) {
    notes.sort_by_key(|note| note_statement_number(note).unwrap_or(usize::MAX));
}

/// Parse and evaluate one script over `source` without rendering: the edit list the script
/// places, the band, the onsets (detected only when a statement asks for them) and the notes.
/// An `Err` carries its exit code and message, with the notes folded in first.
///
/// Parse notes carry `'<written>' (statement N...`; evaluation notes use the same prefix for
/// dropped statements, and notes without a statement number (a stretch pile-up, the cap
/// summary) stay after the per-statement ones. `notes_in_statement_order` merges the two lists
/// by that number so a script's notes read in the order the user wrote the statements.
pub fn evaluate(text: &str, source: &Audio, an: &Analysis) -> Result<Evaluated, (u8, String)> {
    let mut notes: Vec<String> = Vec::new();
    let script = gk_lang::parse(text);
    if let Some(msg) = script.statement_limit_refusal() {
        return Err((2, msg));
    }
    notes.extend(script.notes.iter().cloned());
    if script_is_empty(text) {
        let mut full = String::new();
        for note in &notes {
            full.push_str(&format!("note: {note}\n"));
        }
        full.push_str(
            "the script is empty: add a placement (grid, euclid, pat, poly, ...); nothing written",
        );
        return Err((2, full));
    }
    let rate = source.sample_rate;
    let (total_ms, beat_ms) = (an.total_ms, an.beat_ms);
    // `pick onset` reads the source's raw onset positions; the detector runs only when a script
    // (or a `mix` layer inside it) asks for them.
    let wants_onsets = gk_lang::needs_onsets(&script);
    let onsets = if wants_onsets {
        let mono = gk_onset::mono(&source.samples, source.channels);
        gk_onset::detect::onset_positions_ms(&mono, rate, 0.0)
    } else {
        Vec::new()
    };
    let ((edits, run_notes), band) =
        gk_lang::evaluate_with_band(&script, beat_ms, total_ms, &onsets);
    notes.extend(run_notes);
    notes_in_statement_order(&mut notes);
    // Parse notes and run notes meet here for one source: cap the combined list so the run shows
    // at most MAX_SCRIPT_NOTES notes and one summary, not one capped list per layer.
    gk_lang::cap_notes(&mut notes);
    Ok(Evaluated {
        edits,
        band,
        onsets,
        notes,
    })
}

/// The grain log of an edit list, sorted by place: `place_ms source_ms reversed` lines (the same
/// columns as the grid modes' `--dump-grains`, so an edit list can be diffed with a golden).
pub fn grain_log(edits: &[Edit]) -> String {
    let mut log: Vec<Edit> = edits.to_vec();
    log.sort_by_key(|e| e.place_ms);
    log.iter()
        .map(|e| {
            let src_ms = e.source_ms.unwrap_or(e.place_ms);
            format!("{} {} {}\n", e.place_ms, src_ms, u8::from(e.reversed))
        })
        .collect()
}

/// The render's length in frames: the source's own length, or the end of the last grain when a
/// `stretch` moved grains past it. Past [`MAX_RENDER_FRAMES`] the script is refused (the Err names the
/// end and the limit): the mix file written for it could not hold that much audio anyway.
///
/// Every edit is counted, including `place_ms == 0`: `stretch` piles grains at 0 and their buffer
/// (place + len) is still the planned length's concern, so a 0-place grain with a long length is
/// not silently dropped from the plan.
pub fn planned_frames(source: &Audio, edits: &[Edit]) -> Result<usize, String> {
    let rate = source.sample_rate;
    // A list of only filled slots is fully described by the fills (they follow `stretch`). Any
    // other list keeps the source's length: a grain past the shrunk list (or a fill followed by a
    // stretch, which no longer covers the source) must not be cut.
    let minimum = if edits.iter().all(|edit| edit.fill_ms.is_some()) {
        0
    } else {
        source.frames()
    };
    let all_filled = !edits.is_empty() && edits.iter().all(|edit| edit.fill_ms.is_some());
    let frames = source.frames();
    let end = edits
        .iter()
        .map(|e| {
            // A grain whose source read starts at or past the source's end plays nothing and
            // `render` skips it. Do not let its place + length lengthen the output with trailing
            // silence: a fractional-cycle hit just before the end can round to `total_ms`
            // (e.g. `pat x.x. cyc 0.341` on the 12 s click logs a grain at 12000 ms, 510 ms long).
            let start = e.source_ms.unwrap_or(e.place_ms);
            if start < 0 || gk_lang::ms_to_frames(start, rate) >= frames {
                return 0;
            }
            if let Some(span) = e.fill_ms {
                return gk_lang::ms_to_frames(e.place_ms.saturating_add(span).max(0), rate);
            }
            let len_ms = if e.speed_milli > 0 && e.speed_milli != 1000 {
                gk_lang::stretched_grain_ms(e.len_ms.max(1), rate, e.speed_milli as f64 / 1000.0)
            } else {
                e.len_ms.max(1)
            };
            gk_lang::ms_to_frames(e.place_ms.max(0), rate)
                .saturating_add(gk_lang::ms_to_frames(len_ms.max(1), rate).max(1))
        })
        .fold(minimum, usize::max);
    if all_filled && end == 0 {
        return Err(format!(
            "stretch is too large: the filled timeline rounds to 0 frames at {rate} Hz (every filled slot is shorter than one frame); use a smaller factor"
        ));
    }
    if end > MAX_RENDER_FRAMES {
        return Err(format!(
            "stretch is too small: the last grain ends at {end} frames ({} s at {rate} Hz), past the {MAX_RENDER_FRAMES}-frame limit; use a larger factor",
            end / rate as usize
        ));
    }
    check_stretch_work(edits, rate)?;
    Ok(end)
}

/// Smallest amplification kept unscaled at the low end: below this the f32 multiply underflows
/// and silences a layer that export normalisation would otherwise lift back to full scale.
const MIN_GAIN_AMPLIFICATION: f64 = 1e-30;

/// How a render scales every grain's accent*`gain` factor before mixing into f32.
#[derive(Clone, Copy)]
enum GainNorm {
    /// No rescaling: the original per-grain f32 multiply, keeping existing bytes exact.
    Original,
    /// Divide every grain's factor by one common finite maximum.
    Scale(f64),
    /// The common maximum is not representable in f64 (an extreme dB accent overflowed or
    /// underflowed `powf`) or has no finite reciprocal, so normalise in log10 space;
    /// `LogShift(max_log)` holds the largest log10.
    LogShift(f64),
}

/// Common divisor for over-unity (or extreme tiny) grain amplifications when the script uses
/// `gain`, or for an extreme finite dB accent whose factor overflows f32 (or underflows below
/// 1e-30). Dividing every grain's accent*`gain` factor by one common factor keeps the relative
/// balance while stopping an over-unity `gain` or extreme `acc` from pushing the mix past full
/// scale into the export's int16 clip before normalisation (and keeping extreme factors finite
/// in f32). Ordinary accent-only scripts return [`GainNorm::Original`], so their samples and
/// pinned bytes stay exact.
fn gain_norm(edits: &[Edit]) -> GainNorm {
    let has_gain = edits.iter().any(|e| e.gain != 1.0);
    let max_amp = edits
        .iter()
        .map(|e| {
            let accent = if e.accent_db != 0.0 {
                10f64.powf(e.accent_db / 20.0)
            } else {
                1.0
            };
            accent * e.gain
        })
        .fold(0.0_f64, f64::max);
    // A finite dB accent can still overflow or underflow f64 `powf`; compare exponents instead.
    // An accent of 0 dB has log10 factor 0, so `accent_db/20 + log10(gain)` covers both terms.
    let max_log = edits
        .iter()
        .map(|e| e.accent_db / 20.0 + e.gain.log10())
        .fold(f64::NEG_INFINITY, f64::max);
    if max_amp.is_finite() {
        if max_amp == 0.0 {
            // Every factor underflowed `powf`; only normalise when the script has grains and
            // the max is genuinely below the kept floor (an empty edit list stays Original).
            return if max_log.is_finite() && max_log < MIN_GAIN_AMPLIFICATION.log10() {
                GainNorm::LogShift(max_log)
            } else {
                GainNorm::Original
            };
        }
        let over = max_amp > f32::MAX as f64 || (has_gain && max_amp > 1.0);
        let tiny = max_amp < MIN_GAIN_AMPLIFICATION;
        if over || tiny {
            let scale = 1.0 / max_amp;
            if scale.is_finite() {
                return GainNorm::Scale(scale);
            }
            // A subnormal max (e.g. 1e-310) has no finite reciprocal; log space still scales it.
            if max_log.is_finite() {
                return GainNorm::LogShift(max_log);
            }
        }
        return GainNorm::Original;
    }
    if max_log.is_finite() {
        GainNorm::LogShift(max_log)
    } else {
        GainNorm::Original
    }
}

/// One grain's linear amplitude factor: accent (dB) times `gain`, divided by the render's common
/// scale when it is not 1.0. [`GainNorm::Original`] keeps the original f32 arithmetic, so
/// existing bytes and goldens stay exact.
fn grain_gain_factor(e: &Edit, norm: GainNorm) -> f32 {
    let accent = if e.accent_db != 0.0 {
        10f64.powf(e.accent_db / 20.0)
    } else {
        1.0
    };
    match norm {
        GainNorm::Original => accent as f32 * e.gain as f32,
        GainNorm::Scale(scale) => (accent * e.gain * scale) as f32,
        GainNorm::LogShift(max_log) => {
            10f64.powf(e.accent_db / 20.0 + e.gain.log10() - max_log) as f32
        }
    }
}

/// Play every edit into one output buffer and return it, long enough for the last grain.
/// The buffer starts at the source's length and channel count; a grain placed or stretched past the
/// source's end is heard instead of cut off, because the buffer is as long as [`planned_frames`] says.
/// A grain reads `source_ms` (or its own place when the source position is unbound) for `len_ms`,
/// then optionally runs `speed` (pitch kept), its edge taper and its reverse flag, and is added at `place_ms`.
pub fn render(
    source: &Audio,
    edits: &[Edit],
    band: Option<gk_lang::Band>,
    notes: &mut Vec<String>,
) -> Result<Audio, String> {
    let ch = usize::from(source.channels.max(1));
    let rate = source.sample_rate;
    let frames = source.frames();
    let end = planned_frames(source, edits)?;
    check_speed_does_not_drop_every_grain(frames, edits.iter(), rate, None)?;
    // One buffer of the planned length; every grain is clipped to it below, so no index can pass it.
    let norm = gain_norm(edits);
    let scaled = !matches!(norm, GainNorm::Original);
    let mut out = vec![0.0f32; end * ch];
    for e in edits {
        let start = e.source_ms.unwrap_or(e.place_ms);
        if start < 0 {
            continue;
        }
        let start_f = gk_lang::ms_to_frames(start, rate);
        let want = gk_lang::ms_to_frames(e.len_ms.max(1), rate).max(1);
        if start_f >= frames {
            continue;
        }
        let take = want.min(frames - start_f);
        let mut grain = Audio {
            samples: source.samples[start_f * ch..(start_f + take) * ch].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        if e.speed_milli != 1000 && e.speed_milli > 0 {
            match gk_stretch::change_tempo(&grain, e.speed_milli as f64 / 1000.0) {
                Ok(g) => grain = g,
                Err(msg) => notes.push(format!("speed not applied to a grain: {msg}")),
            }
        }
        let n = grain.frames();
        if n == 0 {
            continue;
        }
        if e.reversed {
            let s = &mut grain.samples;
            for f in 0..n / 2 {
                for c in 0..ch {
                    s.swap(f * ch + c, (n - 1 - f) * ch + c);
                }
            }
        }
        let at = gk_lang::ms_to_frames(e.place_ms.max(0), rate);
        if let Some(span) = e.fill_ms {
            let slot_end = gk_lang::ms_to_frames(e.place_ms.saturating_add(span).max(0), rate);
            fit_grain_to_slot(&mut grain.samples, ch, slot_end.saturating_sub(at));
        }
        let n = grain.frames();
        if n == 0 {
            continue;
        }
        apply_taper(&mut grain.samples, ch, n, e.env_pct);
        if e.accent_db != 0.0 || e.gain != 1.0 || scaled {
            // The `acc` accent (dB, the same dB-to-factor step amc uses) and the `gain` factor
            // multiply the shaped grain on the float samples so nothing is quantized twice. At
            // gain 1.0 the accent factor is unchanged, so existing goldens stay byte-exact; a
            // non-unit render scale still has to reach default-gain grains.
            let factor = grain_gain_factor(e, norm);
            for sample in &mut grain.samples {
                *sample *= factor;
            }
        }
        let grain_band = match e.band {
            Some(override_band) => override_band,
            None => band,
        };
        if let Some(b) = grain_band {
            // The band is per grain, on the cut and shaped piece, as amc's `c` filters each slice.
            match gk_filter::band_pass(&grain, b.low, b.high) {
                Ok(g) => grain = g,
                Err(msg) => notes.push(format!("band not applied to a grain: {msg}")),
            }
        }
        // `end` was planned from this grain's place and length, so `at + n` fits unless speed
        // stretched the grain; the clip keeps that case inside the buffer instead of panicking.
        let n = n.min(end.saturating_sub(at));
        for f in 0..n {
            let o = at + f;
            for c in 0..ch {
                out[o * ch + c] += grain.samples[f * ch + c];
            }
        }
    }
    Ok(Audio {
        samples: out,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Play the edits placed before `window_ms` into a window-length buffer: the snippet's audio
/// is the full render's prefix (grains are shaped exactly as in [`render`], then clipped to
/// the window). Edits at or past the window are skipped before any sample copy or `speed`
/// work, so a long source costs a snippet's worth of rendering — the caller has already paid
/// the full evaluation, which is what keeps the snippet faithful (same grid, seed and draws).
pub fn render_window(
    source: &Audio,
    edits: &[Edit],
    band: Option<gk_lang::Band>,
    window_ms: i64,
    notes: &mut Vec<String>,
) -> Result<Audio, String> {
    let ch = usize::from(source.channels.max(1));
    let rate = source.sample_rate;
    let frames = source.frames();
    let end = gk_lang::ms_to_frames(window_ms.max(1), rate).max(1);
    if end > MAX_RENDER_FRAMES {
        return Err(format!(
            "the preview window is too long: {end} frames ({} s at {rate} Hz), past the {MAX_RENDER_FRAMES}-frame limit",
            end / rate as usize
        ));
    }
    check_stretch_work(edits.iter().filter(|e| e.place_ms < window_ms), rate)?;
    check_speed_does_not_drop_every_grain(
        frames,
        edits.iter().filter(|e| e.place_ms < window_ms),
        rate,
        Some(window_ms),
    )?;
    let norm = gain_norm(edits);
    let scaled = !matches!(norm, GainNorm::Original);
    let mut out = vec![0.0f32; end * ch];
    for e in edits {
        if e.place_ms >= window_ms {
            continue;
        }
        let start = e.source_ms.unwrap_or(e.place_ms);
        if start < 0 {
            continue;
        }
        let start_f = gk_lang::ms_to_frames(start, rate);
        let want = gk_lang::ms_to_frames(e.len_ms.max(1), rate).max(1);
        if start_f >= frames {
            continue;
        }
        let take = want.min(frames - start_f);
        let mut grain = Audio {
            samples: source.samples[start_f * ch..(start_f + take) * ch].to_vec(),
            channels: source.channels,
            sample_rate: rate,
        };
        if e.speed_milli != 1000 && e.speed_milli > 0 {
            match gk_stretch::change_tempo(&grain, e.speed_milli as f64 / 1000.0) {
                Ok(g) => grain = g,
                Err(msg) => notes.push(format!("speed not applied to a grain: {msg}")),
            }
        }
        let n = grain.frames();
        if n == 0 {
            continue;
        }
        if e.reversed {
            let s = &mut grain.samples;
            for f in 0..n / 2 {
                for c in 0..ch {
                    s.swap(f * ch + c, (n - 1 - f) * ch + c);
                }
            }
        }
        let at = gk_lang::ms_to_frames(e.place_ms.max(0), rate);
        if let Some(span) = e.fill_ms {
            let slot_end = gk_lang::ms_to_frames(e.place_ms.saturating_add(span).max(0), rate);
            fit_grain_to_slot(&mut grain.samples, ch, slot_end.saturating_sub(at));
        }
        let n = grain.frames();
        if n == 0 {
            continue;
        }
        apply_taper(&mut grain.samples, ch, n, e.env_pct);
        if e.accent_db != 0.0 || e.gain != 1.0 || scaled {
            let factor = grain_gain_factor(e, norm);
            for sample in &mut grain.samples {
                *sample *= factor;
            }
        }
        let grain_band = match e.band {
            Some(override_band) => override_band,
            None => band,
        };
        if let Some(b) = grain_band {
            match gk_filter::band_pass(&grain, b.low, b.high) {
                Ok(g) => grain = g,
                Err(msg) => notes.push(format!("band not applied to a grain: {msg}")),
            }
        }
        // The full render clips the same way (`end` there is the planned length); here the
        // window is the clip, so the copy below is the full render's prefix, sample for sample.
        let n = grain.frames().min(end.saturating_sub(at));
        for f in 0..n {
            let o = at + f;
            for c in 0..ch {
                out[o * ch + c] += grain.samples[f * ch + c];
            }
        }
    }
    Ok(Audio {
        samples: out,
        channels: source.channels,
        sample_rate: rate,
    })
}

/// Keep all frames in a filled slot covered. Reflect a short cut at its edges so
/// the same endpoint samples meet, instead of jumping to the start.
pub fn fit_grain_to_slot(samples: &mut Vec<f32>, channels: usize, frames: usize) {
    let original = samples.len() / channels;
    if frames <= original {
        samples.truncate(frames * channels);
        return;
    }
    let period = 2 * original;
    samples.reserve((frames - original) * channels);
    for frame in original..frames {
        let offset = frame % period;
        let from = offset.min(period - 1 - offset) * channels;
        samples.extend_from_within(from..from + channels);
    }
}

/// Linear fade in and out over `env_pct` % of the grain (split between the two edges), `0` = no taper.
pub fn apply_taper(samples: &mut [f32], ch: usize, n: usize, env_pct: i64) {
    if env_pct <= 0 || n < 2 {
        return;
    }
    let ramp = ((n as i64 * env_pct.min(100)) / 200).max(1) as usize;
    for f in 0..n {
        let g = if f < ramp {
            f as f32 / ramp as f32
        } else if f >= n - ramp {
            (n - 1 - f) as f32 / ramp as f32
        } else {
            1.0
        };
        for c in 0..ch {
            samples[f * ch + c] *= g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize) -> Audio {
        Audio {
            samples: (0..frames).map(|i| i as f32).collect(),
            channels: 1,
            sample_rate: 1000,
        }
    }

    fn edit(place_ms: i64, source_ms: i64, len_ms: i64, reversed: bool) -> Edit {
        Edit {
            place_ms,
            source_ms: Some(source_ms),
            reversed,
            len_ms,
            env_pct: 0,
            fill_ms: None,
            speed_milli: 1000,
            accent_db: 0.0,
            gain: 1.0,
            band: None,
        }
    }

    #[test]
    fn a_grain_lands_at_its_place_and_reads_its_source_span() {
        let src = ramp(100);
        let mut notes = Vec::new();
        let out =
            render(&src, &[edit(10, 20, 5, false)], None, &mut notes).expect("within the limit");
        assert_eq!(out.samples[10..15], [20.0, 21.0, 22.0, 23.0, 24.0]);
        assert_eq!(out.samples[..10], [0.0; 10]);
        assert!(notes.is_empty());
    }

    #[test]
    fn a_filled_timeline_stretched_below_one_frame_is_refused_not_written_empty() {
        // `grid 1 fill | stretch 1e9` divides every 500 ms slot to 0 ms: 24 grains would render
        // into a zero-frame WAV/MP3 (44-byte WAV) with exit 0. Refuse it like a speed that
        // rounds every grain to 0 frames, naming the factor and the 0-frame timeline.
        let mut src = ramp(1000);
        src.samples.fill(0.5);
        let script = gk_lang::parse("grid 1 fill | stretch 1e9");
        let edits = gk_lang::evaluate(&script, 500.0, 1000.0);
        assert!(!edits.is_empty());
        assert!(edits.iter().all(|e| e.fill_ms.is_some()));
        let mut notes = Vec::new();
        let err = render(&src, &edits, None, &mut notes)
            .expect_err("a zero-frame filled timeline must not render");
        assert!(err.contains("stretch is too large"), "{err}");
        assert!(err.contains("0 frames"), "{err}");
        assert!(err.contains("1000 Hz"), "{err}");
        // The last filled timeline that still holds a frame is rendered.
        let script = gk_lang::parse("grid 1 fill | stretch 100");
        let edits = gk_lang::evaluate(&script, 500.0, 1000.0);
        let out = render(&src, &edits, None, &mut notes).expect("10 frames is not empty");
        assert_eq!(out.frames(), 10);
    }

    #[test]
    fn filled_slots_cover_the_stretched_timeline_in_both_directions() {
        let mut src = ramp(1000);
        src.samples.fill(0.5);
        for (factor, end) in [("0.5", 2000), ("2", 500)] {
            let script =
                gk_lang::parse(&format!("slice /4 env 0 | grid 1 fill | stretch {factor}"));
            let edits = gk_lang::evaluate(&script, 500.0, 1000.0);
            let out = render(&src, &edits, None, &mut Vec::new()).unwrap();
            assert_eq!(out.samples, vec![0.5; end]);
        }
    }

    #[test]
    fn a_stretch_after_placed_grains_keeps_the_source_length() {
        // Novice PROGRAM: `grid 1 | pat tresillo | stretch 2` wrote 264600 frames at 22050 Hz
        // (12.0 s) where the source is 12000 ms: the last grain started at 5865 ms and its
        // 500 ms ran past 12 s, so the output must hold the source's 12 s.
        let src = ramp(12_000);
        let script = gk_lang::parse("grid 1 | pat tresillo | stretch 2");
        let edits = gk_lang::evaluate(&script, 500.0, 12_000.0);
        let out = render(&src, &edits, None, &mut Vec::new()).unwrap();
        assert_eq!(out.frames(), 12_000, "the source's length is kept");
    }

    #[test]
    fn short_stereo_cuts_reflect_their_edges_to_fill_a_slot() {
        let mut samples = vec![1.0, -1.0, 2.0, -2.0, 3.0, -3.0];
        fit_grain_to_slot(&mut samples, 2, 8);
        assert_eq!(
            samples,
            [
                1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 3.0, -3.0, 2.0, -2.0, 1.0, -1.0, 1.0, -1.0, 2.0,
                -2.0
            ]
        );
    }

    #[test]
    fn a_reversed_grain_plays_its_span_backwards() {
        let src = ramp(100);
        let mut notes = Vec::new();
        let out =
            render(&src, &[edit(0, 20, 4, true)], None, &mut notes).expect("within the limit");
        assert_eq!(out.samples[..4], [23.0, 22.0, 21.0, 20.0]);
    }

    #[test]
    fn an_accents_gain_scales_its_grain_and_leaves_the_others_alone() {
        let src = ramp(100);
        let mut loud = edit(0, 20, 4, false);
        loud.accent_db = -6.0;
        let mut notes = Vec::new();
        let out = render(&src, &[loud, edit(10, 30, 2, false)], None, &mut notes)
            .expect("within the limit");
        // -6 dB scales the first grain by 10^(-6/20); the unaccented grain is untouched.
        let factor = 10f64.powf(-6.0 / 20.0) as f32;
        for (i, got) in out.samples[..4].iter().enumerate() {
            let want = (20 + i) as f32 * factor;
            assert!((got - want).abs() < 1e-4, "{got} vs {want}");
        }
        assert_eq!(out.samples[10..12], [30.0, 31.0]);
    }

    #[test]
    fn a_grain_gain_scales_only_its_own_samples_before_the_mix_sum() {
        let src = ramp(100);
        // Sub-unity gains (max <= 1) are not rescaled, so the raw per-grain multiply shows here.
        let mut quiet = edit(0, 20, 4, false);
        quiet.gain = 0.25;
        let loud = edit(0, 30, 4, false);
        let mut notes = Vec::new();
        let out = render(&src, &[quiet, loud], None, &mut notes).expect("within the limit");
        // Overlapping grains keep their own gains: (20..24) * 0.25 + (30..34) * 1.0.
        assert_eq!(out.samples[..4], [35.0, 36.25, 37.5, 38.75]);
        // Combined with an accent: accent_factor * gain; the un-gained grain is untouched.
        let mut both = edit(10, 50, 2, false);
        both.accent_db = -6.0;
        both.gain = 0.5;
        let out = render(&src, &[both, edit(20, 60, 2, false)], None, &mut notes)
            .expect("within the limit");
        let factor = 10f64.powf(-6.0 / 20.0) as f32 * 0.5;
        for (i, got) in out.samples[10..12].iter().enumerate() {
            let want = (50 + i) as f32 * factor;
            assert!((got - want).abs() < 1e-4, "{got} vs {want}");
        }
        assert_eq!(out.samples[20..22], [60.0, 61.0]);
    }

    #[test]
    fn an_over_unity_gain_is_rescaled_so_it_does_not_clip_before_normalisation() {
        // gain 2 on the only layer is divided out by the common max: it matches unity exactly.
        let src = ramp(100);
        let mut notes = Vec::new();
        let mut doubled = edit(0, 10, 4, false);
        doubled.gain = 2.0;
        let out = render(&src, &[doubled], None, &mut notes).expect("within the limit");
        let base =
            render(&src, &[edit(0, 10, 4, false)], None, &mut notes).expect("within the limit");
        assert_eq!(out.samples[..4], base.samples[..4]);
        // Relative balance survives the common scale: gain 2 and gain 0.5 become 1 and 0.25.
        let mut hot = edit(0, 20, 2, false);
        hot.gain = 2.0;
        let mut quiet = edit(0, 30, 2, false);
        quiet.gain = 0.5;
        let mixed = render(&src, &[hot, quiet], None, &mut notes).expect("within the limit");
        assert_eq!(
            mixed.samples[..2],
            [20.0 * 1.0 + 30.0 * 0.25, 21.0 + 31.0 * 0.25]
        );
    }

    #[test]
    fn a_default_gain_grain_is_scaled_by_the_render_scale_too() {
        // `gain 2` sets the common scale to 0.5; a neighboring default-gain grain must get that
        // 0.5 factor as well, or the relative balance between the layers is wrong.
        let src = ramp(100);
        let mut gain2 = edit(0, 20, 2, false);
        gain2.gain = 2.0;
        let plain = edit(10, 30, 2, false);
        let mut notes = Vec::new();
        let out = render(&src, &[gain2, plain], None, &mut notes).expect("within the limit");
        assert_eq!(out.samples[..2], [20.0, 21.0]);
        assert_eq!(out.samples[10..12], [15.0, 15.5]);
        let win =
            render_window(&src, &[gain2, plain], None, 20, &mut notes).expect("within the limit");
        assert_eq!(win.samples[..2], [20.0, 21.0]);
        assert_eq!(win.samples[10..12], [15.0, 15.5]);
    }

    #[test]
    fn an_extreme_gain_is_scaled_instead_of_overflowing_f32() {
        // `gain` accepts any finite positive number (no upper cap). A huge gain is divided out by
        // one common render scale: alone it equals unity after the scale-invariant normalization,
        // and a mix keeps the relative balance (1e300 vs 1e290 stays 1e-10) with finite samples.
        let src = ramp(100);
        let mut notes = Vec::new();
        let mut huge = edit(0, 10, 4, false);
        huge.gain = 1e300;
        let out = render(&src, &[huge], None, &mut notes).expect("within the limit");
        let base =
            render(&src, &[edit(0, 10, 4, false)], None, &mut notes).expect("within the limit");
        assert!(out.samples.iter().all(|x| x.is_finite()));
        assert_eq!(out.samples[..4], base.samples[..4]);

        let mut huge = edit(0, 10, 4, false);
        huge.gain = 1e300;
        let mut big = edit(4, 20, 4, false);
        big.gain = 1e290;
        let mixed = render(&src, &[huge, big], None, &mut notes).expect("within the limit");
        assert!(mixed.samples.iter().all(|x| x.is_finite()));
        let ratio = mixed.samples[4] / mixed.samples[0];
        let want = 20.0 / 10.0 * 1e-10;
        assert!((ratio - want).abs() < 1e-13, "{ratio} vs {want}");
    }

    #[test]
    fn an_extreme_accent_is_rescaled_instead_of_overflowing_f32() {
        // An accent is a gain on the grain; export normalisation undoes a constant scale. A huge
        // finite dB accent overflowed f32 and clipped to a square wave before normalisation.
        let src = ramp(100);
        let mut notes = Vec::new();
        let mut huge = edit(0, 10, 4, false);
        huge.accent_db = 1000.0;
        let out = render(&src, &[huge], None, &mut notes).expect("within the limit");
        let base =
            render(&src, &[edit(0, 10, 4, false)], None, &mut notes).expect("within the limit");
        assert!(out.samples.iter().all(|x| x.is_finite()));
        for (i, got) in out.samples[..4].iter().enumerate() {
            let want = base.samples[i];
            assert!((got - want).abs() < 1e-3, "{got} vs {want}");
        }
        // Relative balance survives: 1000 dB vs 900 dB stays 1e-5 after scaling to the largest.
        let mut huge = edit(0, 10, 4, false);
        huge.accent_db = 1000.0;
        let mut big = edit(4, 20, 4, false);
        big.accent_db = 900.0;
        let mixed = render(&src, &[huge, big], None, &mut notes).expect("within the limit");
        assert!(mixed.samples.iter().all(|x| x.is_finite()));
        let ratio = f64::from(mixed.samples[4]) / f64::from(mixed.samples[0]);
        let want = 20.0 / 10.0 * 1e-5;
        assert!((ratio - want).abs() < 1e-12, "{ratio} vs {want}");

        // A dB value whose factor overflows f64 `powf` normalises in log space just the same.
        let mut huge = edit(0, 10, 4, false);
        huge.accent_db = 1e10;
        let mut big = edit(4, 20, 4, false);
        big.accent_db = 1e10 - 100.0;
        let mixed = render(&src, &[huge, big], None, &mut notes).expect("within the limit");
        assert!(mixed.samples.iter().all(|x| x.is_finite()));
        let ratio = f64::from(mixed.samples[4]) / f64::from(mixed.samples[0]);
        let want = 20.0 / 10.0 * 1e-5;
        assert!((ratio - want).abs() < 1e-12, "{ratio} vs {want}");

        // A tiny extreme accent (below 1e-30) is lifted by the same common scale instead of
        // vanishing to silence before normalisation.
        let mut tiny = edit(0, 10, 4, false);
        tiny.accent_db = -1000.0;
        let out = render(&src, &[tiny], None, &mut notes).expect("within the limit");
        for (i, got) in out.samples[..4].iter().enumerate() {
            let want = base.samples[i];
            assert!((got - want).abs() < 1e-3, "{got} vs {want}");
        }

        // A subnormal factor has no finite reciprocal; it must normalise in log space instead
        // of scaling by infinity (which turned the mix into a clipped square wave).
        for amp in [-6200.0_f64, -10000.0] {
            let mut sub = edit(0, 10, 4, false);
            sub.accent_db = amp;
            let out = render(&src, &[sub], None, &mut notes).expect("within the limit");
            assert!(out.samples.iter().all(|x| x.is_finite()), "acc {amp}");
            for (i, got) in out.samples[..4].iter().enumerate() {
                let want = base.samples[i];
                assert!((got - want).abs() < 1e-3, "acc {amp}: {got} vs {want}");
            }
        }
        let mut sub = edit(0, 10, 4, false);
        sub.gain = 1e-310;
        let out = render(&src, &[sub], None, &mut notes).expect("within the limit");
        assert!(out.samples.iter().all(|x| x.is_finite()));
        for (i, got) in out.samples[..4].iter().enumerate() {
            let want = base.samples[i];
            assert!((got - want).abs() < 1e-3, "gain 1e-310: {got} vs {want}");
        }
    }

    #[test]
    fn a_grain_past_the_end_of_the_source_is_cut_short_not_a_panic() {
        let src = ramp(10);
        let mut notes = Vec::new();
        let out = render(
            &src,
            &[edit(0, 8, 50, false), edit(0, 50, 5, false)],
            None,
            &mut notes,
        )
        .expect("within the limit");
        assert_eq!(out.samples[..2], [8.0, 9.0]);
    }

    #[test]
    fn a_grain_placed_past_the_source_end_grows_the_output_and_is_heard() {
        let src = ramp(10);
        let mut notes = Vec::new();
        let out =
            render(&src, &[edit(20, 0, 5, false)], None, &mut notes).expect("within the limit");
        assert_eq!(out.frames(), 25);
        assert_eq!(out.samples[20..25], [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert!(notes.is_empty());
    }

    #[test]
    fn a_grain_at_the_source_end_whose_read_is_empty_does_not_lengthen_the_output() {
        // `pat x.x. cyc 0.341` on the 12 s click rounds its last hit to 12000 ms with source
        // 12000 ms. The render skips that grain (no source to read), so its 510 ms length must not
        // append silence past the 12000 ms source.
        let src = ramp(10);
        let mut notes = Vec::new();
        let silent = edit(10, 10, 5, false);
        assert_eq!(planned_frames(&src, &[silent]), Ok(10));
        let out = render(&src, &[silent], None, &mut notes).expect("within the limit");
        assert_eq!(out.frames(), 10);
        assert!(out.samples.iter().all(|&s| s == 0.0));
        // A grain at the same place that reads real source audio is still heard.
        let heard = edit(10, 0, 5, false);
        let out = render(&src, &[heard], None, &mut notes).expect("within the limit");
        assert_eq!(out.frames(), 15);
        assert_eq!(out.samples[10..15], [0.0, 1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_band_filters_each_grain_and_leaves_the_log_alone() {
        // 2 s of a 200 Hz tone plus a 5000 Hz tone at 22050 Hz: the band keeps the low one.
        let rate = 22050;
        let samples: Vec<f32> = (0..rate * 2)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (t * 200.0 * std::f32::consts::TAU).sin() * 0.5
                    + (t * 5000.0 * std::f32::consts::TAU).sin() * 0.5
            })
            .collect();
        let src = Audio {
            samples,
            channels: 1,
            sample_rate: rate,
        };
        let grain = [edit(0, 0, 500, false)];
        let mut notes = Vec::new();
        let plain = render(&src, &grain, None, &mut notes).expect("within the limit");
        let banded = render(
            &src,
            &grain,
            Some(gk_lang::Band {
                low: 100.0,
                high: 500.0,
            }),
            &mut notes,
        )
        .expect("within the limit");
        assert!(notes.is_empty(), "{notes:?}");
        assert_ne!(plain.samples, banded.samples, "the band changed nothing");
        // Energy at the 5000 Hz bin (Goertzel, one period of 441 samples at 22050 Hz): the band removes it.
        let energy = |s: &[f32], f: f32| {
            let (re, im) = s
                .iter()
                .enumerate()
                .fold((0.0f64, 0.0f64), |(re, im), (i, &v)| {
                    let a = std::f64::consts::TAU * f as f64 * i as f64 / rate as f64;
                    (re + f64::from(v) * a.cos(), im - f64::from(v) * a.sin())
                });
            re * re + im * im
        };
        let before = energy(&plain.samples, 5000.0);
        let after = energy(&banded.samples, 5000.0);
        assert!(after < before / 100.0, "5000 Hz energy {before} -> {after}");
    }

    #[test]
    fn a_grain_band_override_wins_over_the_render_band() {
        let rate = 22050;
        let samples: Vec<f32> = (0..rate)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (t * 200.0 * std::f32::consts::TAU).sin() * 0.5
                    + (t * 5000.0 * std::f32::consts::TAU).sin() * 0.5
            })
            .collect();
        let src = Audio {
            samples,
            channels: 1,
            sample_rate: rate,
        };
        let low = gk_lang::Band {
            low: 100.0,
            high: 500.0,
        };
        let high = gk_lang::Band {
            low: 3000.0,
            high: 8000.0,
        };
        let mut notes = Vec::new();
        let plain = render(&src, &[edit(0, 0, 500, false)], None, &mut notes).unwrap();
        let render_low = render(&src, &[edit(0, 0, 500, false)], Some(low), &mut notes).unwrap();
        assert_ne!(
            plain.samples, render_low.samples,
            "the render band must filter"
        );

        // `band raw @` on the grain: explicit no band overrides the render-wide band.
        let mut raw = edit(0, 0, 500, false);
        raw.band = Some(None);
        let got = render(&src, &[raw], Some(low), &mut notes).unwrap();
        assert_eq!(
            got.samples, plain.samples,
            "explicit raw skips the render band"
        );
        let mut window_notes = Vec::new();
        let window = render_window(&src, &[raw], Some(low), 500, &mut window_notes).unwrap();
        assert_eq!(
            window.samples[..],
            plain.samples[..window.samples.len()],
            "render_window applies the override"
        );
        assert!(window_notes.is_empty(), "{window_notes:?}");

        // Explicit band override wins over the render-wide band in either direction.
        let mut over = edit(0, 0, 500, false);
        over.band = Some(Some(high));
        let got = render(&src, &[over], Some(low), &mut notes).unwrap();
        let high_ref = render(&src, &[edit(0, 0, 500, false)], Some(high), &mut notes).unwrap();
        assert_eq!(got.samples, high_ref.samples, "explicit band wins");
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn a_stretch_too_small_to_render_is_refused_with_both_numbers() {
        // 10 frames at 1000 Hz: a 1 ms grain is one frame, so a place N frames in ends at N + 1.
        let src = ramp(10);
        let past = MAX_RENDER_FRAMES as i64;
        let err = planned_frames(&src, &[edit(past, 0, 1, false)])
            .expect_err("one frame past MAX_RENDER_FRAMES");
        assert!(
            err.contains(&MAX_RENDER_FRAMES.to_string()),
            "names the limit: {err}"
        );
        assert!(
            err.contains(&(MAX_RENDER_FRAMES + 1).to_string()),
            "names the asked end: {err}"
        );
        // The last frame that fits is not refused: end == MAX_RENDER_FRAMES is the boundary.
        let last = MAX_RENDER_FRAMES as i64 - 1;
        assert_eq!(
            planned_frames(&src, &[edit(last, 0, 1, false)]),
            Ok(MAX_RENDER_FRAMES)
        );
    }

    #[test]
    fn render_frame_limit_stays_within_the_memory_budget() {
        // 2^26 frames is about 25 min at 44.1 kHz and 512 MiB as stereo f32. The old 2^29
        // ceiling let a script ask for a 2.07 GB buffer and abort with a memory-allocation
        // failure; widening this needs a host memory-budget decision, not a quiet edit.
        assert_eq!(MAX_RENDER_FRAMES, 1 << 26);
    }

    #[test]
    fn a_slow_grain_counts_its_stretched_length_in_the_plan() {
        // At 1000 Hz, a 100 ms grain at speed 0.5 plays 200 ms: the stretch keeps pitch, so half
        // speed doubles the length. The plan must hold it whole, not clip it at the unstretched end.
        let src = ramp(50);
        let mut slow = edit(0, 0, 100, false);
        slow.speed_milli = 500;
        assert_eq!(planned_frames(&src, &[slow]), Ok(200));
    }

    #[test]
    fn stretch_work_past_the_limit_is_refused_with_both_numbers() {
        // At 1000 Hz a 1000 ms grain at speed_milli 1 (0.001) stretches to 1,000,000 frames.
        let src = ramp(10);
        let mut slow = edit(0, 0, 1000, false);
        slow.speed_milli = 1;
        let under: Vec<Edit> = std::iter::repeat_n(slow, MAX_STRETCH_FRAMES / 1_000_000).collect();
        assert_eq!(under.len(), 4, "4M frames is under the 4,194,304 cap");
        assert!(planned_frames(&src, &under).is_ok());
        let mut over = under;
        over.push(slow);
        let err = planned_frames(&src, &over).expect_err("5M frames is past the cap");
        assert!(
            err.contains(&MAX_STRETCH_FRAMES.to_string()),
            "names the limit: {err}"
        );
        assert!(err.contains("5000000 frames"), "names the total: {err}");
        assert!(err.contains("speed is too small"), "{err}");
    }

    #[test]
    fn a_windowed_render_is_the_full_renders_prefix_and_skips_later_grains() {
        // At 1000 Hz, 1 ms = 1 frame. The crossing grain (place 8, len 5) is clipped at the
        // 10 ms window; the grain at 20 ms never renders.
        let src = ramp(100);
        let edits = [
            edit(0, 10, 3, false),
            edit(8, 30, 5, false),
            edit(20, 50, 5, false),
        ];
        let mut notes = Vec::new();
        let full = render(&src, &edits, None, &mut notes).expect("within the limit");
        let mut notes = Vec::new();
        let win = render_window(&src, &edits, None, 10, &mut notes).expect("within the limit");
        assert_eq!(win.frames(), 10, "the window is the buffer length");
        assert_eq!(
            win.samples,
            full.samples[..10],
            "snippet audio is the full prefix"
        );
        // A reversed + tapered crossing grain: shaped first, clipped after, still the prefix.
        let mut rev = edit(8, 30, 5, true);
        rev.env_pct = 20;
        let edits2 = [rev, edit(20, 50, 5, false)];
        let full2 = render(&src, &edits2, None, &mut Vec::new()).unwrap();
        let win2 = render_window(&src, &edits2, None, 10, &mut Vec::new()).unwrap();
        assert_eq!(win2.samples, full2.samples[..10]);
        // Every placed grain at/after the window is skipped before any speed work: a speed
        // that would note on the later grain does not touch the snippet.
        let mut slow = edit(20, 0, 5, false);
        slow.speed_milli = 1; // change_tempo's edge case: notes if it ever ran
        let mut notes = Vec::new();
        let win3 = render_window(&src, &[slow, edit(0, 10, 2, false)], None, 10, &mut notes)
            .expect("within the limit");
        assert_eq!(win3.samples[..2], [10.0, 11.0]);
        assert!(
            notes.is_empty(),
            "later grains must not be shaped: {notes:?}"
        );
    }

    #[test]
    fn a_windowed_script_evaluates_the_whole_source_and_reports_kept_grains() {
        // 20 s ramp at 1000 Hz, beat 500 ms: `grid 1` places a grain per beat over the whole
        // source; a 4 s window keeps the grains placed before 4000 ms and renders 4000 frames.
        let src = ramp(20_000);
        let an = Analysis {
            total_ms: 20_000.0,
            beat_ms: 500.0,
        };
        let full = run_script("grid 1", &src, &an, false).expect("full runs");
        let win = run_script_window("grid 1", &src, &an, false, Some(4000)).expect("window runs");
        assert_eq!(win.edits, full.edits, "evaluation is over the whole source");
        let kept: Vec<&Edit> = full.edits.iter().filter(|e| e.place_ms < 4000).collect();
        assert_eq!(win.grains, kept.len(), "grains counts only the window");
        assert_eq!(win.audio.frames(), 4000);
        assert_eq!(
            win.audio.samples,
            full.audio.samples[..4000],
            "snippet audio is the full prefix before levelling"
        );
        // A window past the last grain renders the whole take.
        let whole = run_script_window("grid 1", &src, &an, false, Some(999_999)).expect("whole");
        assert_eq!(whole.audio.samples, full.audio.samples);
        assert_eq!(whole.grains, full.edits.len());
        // And `None` is the full take.
        let none = run_script_window("grid 1", &src, &an, false, None).expect("none");
        assert_eq!(none.audio.samples, full.audio.samples);
    }

    #[test]
    fn placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes() {
        let dropped = placement_error("bogus 3").expect("unknown operator has no placement");
        assert!(
            dropped.contains("note: 'bogus 3' (statement 1): unknown operator 'bogus' (dropped)"),
            "{dropped}"
        );
        assert!(
            dropped.contains("the script placed no grains: add a placement (grid, euclid, pat, poly, ...); nothing written"),
            "{dropped}"
        );
        let no_place = placement_error("pick random").expect("a transform alone places nothing");
        assert!(
            no_place.contains("the script placed no grains: add a placement"),
            "{no_place}"
        );
        assert!(placement_error(";").is_some());
        // A surviving placement may still place nothing without a beat grid, so it is not refused
        // here; a dropped statement beside one is reported by the evaluator, not this pre-check.
        assert!(placement_error("grid 1").is_none());
        assert!(placement_error("bogus 3 | grid 1").is_none());
        assert!(placement_error(r#"mix "pat tresillo""#).is_none());
        // A sparse pattern whose first hit lands after 10 s still places grains on a longer
        // source (`pat ....x cyc 30` places 12 on a 2-minute file), so it is not refused before
        // recording, including through a `mix` layer; a mute that removes its hits still refuses.
        assert!(placement_error("pat ....x cyc 30").is_none());
        assert!(placement_error("pat ...x cyc 100").is_none());
        assert!(placement_error(r#"mix "pat ....x cyc 30""#).is_none());
        assert!(placement_error("pat ....x cyc 30 | mute 2").is_none());
        assert!(placement_error("pat x cyc 30 | mute 1").is_some());
        // `slice` with no placement fills an implicit two-beat grid, so it can place grains.
        assert!(placement_error("slice 200").is_none());
        assert!(placement_error("slice 200 | pick random").is_none());
        assert!(placement_error("slice 200 | backwards 0.5").is_none());
        // A surviving placement that is deterministically empty is refused with its own line.
        let rest = placement_error("euclid 0 8").expect("zero hits place nothing");
        assert!(
            rest.contains("the script placed no grains: 'euclid 0 8' has 0 hits (a rest; write hits > 0 for grains); nothing written"),
            "{rest}"
        );
        let empty_mix = placement_error(r#"mix """#).expect("an empty mix layer adds no grains");
        assert!(
            empty_mix.contains(
                "the script placed no grains: 'mix \"\"' added no grains; nothing written"
            ),
            "{empty_mix}"
        );
        // A mix whose inner script has a placement is accepted; a slice-only inner script adds
        // nothing (a slice is not a placement), and a dropped inner statement is not.
        assert!(placement_error(r#"mix "grid 1""#).is_none());
        assert!(placement_error(r#"mix "slice 300 | pat tresillo""#).is_none());
        assert!(placement_error(r#"mix "slice 200""#)
            .expect("a slice-only mix places nothing")
            .contains("'mix \"slice 200\"' added no grains"));
        let dropped_mix =
            placement_error(r#"mix "bogus 1""#).expect("a dropped inner statement places nothing");
        assert!(
            dropped_mix
                .contains("statement 1's inner mix: 'bogus 1' (statement 1): unknown operator 'bogus' (dropped)"),
            "{dropped_mix}"
        );
        assert!(placement_error(r#"mix "pick random""#).is_some());
        // `slice` fills an implicit grid only when no placement statement survives: after an
        // empty placement (`euclid 0 8`, `mix ""`) it changes no grains and nothing is placed.
        assert!(placement_error("euclid 0 8 | slice 200").is_some());
        assert!(placement_error("slice 200 | euclid 0 8").is_some());
        assert!(placement_error(r#"mix "" | slice 200"#).is_some());
        assert!(placement_error(r#"mix "euclid 0 8 | slice 200""#).is_some());
        // A placement that can place keeps a later slice a no-op rather than blocking the run.
        assert!(placement_error("grid 1 | slice 200").is_none());
        assert!(placement_error(r#"mix "euclid 0 8" | mix "slice 200""#).is_some());
        // A mute that removes every grain is refused here too, with the evaluator's line.
        let muted = placement_error("pat x... | mute 1").expect("mute removes the only hit");
        assert!(
            muted.contains("mute removed every grain: nothing to write"),
            "{muted}"
        );
        assert!(placement_error("grid 2 | mute 1").is_some());
        assert!(placement_error("pat x..x | mute 1").is_none());
        // A dense `pat` overflowing the default 10 s synthetic source is not refused for a
        // shorter take: 1 s at 500 ms/beat fits 6667 slots (observed with the real 1 s clip).
        assert!(placement_error("pat x cyc 0.0003").is_none());
        assert!(placement_error_for_seconds("pat x cyc 0.0003", Some(1.0)).is_none());
        // A ranged placement dropped when its range is resolved says it was dropped, not that
        // it put no hits inside its range; a valid range with no hits keeps the range line.
        let bad_range =
            placement_error("grid 1 @ 25..25").expect("empty range drops the only placement");
        assert!(
            bad_range.contains("range is empty")
                && bad_range
                    .contains("the script placed no grains: 'grid 1 @ 25..25' was dropped above")
                && !bad_range.contains("put no hits"),
            "{bad_range}"
        );
        let empty_range =
            placement_error("grid 4 @ 75..80").expect("no grid-4 window in the range");
        assert!(
            empty_range.contains(
                "the script placed no grains: 'grid 4 @ 75..80' put no hits inside its range in this 10000 ms source"
            ),
            "{empty_range}"
        );
        // `--record`'s synthetic 500 ms beat cannot rule a ranged placement out: on a 2 s take at
        // 400 ms/beat `grid 4 @ 75..100` places a grain at 1600 ms, though the synthetic beat
        // snaps the range to nothing.
        assert!(placement_error_for_seconds("grid 4 @ 75..100", Some(2.0)).is_none());
        assert!(placement_error_for_seconds(r#"mix "grid 4 @ 75..100""#, Some(2.0)).is_none());
        assert!(placement_error("grid 4 @ 75..100").is_none());
        // A `pat` whose first hit lands past the synthetic clamp cannot be ruled out.
        assert!(placement_error("pat ..........x cyc 20000").is_none());
        // A pattern with no hits in any cycle is dropped at parse and refused with its note;
        // the closing line names the dropped placement instead of asking to add one.
        let no_hits = placement_error("pat ....").expect("no hits in any cycle");
        assert!(
            no_hits.contains("pattern \"....\" has no hits")
                && no_hits.contains("the script placed no grains: 'pat ....' was dropped above")
                && !no_hits.contains("add a placement"),
            "{no_hits}"
        );
        // A dropped placement is named even when other statements exist; a surviving placement
        // that places nothing still names itself.
        for (script, dropped) in [
            ("pat +9999999999,1", "'pat +9999999999,1' was dropped above"),
            ("pat xyz", "'pat xyz' was dropped above"),
            ("pat x ccyc 2", "'pat x ccyc 2' was dropped above"),
            ("grid 2.5", "'grid 2.5' was dropped above"),
            ("euclid 3", "'euclid 3' was dropped above"),
        ] {
            let err = placement_error(script).expect("a dropped placement places nothing");
            assert!(
                err.contains(dropped) && !err.contains("add a placement"),
                "{script}: {err}"
            );
        }
        let survivor = placement_error("pat xyz | euclid 0 8").expect("euclid 0 8 places nothing");
        assert!(
            survivor.contains("'euclid 0 8' has 0 hits") && !survivor.contains("was dropped above"),
            "{survivor}"
        );
        // Two statements glued without `|` are refused for the missing separator, not told to add
        // a placement the user already typed (#2816).
        let glued = placement_error("slice /2 grid 2").expect("glued slice places nothing");
        assert!(
            glued.contains("glues two statements; separate them with '|'")
                && !glued.contains("add a placement"),
            "{glued}"
        );
    }

    #[test]
    fn transform_only_ranges_are_not_resolved_against_the_synthetic_source() {
        // No placement means the refusal is source-independent, but a range still resolves
        // against the real track length and beat grid. The synthetic 10 s / 500 ms evaluation
        // must not tell the user their 12 s range is outside 10 s or that a no-beat source has
        // a usable range.
        for (script, closing) in [
            (
                "backwards 0.5 @ 0s..100s",
                "the script placed no grains: add a placement",
            ),
            (
                "pick random @ 0..100",
                "the script placed no grains: add a placement",
            ),
            (
                r#"mix "backwards 0.5 @ 0s..100s""#,
                "the script placed no grains: 'mix \"backwards 0.5 @ 0s..100s\"' added no grains",
            ),
        ] {
            let err = placement_error(script).expect("a transform alone places nothing");
            assert!(err.contains(closing), "{script}: {err}");
            assert!(
                !err.contains("outside the track")
                    && !err.contains("range ")
                    && !err.contains("no grains start in that range"),
                "{script}: {err}"
            );
        }
    }

    #[test]
    fn ranged_scripts_that_cannot_place_keep_their_non_range_notes() {
        // Ignoring the synthetic track's ranges must not drop the unrelated evaluation notes:
        // an unknown inner operator still explains `mix "bogus 1" @ 25..50`, and a transform
        // before any placement still says it changes nothing.
        let mix = placement_error_for_seconds(r#"mix "bogus 1" @ 25..50"#, Some(10.0))
            .expect("mix of a dropped statement places nothing");
        assert!(
            mix.contains("statement 1's inner mix: 'bogus 1' (statement 1): unknown operator 'bogus' (dropped)"),
            "{mix}"
        );
        assert!(
            !mix.contains("range ")
                && !mix.contains("outside the track")
                && !mix.contains("no grains start in that range"),
            "{mix}"
        );
        let transform = placement_error("backwards 0.5 @ 0s..100s")
            .expect("a ranged transform alone places nothing");
        assert!(
            transform.contains("no grains placed yet, so it changes nothing"),
            "{transform}"
        );
        assert!(!transform.contains("outside the track"), "{transform}");
    }

    #[test]
    fn ranged_placements_that_cannot_place_still_refuse_before_recording() {
        // A range on a statement that can never place (`euclid 0 8`, a mix of one) must not
        // make the synthetic pre-check bail out as if the real beat might make it place: the
        // refusal has to come before `--record` opens the mic.
        for (script, closing) in [
            (
                "euclid 0 8 @ 25..50",
                "'euclid 0 8 @ 25..50' has 0 hits (a rest; write hits > 0 for grains); nothing written",
            ),
            (
                r#"mix "euclid 0 8 @ 25..50""#,
                r#"the script placed no grains: 'mix "euclid 0 8 @ 25..50"' added no grains; nothing written"#,
            ),
            (
                r#"mix "euclid 0 8" @ 25..50"#,
                r#"the script placed no grains: 'mix "euclid 0 8" @ 25..50' added no grains; nothing written"#,
            ),
        ] {
            let err = placement_error_for_seconds(script, Some(10.0))
                .expect("a script that cannot place is refused before recording");
            assert!(err.contains(closing), "{script}: {err}");
        }
    }

    #[test]
    fn ranged_placements_outside_the_requested_take_refuse_before_recording() {
        // A range that is already outside/reversed/empty against the requested take length is
        // dropped whatever the measured beat, so `--record` refuses before opening the mic.
        for (script, expected) in [
            (
                "grid 1 @ 0s..100s",
                "range 0s..100s is outside the track (0..10.0s) (dropped)",
            ),
            (
                "grid 1 @ 0..120",
                "range 0..120 is outside the track (0..100%) (dropped)",
            ),
            (
                "grid 1 @ 50..25",
                "range start is after its end (write 25..50, got 50..25) (dropped)",
            ),
            (
                "grid 1 @ 25..25",
                "range is empty (write A..B with A < B, got 25..25) (dropped)",
            ),
            (
                r#"mix "grid 1" @ 0s..100s"#,
                "range 0s..100s is outside the track (0..10.0s) (dropped)",
            ),
            (
                r#"mix "grid 1 @ 0s..100s" @ 25..50"#,
                "range 0s..100s is outside the track (0..10.0s) (dropped)",
            ),
        ] {
            let err = placement_error_for_seconds(script, Some(10.0))
                .unwrap_or_else(|| panic!("{script} cannot place on a 10 s take"));
            assert!(err.contains(expected), "{script}: {err}");
            assert!(err.contains("nothing written"), "{script}: {err}");
        }
        // A sub-beat synthetic source must still quote the requested take length, not 0.5 s.
        let short = placement_error_for_seconds("grid 1 @ 0s..100s", Some(0.01))
            .expect("0s..100s is outside a 10 ms take");
        assert!(
            short.contains("range 0s..100s is outside the track (0..0.01s) (dropped)"),
            "{short}"
        );
        // A range that may fit for some beat stays for the run after the take: snapping and the
        // grid/pattern windows depend on the measured beat, not the synthetic 500 ms one.
        assert!(placement_error_for_seconds("grid 1 @ 0..50", Some(10.0)).is_none());
        assert!(placement_error_for_seconds("grid 1 @ 0b..100b", Some(2.0)).is_none());
        assert!(placement_error_for_seconds(r#"mix "grid 1" @ 25..50"#, Some(10.0)).is_none());
    }

    #[test]
    fn notes_are_reported_in_statement_order() {
        // Statement 1 places, statement 2 has an empty range (an evaluation note), statement 3
        // is an unknown operator (a parse note). Evaluation notes used to print after every parse
        // note, so statement 3 was reported before statement 2.
        let src = ramp(2000);
        let an = Analysis {
            total_ms: 2000.0,
            beat_ms: 500.0,
        };
        let got =
            evaluate("grid 2 | grid 2 @ 0..0 | bogus 1", &src, &an).expect("grid 2 places grains");
        assert_eq!(got.notes.len(), 2, "{:?}", got.notes);
        assert!(
            got.notes[0].contains("'grid 2 @ 0..0' (statement 2)")
                && got.notes[1].contains("'bogus 1' (statement 3)"),
            "{:?}",
            got.notes
        );
        // A note with no statement number (the stretch pile-up) stays after the per-statement ones.
        let collapsed = evaluate("grid 2 | grid 2 @ 0..0 | stretch 1000000", &src, &an)
            .expect("grid 2 places grains");
        assert_eq!(collapsed.notes.len(), 2, "{:?}", collapsed.notes);
        assert!(
            collapsed.notes[0].contains("'grid 2 @ 0..0' (statement 2)")
                && collapsed.notes[1].contains("stretch 1000000"),
            "{:?}",
            collapsed.notes
        );
        // An inner-mix note belongs to the outer `mix` statement, not to its inner statement
        // number: statement 4's inner bogus 2 must not sort ahead of outer statements 2 and 3.
        let mixed = evaluate(
            "grid 2 | bogus 1 | bogus 2 | mix \"grid 2 | bogus 3\"",
            &src,
            &an,
        )
        .expect("grid 2 places grains");
        assert_eq!(mixed.notes.len(), 3, "{:?}", mixed.notes);
        assert!(
            mixed.notes[0].contains("'bogus 1' (statement 2)")
                && mixed.notes[1].contains("'bogus 2' (statement 3)")
                && mixed.notes[2].starts_with("statement 4's inner mix: 'bogus 3' (statement 2)"),
            "{:?}",
            mixed.notes
        );
        // Inner-mix notes follow the inner script's written order too: a parse note for inner
        // statement 2 must not print before a range note for inner statement 1.
        let inner_mixed = evaluate("grid 2 | mix \"grid 2 @ 0..0 | bogus 1\"", &src, &an)
            .expect("grid 2 places grains");
        assert_eq!(inner_mixed.notes.len(), 2, "{:?}", inner_mixed.notes);
        assert!(
            inner_mixed.notes[0]
                .starts_with("statement 2's inner mix: 'grid 2 @ 0..0' (statement 1)")
                && inner_mixed.notes[1]
                    .starts_with("statement 2's inner mix: 'bogus 1' (statement 2)"),
            "{:?}",
            inner_mixed.notes
        );
        // Written text containing `(statement ` is quoted before the note's own statement number.
        let quoted = evaluate("grid 2 | bogus (statement 99) | bogus 1", &src, &an)
            .expect("grid 2 places grains");
        assert_eq!(quoted.notes.len(), 2, "{:?}", quoted.notes);
        assert!(
            quoted.notes[0].contains("(statement 2)")
                && quoted.notes[1].contains("'bogus 1' (statement 3)"),
            "{:?}",
            quoted.notes
        );
    }

    #[test]
    fn parse_and_run_notes_share_one_cap_for_one_source() {
        // 150 dropped statements (parse notes) and 150 transforms before a placement (run notes)
        // used to print 100 + summary twice: 202 note lines. One source keeps 100 notes, one
        // summary, and the count covers both layers.
        let filter = format!("{}{}{}", "a|".repeat(150), "mirror|".repeat(150), "grid 2");
        let src = ramp(2000);
        let an = Analysis {
            total_ms: 2000.0,
            beat_ms: 500.0,
        };
        let got = evaluate(&filter, &src, &an).expect("the script places grains");
        assert_eq!(
            got.notes.len(),
            gk_lang::MAX_SCRIPT_NOTES + 1,
            "{:?}",
            got.notes
        );
        assert_eq!(
            got.notes[gk_lang::MAX_SCRIPT_NOTES],
            gk_lang::note_summary(200)
        );

        // The refusal path folds the same two layers the same way.
        let no_place = format!("{}{}", "a|".repeat(150), "mirror|".repeat(150));
        let refused = placement_error_for_seconds(&no_place, None).expect("no placement");
        let note_lines: Vec<&str> = refused
            .lines()
            .filter(|l| l.starts_with("note: "))
            .collect();
        assert_eq!(note_lines.len(), gk_lang::MAX_SCRIPT_NOTES + 1, "{refused}");
        assert_eq!(
            note_lines[gk_lang::MAX_SCRIPT_NOTES],
            format!("note: {}", gk_lang::note_summary(200))
        );
    }
}
