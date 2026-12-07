//! Cutter for the grainneukeln Rust port (Python `cutter/sample_cut_tool.py`). Seam 9.
//!
//! So far: the `help` text, byte for byte as Python's `print_help` prints it (`src/help.txt` is a copy of
//! `tests/reference/cutter_help_golden.txt`; `tests/help_golden.rs` fails if the two drift), and the
//! state commands `b`, `l`, `s`, `f` and the verbose toggles, checked by `tests/state_golden.rs` against
//! `tests/reference/cutter_state_golden.json` (oracle, from Python `SampleCutter.run()`).
//!
//! `r` (rewind), `help`, `info` and the WAV toggles are ported from the Python source but have no oracle
//! golden yet (the golden covers `b`, `l`, `s`, `f` and the verbose toggles). Not yet here: `p`, `plot`,
//! `am`, `amc`. `cut` without `-a` is `cut_track` (slice and WAV export),
//! checked against `tests/reference/cutter_cut_golden.json` by `tests/cut_golden.rs` and `tests/cut_samples_golden.rs`. A line whose first word is not one of the handled
//! commands is ignored, as Python ignores an unknown word.

pub mod load;

use gk_audio::{encode_wav_i16, Audio, AudioError};
use std::fs::File;
use std::path::Path;

/// The cutter's `help` output (Python `print_help`), exact bytes.
pub const HELP_TEXT: &str = include_str!("help.txt");

/// The `amchelp` output (Python `show_automix_help`), exact bytes, extracted from the Python source with `ast`.
pub const AMC_HELP_TEXT: &str = include_str!("amc_help.txt");

/// A Python number as the cutter keeps it: `int` until a division or a float operand makes it `float`.
/// Python prints `int` as `4` and `float` as `1.3333333333333333` or `12.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    /// Value as f64 (only used for comparisons and for float results).
    pub fn value(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }

    /// Python `str()` of the number.
    pub fn py_str(self) -> String {
        match self {
            Num::Int(i) => i.to_string(),
            Num::Float(f) => float_repr(f),
        }
    }

    /// Python `self * k` for an int `k`: int stays int, float stays float.
    fn times(self, k: i64) -> Num {
        match self {
            Num::Int(i) => Num::Int(i * k),
            Num::Float(f) => Num::Float(f * k as f64),
        }
    }

    /// Python `self / k` (true division): always float.
    fn over(self, k: i64) -> Num {
        Num::Float(self.value() / k as f64)
    }

    /// Python `self - other`.
    fn minus(self, other: Num) -> Num {
        match (self, other) {
            (Num::Int(a), Num::Int(b)) => Num::Int(a - b),
            _ => Num::Float(self.value() - other.value()),
        }
    }

    /// Python `self + other`.
    fn plus(self, other: Num) -> Num {
        match (self, other) {
            (Num::Int(a), Num::Int(b)) => Num::Int(a + b),
            _ => Num::Float(self.value() + other.value()),
        }
    }
}

/// Python `str(float)` for the magnitudes the cutter prints: shortest round-trip digits, always a `.`.
fn float_repr(f: f64) -> String {
    format!("{f:?}")
}

