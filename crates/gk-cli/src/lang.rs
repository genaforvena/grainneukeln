//! `gk -e SCRIPT SOURCE OUT`, `gk run FILE SOURCE OUT` and `gk repl SOURCE OUTDIR`: evaluate a gk script
//! (gk-lang) and render its edit list with the same grain renderer for every script. OUT is a WAV path; its MP3
//! is written next to it with the same stem. The output is levelled with `normalize_loudness`, as every amc render is.
//!
//! First step of L3 (docs/language.md): the beat grid comes from the M1 beat list, `pick onset` reads the
//! source's onset list (gk-onset, raw positions), and grain speed is applied with gk-stretch's pitch-keeping `change_tempo`.
//! `-` as the script (`gk -e - SOURCE OUT`, `gk run - SOURCE OUT`) reads the script from stdin.

use std::fs::{self, File};
use std::io::{BufRead, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gk_audio::Audio;
use gk_lang::Edit;

const USAGE_EXPR: &str = "usage: gk -e 'SCRIPT' SOURCE OUT.wav   (SCRIPT - reads stdin)";
const USAGE_RUN: &str = "usage: gk run FILE SOURCE OUT.wav   (FILE - reads stdin)";
const USAGE_REPL: &str = "usage: gk repl [--play] SOURCE OUTDIR   (one script per line; :q leaves, :stop silences the preview; each line writes the next free OUTDIR/NNN.wav)";

/// The longest output `render` builds: 2^29 frames (about 3.4 h at 44.1 kHz, 2 GiB as f32 mono).
/// A `stretch` factor is exact, so any positive factor reaches this check: on this 24 s source
/// `stretch 0.0001` ends far past the limit and is refused with both numbers, while `stretch 0.01`
/// (about 40 min) passes. The limit bounds a runaway factor, not a real mix.
const MAX_RENDER_FRAMES: usize = 1 << 29;

/// What a script needs from its source, computed once per source (a REPL session reuses it).
pub struct Analysis {
    pub total_ms: f64,
    pub beat_ms: f64,
}

/// The beat grid: the M1 beat list, then the grid's beat interval (beat_grid_floor gives 500 ms for noise).
pub fn analyse(source: &Audio) -> Analysis {
    let total_ms = source.frames() as f64 * 1000.0 / f64::from(source.sample_rate);
    let beats = crate::beats::beats_ms(source);
    let grid = gk_grid::grid_ms(&beats, total_ms.round_ties_even());
    let beat_ms = gk_grains::beat_interval(&grid) as f64;
    Analysis { total_ms, beat_ms }
}

/// Entry point for `gk -e ...` and `gk run ...`; `args` are the words after `-e` or `run`.
pub fn run(mode: &str, args: &[String]) -> ExitCode {
    let usage = if mode == "-e" { USAGE_EXPR } else { USAGE_RUN };
    if args.first().map(String::as_str) == Some("--help")
        || args.first().map(String::as_str) == Some("-h")
    {
        println!("{usage}");
        println!(
            "Evaluates a gk script over SOURCE and writes OUT.wav and OUT.mp3 (the script is the whole program)."
        );
        println!("--dump-grains PATH writes the edit list as `place_ms source_ms reversed` lines.");
        return ExitCode::SUCCESS;
    }
    // `--dump-grains PATH` (anywhere after the mode) writes the edit list as `place_ms source_ms reversed`
    // lines, the same columns as the grid modes' `--dump-grains`, so an edit list can be diffed with a golden.
    let mut dump: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut words = args.iter();
    while let Some(w) = words.next() {
        if w == "--dump-grains" {
            match words.next() {
                Some(p) => dump = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--dump-grains needs a PATH");
                    return ExitCode::from(2);
                }
            }
        } else if w == "--seed" || w.starts_with("--seed=") {
            // The README says the script form has no --seed flag: the seed is a `seed N` statement.
            eprintln!(
                "the script form has no --seed flag: write `seed N` in the script, e.g. `gk -e 'seed 7 | grid 2 | pick random' SOURCE OUT.wav`"
            );
            return ExitCode::from(2);
        } else {
            positional.push(w.clone());
        }
    }
    let [text_arg, src, out] = positional.as_slice() else {
        // `gk -e 'a' -e 'b' SOURCE OUT` reaches here with the second `-e` as a positional word
        // (only the first is the mode), and a bare usage line did not say what was wrong.
        if positional.iter().any(|w| w == "-e" || w == "run") {
            eprintln!(
                "one script per gk: write both statements in one script, joined with | or a newline"
            );
        } else {
            eprintln!("{usage}");
        }
        return ExitCode::from(2);
    };
    let text = if text_arg == "-" {
        match std::io::read_to_string(std::io::stdin()) {
            Ok(t) => t,
            Err(e) => {
                eprintln!(
                    "cannot read the script from stdin: {}",
                    gk_audio::plain_io(&e)
                );
                return ExitCode::from(2);
            }
        }
    } else if mode == "-e" {
        text_arg.clone()
    } else {
        match fs::read_to_string(text_arg) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot read script {text_arg}: {}", gk_audio::plain_io(&e));
                return ExitCode::from(2);
            }
        }
    };
    let source = match gk_audio::read_source(src) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("cannot read source {src}: {}", e.plain());
            return ExitCode::from(2);
        }
    };
    let an = analyse(&source);
    match run_one(&text, &source, &an, Path::new(out), dump.as_deref()) {
        Ok(o) => {
            for note in &o.notes {
                eprintln!("note: {note}");
            }
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            ExitCode::from(code)
        }
    }
}