/// Python `str.isdigit()` for the ASCII inputs the cutter sees.
fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Python `int(s)` for the tokens the state commands feed it; `None` where Python would raise.
fn py_int(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

/// The state the state commands read and write (Python `SampleCutter` attributes of the same names).
#[derive(Clone, Debug, PartialEq)]
pub struct CutterState {
    /// `len(self.audio)` in milliseconds: the fast-forward stop.
    pub audio_ms: i64,
    /// `self.current_position` (`b`, `f`).
    pub begin: Num,
    /// `self.sample_length` (`l`).
    pub length: Num,
    /// `self.auto_mixer_config.sample_length` (`l` also writes it).
    pub config_length: Num,
    /// `self.step` (`s`, `f`).
    pub step: Num,
    /// `self.is_verbose_mode_enabled`.
    pub verbose: bool,
    /// `self._self_feed`: `aminf` toggles it; `load` keeps it (Python sets it only in `__init__`).
    pub self_feed: bool,
    /// `self.is_wav_export_enabled` (`set_wav_enabled` / `set_wav_disabled`).
    pub wav: bool,
    /// `self.audio_file_path`, shown by `info` (empty until a caller sets it).
    pub file_path: String,
}

impl CutterState {
    /// A fresh state: position 0, the given step and length, verbose off.
    pub fn new(audio_ms: i64, step: i64, length: Num) -> Self {
        CutterState {
            audio_ms,
            begin: Num::Int(0),
            length,
            config_length: length,
            step: Num::Int(step),
            verbose: false,
            self_feed: false,
            wav: false,
            file_path: String::new(),
        }
    }

    /// Run one input line through the state commands and return what Python printed for it.
    ///
    /// Python's `run()` takes the first space-separated word; a word made only of `f`s (`f`, `ff`, `fff`)
    /// is the `f` command with the whole line as its argument.
    ///
    /// Where Python raises (for example `l *abc`, or `l /0`) Python prints a traceback and changes nothing.
    /// That traceback text is not reproduced here: such a line changes no state and prints nothing.
    pub fn handle_line(&mut self, line: &str) -> String {
        let first = line.split(' ').next().unwrap_or("");
        // Python: a word that starts and ends with `f` (or `r`) is the `f` (or `r`) command.
        let key = if first.starts_with('f') && first.ends_with('f') {
            "f"
        } else if first.starts_with('r') && first.ends_with('r') {
            "r"
        } else {
            first
        };
        match key {
            "set_verbose_enabled" => {
                self.verbose = true;
                "Verbose mode enabled\n".to_string()
            }
            "set_verbose_disabled" => {
                self.verbose = false;
                "Verbose mode disabled\n".to_string()
            }
            "set_wav_enabled" => {
                self.wav = true;
                "Wav export enabled\n".to_string()
            }
            "set_wav_disabled" => {
                self.wav = false;
                "Wav export disabled\n".to_string()
            }
            "help" => HELP_TEXT.to_string(),
            "info" => self.show_info(),
            "b" => {
                self.set_beginning(line);
                String::new()
            }
            "l" => self.set_length(line),
            "s" => self.set_step(line),
            "f" => {
                self.fast_forward(line);
                String::new()
            }
            "r" => {
                self.rewind(line);
                String::new()
            }
            _ => String::new(),
        }
    }

    /// Python `show_info`: the state lines. Bools print as Python `str(bool)`.
    fn show_info(&self) -> String {
        let py_bool = |b: bool| if b { "True" } else { "False" };
        format!(
            "File path: {}\nCurrent position: {} ms\nSample length: {}\nStep: {}\nWav export enabled: {}\nVerbose mode enabled: {}\nSelf feed enabled: {}\n",
            self.file_path,
            self.begin.py_str(),
            self.length.py_str(),
            self.step.py_str(),
            py_bool(self.wav),
            py_bool(self.verbose),
            py_bool(self.self_feed),
        )
    }

    /// Python `set_beginning`: the second word, if it is all digits, becomes the position.
    fn set_beginning(&mut self, line: &str) {
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() > 1 && is_digits(parts[1]) {
            if let Some(v) = py_int(parts[1]) {
                self.begin = Num::Int(v);
            }
        }
    }

    /// Python `set_length`: `*k` and `/k` apply to the current length, a lone digit word sets it.
    fn set_length(&mut self, line: &str) -> String {
        let mut len = self.length;
        if line.contains('*') {
            match line.split('*').nth(1).and_then(py_int) {
                Some(k) => len = len.times(k),
                None => return String::new(),
            }
        }
        if line.contains('/') {
            match line.split('/').nth(1).and_then(py_int) {
                Some(k) if k != 0 => len = len.over(k),
                _ => return String::new(),
            }
        }
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() == 2 && is_digits(parts[1]) {
            // Python `l N` stores a float.
            len = Num::Float(parts[1].parse::<f64>().unwrap_or(len.value()));
        }
        self.length = len;
        self.config_length = len;
        format!("Sample length: {}\n", len.py_str())
    }

    /// Python `set_step`: `*k` and `/k` apply to the current step, a lone digit word sets it as an int.
    fn set_step(&mut self, line: &str) -> String {
        let mut step = self.step;
        if line.contains('*') {
            match line.split('*').nth(1).and_then(py_int) {
                Some(k) => step = step.times(k),
                None => return String::new(),
            }
        }
        if line.contains('/') {
            match line.split('/').nth(1).and_then(py_int) {
                Some(k) if k != 0 => step = step.over(k),
                _ => return String::new(),
            }
        }
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() == 2 && is_digits(parts[1]) {
            if let Some(v) = py_int(parts[1]) {
                step = Num::Int(v);
            }
        }
        self.step = step;
        format!("Step: {}\n", step.py_str())
    }

    /// Python `rewind`: one step back per `r` in the line, no clamp at the start (the position may go negative).
    fn rewind(&mut self, line: &str) {
        if line.chars().all(|c| c == 'r') {
            let n = line.chars().count() as i64;
            self.begin = self.begin.minus(self.step.times(n));
        }
    }

    /// Python `fast_forward`: one step per `f` in the line, each skipped once it would pass the audio end.
    /// Lines with any character other than `f` do nothing.
    fn fast_forward(&mut self, line: &str) {
        if line.chars().all(|c| c == 'f') {
            for _ in 0..line.chars().count() {
                if self.begin.value() + self.step.value() > self.audio_ms as f64 {
                    break;
                }
                self.begin = self.begin.plus(self.step);
            }
        }
    }
}

/// Python `os.path.basename(path).split(".")[0]`: the base name up to its first dot (the `cut` stem).
pub fn sample_stem(audio_file_path: &str) -> &str {
    let base = audio_file_path.rsplit('/').next().unwrap_or("");
    base.split('.').next().unwrap_or("")
}

/// Python `_cut_track` file name: `<stem>_<start>_<length>.wav`, each number as Python `str()` prints it,
/// so a float length stays `240.0`.
pub fn sample_file_name(stem: &str, start: Num, length: Num) -> String {
    format!("{stem}_{}_{}.wav", start.py_str(), length.py_str())
}

/// pydub `len(AudioSegment)` in milliseconds: `round(1000 * (frames / frame_rate))`, banker's rounding.
pub fn audio_ms(audio: &Audio) -> i64 {
    (1000.0_f64 * (audio.frames() as f64 / audio.sample_rate as f64)).round_ties_even() as i64
}

/// pydub `_parse_position` for one millisecond bound: a negative value counts back from the end, then
/// `frame_count(ms) = ms * (frame_rate / 1000.0)` truncated by `int()`.
fn frame_of(ms: f64, total_ms: i64, sample_rate: u32) -> i64 {
    let ms = if ms < 0.0 {
        total_ms as f64 - ms.abs()
    } else {
        ms
    };
    (ms * (sample_rate as f64 / 1000.0)) as i64
}

/// Python `SampleCutter._cut_track` slice `self.audio[start_cut:start_cut + length]` (milliseconds).
/// Both bounds are clamped to the audio length first, as pydub's `__getitem__` does; an empty or
/// reversed range gives zero frames.
pub fn cut_audio(audio: &Audio, start_cut: Num, length: Num) -> Audio {
    let total_ms = audio_ms(audio);
    let start = start_cut.value().min(total_ms as f64);
    let end = start_cut.plus(length).value().min(total_ms as f64);
    let frames = audio.frames() as i64;
    let s = frame_of(start, total_ms, audio.sample_rate).min(frames);
    let e = frame_of(end, total_ms, audio.sample_rate)
        .min(frames)
        .max(s);
    let ch = audio.channels as usize;
    Audio {
        samples: audio.samples[s as usize * ch..e as usize * ch].to_vec(),
        channels: audio.channels,
        sample_rate: audio.sample_rate,
    }
}

/// Python `length // 2` (floor division by 2) for a cutter number.
fn half_floor(length: Num) -> Num {
    match length {
        Num::Int(i) => Num::Int(i.div_euclid(2)),
        Num::Float(f) => Num::Float((f / 2.0).floor()),
    }
}

/// Python `SampleCutter._adjust_cut_position(current, length, threshold=0.05)`: look for the loudest-peak
/// local maximum of the slice's interleaved int16 samples (|sample| / 2^15 * 100) nearest the middle, and
/// move the cut there when it is further than `threshold * length` from the middle. Returns the new
/// position and the line Python prints (`Adjusted cut position from A to B` or `Cut position not adjusted`).
pub fn adjust_cut_position(
    audio: &Audio,
    current: Num,
    length: Num,
    threshold: f64,
) -> (Num, String) {
    let cut = cut_audio(audio, current, length);
    // Python `int(round(s * 32768))` is not used: the stored int16 is floor(s * 32768), as the WAV encoder does.
    let levels: Vec<f64> = cut
        .samples
        .iter()
        .map(|&s| {
            let v = (s.clamp(-1.0, 1.0) * 32768.0)
                .floor()
                .clamp(-32768.0, 32767.0) as i32;
            (v.abs() as f64 / 2f64.powi(15)) * 100.0
        })
        .collect();
    let half = half_floor(length).value();
    let mut closest: Option<usize> = None;
    let mut closest_distance = f64::INFINITY;
    for i in 1..levels.len().saturating_sub(1) {
        if levels[i] > levels[i - 1] && levels[i] > levels[i + 1] {
            let distance = (i as f64 - half).abs();
            if distance < closest_distance {
                closest_distance = distance;
                closest = Some(i);
            }
        }
    }
    match closest {
        Some(idx) if closest_distance / length.value() > threshold => {
            let adjusted = current.plus(Num::Int(idx as i64)).minus(half_floor(length));
            let line = format!(
                "Adjusted cut position from {} to {}\n",
                current.py_str(),
                adjusted.py_str()
            );
            (adjusted, line)
        }
        _ => (current, "Cut position not adjusted\n".to_string()),
    }
}

/// Python `SampleCutter._cut_track`: with `adjust` (the `-a` flag) the start moves through
/// `adjust_cut_position` first. Cuts the slice, writes it as 16-bit WAV into `destination` under
/// `sample_file_name`, and returns what Python prints: the adjust line (if any) then `Saved <name> to <dest>\n`.
pub fn cut_track(
    audio: &Audio,
    audio_file_path: &str,
    start_cut: Num,
    length: Num,
    adjust: bool,
    destination: &Path,
) -> Result<String, AudioError> {
    let mut stdout = String::new();
    let start_cut = if adjust {
        let (pos, line) = adjust_cut_position(audio, start_cut, length, 0.05);
        stdout.push_str(&line);
        pos
    } else {
        start_cut
    };
    let cut = cut_audio(audio, start_cut, length);
    let name = sample_file_name(sample_stem(audio_file_path), start_cut, length);
    let file = File::create(destination.join(&name))?;
    encode_wav_i16(file, &cut)?;
    stdout.push_str(&format!("Saved {name} to {}\n", destination.display()));
    Ok(stdout)
}

/// Python `autocut` with no count: the starts `0, step, 2*step, ...` while `start + length < len(audio)`
/// (both in ms; `len` is `audio_ms`). A step of 0 or less would make Python loop without end (it keeps
/// writing files at 0); here it returns no starts, a deliberate difference that oracle has not yet ruled on.
pub fn autocut_starts(audio_ms: i64, step: Num, length: Num) -> Vec<Num> {
    let mut starts = Vec::new();
    if step.value() <= 0.0 {
        return starts;
    }
    let mut start = Num::Int(0);
    while start.plus(length).value() < audio_ms as f64 {
        starts.push(start);
        start = start.plus(step);
    }
    starts
}

/// Python `autocut` with no count: one `cut_track` (no adjust) per start from `autocut_starts`. Returns the
/// printed lines in order. The `autocut N` form is `autocut_picked`.
pub fn autocut(
    audio: &Audio,
    audio_file_path: &str,
    step: Num,
    length: Num,
    destination: &Path,
) -> Result<String, AudioError> {
    let mut stdout = String::new();
    for start in autocut_starts(audio_ms(audio), step, length) {
        stdout.push_str(&cut_track(
            audio,
            audio_file_path,
            start,
            length,
            false,
            destination,
        )?);
    }
    Ok(stdout)
}

/// The beat list `autocut N` picks from (Python `self.beats`) and the index chooser (`pick(n)` in `0..n`,
/// Python `random.choice`).
pub struct Picks<'a> {
    pub beats: &'a [i64],
    pub pick: &'a mut dyn FnMut(usize) -> usize,
}

/// Python `autocut N`: `count` times, pick a start from `beats` (ms) with `pick`, skip the cut when
/// `start + step > len(audio)` (Python checks the step, not the length), else `cut_track(start, length)`.
/// `pick(n)` returns an index in `0..n`; Python's `random.choice` is unseeded there, so only membership in
/// `beats` is a checkable property. Empty `beats` is an error (Python raises IndexError).
pub fn autocut_picked(
    audio: &Audio,
    audio_file_path: &str,
    picks: &mut Picks,
    step: Num,
    length: Num,
    count: usize,
    destination: &Path,
) -> Result<String, AudioError> {
    let mut stdout = String::new();
    for _ in 0..count {
        let beats = picks.beats;
        if beats.is_empty() {
            return Err(AudioError::Unsupported(
                "autocut N: no beats to pick a start from".to_string(),
            ));
        }
        let index = (picks.pick)(beats.len()).min(beats.len() - 1);
        let start = Num::Int(beats[index]);
        if start.plus(step).value() > audio_ms(audio) as f64 {
            continue;
        }
        stdout.push_str(&cut_track(
            audio,
            audio_file_path,
            start,
            length,
            false,
            destination,
        )?);
    }
    Ok(stdout)
}

/// The session lines that need the audio: `cut` (with or without ` -a`) and `autocut` with no count.
/// Python `run()` takes the first word; `cut` cuts at the current begin with the current length, `autocut`
/// steps through the track. Returns `None` for every other line, so the caller falls back to
/// `CutterState::handle_line`. `autocut N` picks starts from `beats` through `pick` (see `autocut_picked`).
pub fn handle_audio_line(
    state: &CutterState,
    audio: &Audio,
    picks: &mut Picks,
    dest: &Path,
    line: &str,
) -> Option<Result<String, AudioError>> {
    let first = line.split(' ').next().unwrap_or("");
    // Python passes `self.sample_length` as it is: an int from the load (beat or step), a float after `l`.
    let length = state.length;
    match first {
        "cut" => {
            let adjust = line.contains(" -a");
            Some(cut_track(
                audio,
                &state.file_path,
                state.begin,
                length,
                adjust,
                dest,
            ))
        }
        "autocut" => {
            let word = line.split(' ').nth(1).unwrap_or("");
            if is_digits(word) {
                let count = word.parse::<usize>().unwrap_or(usize::MAX);
                Some(autocut_picked(
                    audio,
                    &state.file_path,
                    picks,
                    state.step,
                    length,
                    count,
                    dest,
                ))
            } else {
                Some(autocut(audio, &state.file_path, state.step, length, dest))
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{CutterState, Num, HELP_TEXT};

    #[test]
    fn help_text_starts_with_usage_header() {
        assert!(HELP_TEXT.starts_with("Usage:\n"));
    }

    fn fixture() -> CutterState {
        CutterState::new(1000, 4, Num::Float(240.0))
    }

    #[test]
    fn float_prints_like_python() {
        let mut s = fixture();
        assert_eq!(s.handle_line("l 120"), "Sample length: 120.0\n");
        assert_eq!(s.handle_line("l /7"), "Sample length: 17.142857142857142\n");
        assert_eq!(s.handle_line("s /3"), "Step: 1.3333333333333333\n");
    }

    #[test]
    fn fast_forward_clamps_at_audio_end() {
        let mut s = fixture();
        s.handle_line("s 4");
        s.handle_line("b 990");
        s.handle_line("f");
        s.handle_line("f");
        s.handle_line("f");
        assert_eq!(s.begin, Num::Int(998));
    }

    #[test]
    fn rewind_steps_back_per_r_without_clamp() {
        let mut s = fixture();
        s.handle_line("b 20");
        s.handle_line("rr");
        assert_eq!(s.begin, Num::Int(12));
        s.handle_line("r");
        s.handle_line("rrr");
        assert_eq!(s.begin, Num::Int(-4));
    }

    #[test]
    fn help_and_wav_toggles_print_like_python() {
        let mut s = fixture();
        assert_eq!(s.handle_line("help"), HELP_TEXT);
        assert_eq!(s.handle_line("set_wav_enabled"), "Wav export enabled\n");
        assert!(s.wav);
        assert_eq!(s.handle_line("set_wav_disabled"), "Wav export disabled\n");
        assert!(!s.wav);
    }

    #[test]
    fn info_prints_python_lines() {
        let mut s = fixture();
        s.file_path = "a.wav".to_string();
        s.handle_line("b 500");
        s.handle_line("set_verbose_enabled");
        assert_eq!(
            s.handle_line("info"),
            "File path: a.wav\nCurrent position: 500 ms\nSample length: 240.0\nStep: 4\nWav export enabled: False\nVerbose mode enabled: True\nSelf feed enabled: False\n"
        );
    }

    #[test]
    fn step_stays_int_under_multiply() {
        let mut s = fixture();
        s.handle_line("s *3");
        assert_eq!(s.step, Num::Int(12));
    }
}

#[cfg(test)]
mod cut_name_tests {
    use super::{sample_file_name, sample_stem, Num};

    #[test]
    fn stem_is_basename_before_first_dot() {
        // python3 -I: os.path.basename(p).split(".")[0]
        assert_eq!(sample_stem("my.song.wav"), "my");
        assert_eq!(sample_stem("/a/b/track.one.mp3"), "track");
        assert_eq!(sample_stem("/a.b/plain"), "plain");
        assert_eq!(sample_stem(".hidden"), "");
    }

    #[test]
    fn file_name_uses_python_str_of_numbers() {
        // python3 -I: str(240.0), str(4)
        assert_eq!(
            sample_file_name("x", Num::Int(4), Num::Float(240.0)),
            "x_4_240.0.wav"
        );
        assert_eq!(
            sample_file_name("x", Num::Int(0), Num::Int(60)),
            "x_0_60.wav"
        );
    }
}