/// `gk repl SOURCE OUTDIR`: one script per line over one source. Each script that places grains renders
/// OUTDIR/NNN.wav (+ mp3), where NNN is the next free number (reopening the directory never overwrites a take).
/// A bad line prints its notes and the session goes on; `:q` or end of input leaves.
///
/// `--play` (opt-in; needs a terminal for stdin) auditions each successful render through the platform player
/// the Outputs panel uses (`gk_tui::player`): the previous preview is stopped and the new one starts. `:stop`
/// silences the preview and the session goes on.
pub fn repl(args: &[String]) -> ExitCode {
    if args.first().map(String::as_str) == Some("--help")
        || args.first().map(String::as_str) == Some("-h")
    {
        println!("{USAGE_REPL}");
        return ExitCode::SUCCESS;
    }
    let (play, args) = match args.first().map(String::as_str) {
        Some("--play") => (true, &args[1..]),
        _ => (false, args),
    };
    let [src, outdir] = args else {
        eprintln!("{USAGE_REPL}");
        return ExitCode::from(2);
    };
    let interactive = std::io::stdin().is_terminal();
    if play && !interactive {
        eprintln!("--play needs a terminal: piped input is export-only");
        return ExitCode::from(2);
    }
    let source = match gk_audio::read_source(src) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("cannot read source {src}: {}", e.plain());
            return ExitCode::from(2);
        }
    };
    let an = analyse(&source);
    // Fail at start, not at the first render: a missing OUTDIR would otherwise print a write error per
    // line, and the next free NNN scan below already reads the directory.
    if let Err(e) = fs::create_dir_all(outdir) {
        eprintln!("cannot create {outdir}: {e}");
        return ExitCode::from(2);
    }
    let outdir = PathBuf::from(outdir);
    // The next free NNN: a reopened directory keeps its earlier takes (they are never overwritten).
    let mut next = 1usize;
    while outdir.join(format!("{next:03}.wav")).exists() {
        next += 1;
    }
    let mut preview = Preview::new(play);
    let stdin = std::io::stdin();
    loop {
        if interactive {
            eprint!("gk> ");
            let _ = std::io::stderr().flush();
        }
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if text == ":q" || text == ":quit" {
            break;
        }
        if text == ":stop" {
            preview.stop();
            continue;
        }
        let out = outdir.join(format!("{next:03}.wav"));
        match run_one(text, &source, &an, &out, None) {
            Ok(o) => {
                for note in &o.notes {
                    eprintln!("note: {note}");
                }
                next += 1;
                preview.play(&o.wav);
            }
            Err((_, msg)) => {
                if !msg.is_empty() {
                    eprintln!("{msg}");
                }
            }
        }
    }
    ExitCode::SUCCESS
}

/// The REPL's audition (`--play`): one preview at a time, replaced by each new render. A missing player is said
/// once at start, not per line, and never stops the session.
struct Preview {
    backend: Option<gk_tui::player::Backend>,
    child: Option<std::process::Child>,
}

impl Preview {
    fn new(play: bool) -> Self {
        let backend = if play {
            let found = gk_tui::player::detect(gk_tui::player::on_path);
            if found.is_none() {
                eprintln!(
                    "no player found (ffplay, afplay, paplay, aplay): the renders are exported only"
                );
            }
            found
        } else {
            None
        };
        Preview {
            backend,
            child: None,
        }
    }

    /// Stop the running preview (if any) and play `wav` instead.
    fn play(&mut self, wav: &Path) {
        self.stop();
        let Some(backend) = self.backend else {
            return;
        };
        let Some(args) = gk_tui::player::argv(backend, wav, 0.0) else {
            eprintln!("{} cannot play {}", backend.program(), wav.display());
            return;
        };
        match gk_tui::player::spawn(backend.program(), &args) {
            Ok(child) => self.child = child,
            Err(e) => eprintln!("cannot start {}: {e}", backend.program()),
        }
    }

    /// Stop the preview and wait for the player to exit.
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What one script run produced: the WAV it wrote and every note (dropped statements, unapplied
/// speed, ...). The caller decides where the notes go (stderr for `gk -e`, the Run log for the TUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub wav: PathBuf,
    pub grains: usize,
    pub notes: Vec<String>,
}

/// Parse, evaluate and render one script over `source`. An `Err` carries its exit code and
/// message, and the REPL keeps going after it; notes come back in the `Ok` (and are printed for
/// the statements dropped before a failure).
pub fn run_one(
    text: &str,
    source: &Audio,
    an: &Analysis,
    out: &Path,
    dump: Option<&Path>,
) -> Result<Outcome, (u8, String)> {
    run_script(text, source, an, out, dump)
}

/// The TUI's Script route (`ScriptRunner`, docs/language.md "TUI script entry"): the same evaluator
/// as `gk -e`, with the output file named inside `dest_dir` like the amc route's renders. Notes are
/// not printed here: the Run log shows them.
pub fn run_script_to_dir(text: &str, source: &str, dest_dir: &str) -> Result<Outcome, String> {
    let audio = gk_audio::read_source(source)
        .map_err(|e| format!("cannot read source {source}: {}", e.plain()))?;
    let an = analyse(&audio);
    let dir = Path::new(dest_dir);
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let stamp = gk_pult::record::stamp(std::time::SystemTime::now());
    // The stamp is second-resolution: a second render in the same second would overwrite the
    // first take, so a taken name gets a counter instead.
    let mut out = dir.join(format!("script_{stamp}.wav"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("script_{stamp}_{n}.wav"));
        n += 1;
    }
    run_script(text, &audio, &an, &out, None).map_err(|(_, msg)| msg)
}

fn run_script(
    text: &str,
    source: &Audio,
    an: &Analysis,
    out: &Path,
    dump: Option<&Path>,
) -> Result<Outcome, (u8, String)> {
    let mut notes: Vec<String> = Vec::new();
    let script = gk_lang::parse(text);
    notes.extend(script.notes.iter().cloned());
    if gk_lang::split_statements(text).is_empty() {
        // Nothing to place or mute: say the script is empty, not that a placement failed to place.
        // Notes (a dropped statement) come first: they explain the line, the reason reads after.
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
    // `pick onset` reads the source's raw onset positions; the detector runs only when a script asks for them.
    let wants_onsets = script
        .statements
        .iter()
        .any(|s| s.op == "pick" && s.args.first().map(String::as_str) == Some("onset"));
    let onsets = if wants_onsets {
        let mono = gk_onset::mono(&source.samples, source.channels);
        gk_onset::detect::onset_positions_ms(&mono, rate, 0.0)
    } else {
        Vec::new()
    };
    let ((edits, run_notes), band) =
        gk_lang::evaluate_with_band(&script, beat_ms, total_ms, &onsets);
    notes.extend(run_notes.iter().cloned());
    if edits.is_empty() {
        // Same script without its `mute` statements: if that places grains, mute removed them all.
        let unmuted = gk_lang::Script {
            statements: script
                .statements
                .iter()
                .filter(|s| s.op != "mute")
                .map(|s| gk_lang::Stmt {
                    line: s.line,
                    op: s.op.clone(),
                    args: s.args.clone(),
                })
                .collect(),
            notes: Vec::new(),
        };
        let mut msg = if script.statements.iter().any(|s| s.op == "mute")
            && !gk_lang::evaluate_with_onsets(&unmuted, beat_ms, total_ms, &onsets).is_empty()
        {
            "mute removed every grain: nothing to write".to_string()
        } else {
            "the script placed no grains: add a placement (grid, euclid, pat, poly, ...); nothing written"
                .to_string()
        };
        // A --dump-grains path is not written on this failure: say so, or its absence looks like a bug.
        if let Some(path) = dump {
            msg.push_str(&format!(
                " (the grain log {} was not written)",
                path.display()
            ));
        }
        // The notes so far (a dropped statement, ...) stay in the message: a failed run never hides them.
        // They come first, so the reason reads after the line that caused it.
        let mut full = String::new();
        for note in &notes {
            full.push_str(&format!("note: {note}\n"));
        }
        full.push_str(&msg);
        return Err((2, full));
    }
    if let Some(path) = dump {
        let mut log: Vec<Edit> = edits.clone();
        log.sort_by_key(|e| e.place_ms);
        let text: String = log
            .iter()
            .map(|e| {
                let src_ms = e.source_ms.unwrap_or(e.place_ms);
                format!("{} {} {}\n", e.place_ms, src_ms, u8::from(e.reversed))
            })
            .collect();
        if let Err(e) = fs::write(path, text) {
            return Err((
                3,
                format!("UNKNOWN: cannot write grain log {}: {e}", path.display()),
            ));
        }
    }
    let mut render_notes = Vec::new();
    let rendered = render(source, &edits, band, &mut render_notes).map_err(|msg| (2, msg))?;
    notes.extend(render_notes.iter().cloned());
    let grains = edits.len();
    let wav = write_wav_mp3(out, rendered, grains)?;
    Ok(Outcome { wav, grains, notes })
}

/// The render's length in frames: the source's own length, or the end of the last grain when a
/// `stretch` moved grains past it. Past `MAX_RENDER_FRAMES` the script is refused (the Err names the
/// end and the limit): the mix file written for it could not hold that much audio anyway.
///
/// Every edit is counted, including `place_ms == 0`: `stretch` piles grains at 0 and their buffer
/// (place + len) is still the planned length's concern, so a 0-place grain with a long length is
/// not silently dropped from the plan.
fn planned_frames(source: &Audio, edits: &[Edit]) -> Result<usize, String> {
    let rate = source.sample_rate;
    // A list of only filled slots is fully described by the fills (they follow `stretch`). Any
    // other list keeps the source's length: a grain past the shrunk list (or a fill followed by a
    // stretch, which no longer covers the source) must not be cut.
    let minimum = if edits.iter().all(|edit| edit.fill_ms.is_some()) {
        0
    } else {
        source.frames()
    };
    let end = edits
        .iter()
        .map(|e| {
            if let Some(span) = e.fill_ms {
                return gk_mix::ms_to_frames(e.place_ms.saturating_add(span).max(0), rate);
            }
            let len_ms = if e.speed_milli > 0 && e.speed_milli != 1000 {
                gk_mix::stretched_grain_ms(e.len_ms.max(1), rate, e.speed_milli as f64 / 1000.0)
            } else {
                e.len_ms.max(1)
            };
            gk_mix::ms_to_frames(e.place_ms.max(0), rate)
                .saturating_add(gk_mix::ms_to_frames(len_ms.max(1), rate).max(1))
        })
        .fold(minimum, usize::max);
    if end > MAX_RENDER_FRAMES {
        return Err(format!(
            "stretch is too small: the last grain ends at {end} frames ({} s at {rate} Hz), past the {MAX_RENDER_FRAMES}-frame limit; use a larger factor",
            end / rate as usize
        ));
    }
    Ok(end)
}

/// Play every edit into one output buffer and return it, long enough for the last grain.
/// The buffer starts at the source's length and channel count; a grain placed or stretched past the
/// source's end is heard instead of cut off, because the buffer is as long as `planned_frames` says.
/// A grain reads `source_ms` (or its own place when the source position is unbound) for `len_ms`,
/// then optionally runs `speed` (pitch kept), its edge taper and its reverse flag, and is added at `place_ms`.
fn render(
    source: &Audio,
    edits: &[Edit],
    band: Option<gk_lang::Band>,
    notes: &mut Vec<String>,
) -> Result<Audio, String> {
    let ch = usize::from(source.channels.max(1));
    let rate = source.sample_rate;
    let frames = source.frames();
    let end = planned_frames(source, edits)?;
    // One buffer of the planned length; every grain is clipped to it below, so no index can pass it.
    let mut out = vec![0.0f32; end * ch];
    for e in edits {
        let start = e.source_ms.unwrap_or(e.place_ms);
        if start < 0 {
            continue;
        }
        let start_f = gk_mix::ms_to_frames(start, rate);
        let want = gk_mix::ms_to_frames(e.len_ms.max(1), rate).max(1);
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
        let at = gk_mix::ms_to_frames(e.place_ms.max(0), rate);
        if let Some(span) = e.fill_ms {
            let slot_end = gk_mix::ms_to_frames(e.place_ms.saturating_add(span).max(0), rate);
            fit_grain_to_slot(&mut grain.samples, ch, slot_end.saturating_sub(at));
        }
        let n = grain.frames();
        if n == 0 {
            continue;
        }
        apply_taper(&mut grain.samples, ch, n, e.env_pct);
        if e.accent_db != 0.0 {
            // The `acc` accent, as a gain on the shaped grain: the same dB-to-factor step amc uses
            // (`apply_gain_i16`), on the float samples so nothing is quantized twice.
            let factor = 10f64.powf(e.accent_db / 20.0) as f32;
            for sample in &mut grain.samples {
                *sample *= factor;
            }
        }
        if let Some(b) = band {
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

/// Keep all frames in a filled slot covered. Reflect a short cut at its edges so
/// the same endpoint samples meet, instead of jumping to the start.
fn fit_grain_to_slot(samples: &mut Vec<f32>, channels: usize, frames: usize) {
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
fn apply_taper(samples: &mut [f32], ch: usize, n: usize, env_pct: i64) {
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

/// Level, quantise and write the WAV and its MP3 (the same steps as the amc render's `write_output`).
/// An OUT that is an existing directory gets `out.wav` inside it, like the amc form's output dir;
/// any other OUT is a file name whose extension is replaced (`out.mp3` also writes `out.wav`).
fn write_wav_mp3(out: &Path, mut audio: Audio, grains: usize) -> Result<PathBuf, (u8, String)> {
    let wav: PathBuf = if out.is_dir() {
        out.join("out.wav")
    } else if out.extension().is_some_and(|x| x == "wav") {
        out.to_path_buf()
    } else {
        out.with_extension("wav")
    };
    for s in audio.samples.iter_mut() {
        *s = (s.clamp(-1.0, 1.0) * 32768.0).floor() / 32768.0;
    }
    gk_audio::loudness::normalize_loudness(&mut audio.samples);
    if let Some(dir) = wav.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(e) = fs::create_dir_all(dir) {
            // Name the directory that failed, as the amc path does (novice finding #1004).
            return Err((
                3,
                format!(
                    "UNKNOWN: cannot write {}: the directory {} could not be created: {}",
                    wav.display(),
                    dir.display(),
                    gk_audio::plain_io(&e)
                ),
            ));
        }
    }
    let result = File::create(&wav)
        .map_err(gk_audio::AudioError::Io)
        .and_then(|f| gk_audio::encode_wav_i16(BufWriter::new(f), &audio))
        .and_then(|()| {
            let mp3 = gk_audio::encode_mp3(&audio)?;
            fs::write(wav.with_extension("mp3"), mp3).map_err(gk_audio::AudioError::Io)
        });
    match result {
        Ok(()) => {
            println!(
                "wrote {} ({grains} grains, {} frames at {} Hz)",
                wav.display(),
                audio.frames(),
                audio.sample_rate
            );
            Ok(wav)
        }
        Err(e) => Err((
            3,
            format!("UNKNOWN: cannot write {}: {}", wav.display(), e.plain()),
        )),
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
    fn a_slow_grain_counts_its_stretched_length_in_the_plan() {
        // At 1000 Hz, a 100 ms grain at speed 0.5 plays 200 ms: the stretch keeps pitch, so half
        // speed doubles the length. The plan must hold it whole, not clip it at the unstretched end.
        let src = ramp(50);
        let mut slow = edit(0, 0, 100, false);
        slow.speed_milli = 500;
        assert_eq!(planned_frames(&src, &[slow]), Ok(200));
    }
}
