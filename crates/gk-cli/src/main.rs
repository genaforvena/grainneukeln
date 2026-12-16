//! `gk SOURCE DEST_DIR amc [--seed N]`: the M1 single-line binary.
//!
//! M1 pipeline: decode (seam 1) -> onset envelope and beat track (seam 2) -> beat grid with the
//! 500 ms floor (seam 3) -> rw grain plan (seam 4) -> nobpf output mix (seam 5) -> 16-bit WAV.
//! Parameters follow `tests/reference/make_m1_reference.py`: sample length 120 ms, window
//! divider 4, no target cut. Whole-track speed `s` is applied to the mix (Python runner.py); per-grain
//! speed `ss` is applied per grain slot (Python `_create_chunk`); `c <low> <high>` applies the band-pass to each
//! grain slice before the overlay. A `c <low>,<high>;2:<low>,<high>` band list with `src2 <path>` runs the
//! multi-channel start order (`rw` only, mono, no speed, snap or reverse).

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use gk_audio::Audio;
use gk_cli::amc::{parse_amc_line, resolve_length, whole_ms, AmcRequest, TargetLength};
#[cfg(test)]
use gk_cli::amc::{parse_channels, LengthOp};
use gk_cli::beats::{beats_ms, M1_TIGHTNESS};
use gk_cli::uxn_feedback;
use gk_stretch::change_tempo;

mod series;

/// M1 grain length in milliseconds (`sample_length=120` in the M1 reference).
pub const M1_SAMPLE_LENGTH_MS: i64 = 120;
/// M1 window divider (`window_divider=4` in the M1 reference).
pub const M1_WINDOW_DIVIDER: usize = 4;

/// Command-line arguments, same positional grammar as main.py.
#[derive(Parser, Debug, PartialEq)]
#[command(
    name = "gk",
    about = "Granular rhythm-driven resynthesis: slice audio on its beat and stitch it into a new WAV",
    after_help = "Examples:
  gk
  gk cut song.mp3 samples
  gk song.mp3 output amc
  gk song.mp3 output amc l /2 s 0.9
  gk song.mp3 output amc m q pat bembe
  gk --record 15 --seed 1 \"\" output amc
  gk -e 'slice /2 | grid 2 | pick random | backwards 0.2' song.mp3 out.wav
  gk run tresillo.gk song.mp3 out.wav

Scripts (the gk language, docs/language.md): `gk -e 'SCRIPT' SOURCE OUT.wav` runs one line, `gk run FILE SOURCE OUT.wav`
runs a file. Put `seed N` in the script for a fixed take; a script without it uses seed 0. --seed is for amc only.

amc keys: l grain length, s mix speed, ss grain speed, m mode (rw, q, poly, lib), c bands,
w window divider, seed. A [a,b,c] value renders one file per combination.
Each amc render writes a 16-bit WAV and a 320 kbps MP3 with the same stem (Python's mp3 export).

Optional tools, looked up on PATH: afplay/ffplay/paplay/aplay (playback),
ffmpeg/pw-record/parecord/arecord (recording)."
)]
pub struct Cli {
    /// Audio file (WAV, MP3, FLAC, Ogg, M4A), YouTube URL or search text. Not needed with --tui.
    pub source: Option<PathBuf>,
    /// Directory where the rendered WAV is written. Not needed with --tui.
    pub dest_dir: Option<PathBuf>,
    /// The amc line, quoted or not: `amc`, then key and value pairs.
    // The words are joined with spaces, as Python's positional `commands...`. `allow_negative_numbers` lets a value
    // such as `fg -9` reach the amc parser; clap would otherwise read `-9` as a flag.
    #[arg(allow_negative_numbers = true)]
    pub commands: Vec<String>,
    /// Seed for the random generator (default: taken from the clock).
    #[arg(long)]
    pub seed: Option<u64>,
    /// Debug: write the grain log to PATH, one line per grain: `window start_ms length_ms` for `rw`,
    /// `place_ms source_ms reversed` for `m q`, `m poly` and `m lib` (enough to cut picture like the sound).
    #[arg(long)]
    pub dump_grains: Option<PathBuf>,
    /// Name this render as one combination of a series (the label `describe_combination` gives it), as the TUI's
    /// Run panel does for each render of a series. Written as Python's `name_suffix`: `grain_cut<ms>_<label>_<stamp>.wav`.
    #[arg(long, value_name = "LABEL", hide = true)]
    pub series_label: Option<String>,
    /// Write only the MP3 (the pult and TUI's Run panel with WAV off, Python `wav_export` false). Hidden: TUI-only.
    #[arg(long, hide = true)]
    pub mp3_only: bool,
    /// The Python process that renders this already imported `librosa.effects` (the TUI's Run panel sends it after
    /// its first render), so the import word is not drawn again. Hidden: TUI-only.
    #[arg(long, hide = true)]
    pub effects_imported: bool,
    /// Accepted for compatibility; the output is the same with or without it.
    #[arg(long)]
    pub low_memory: bool,
    /// Open the terminal UI (F1 shows the keys; q, Ctrl+Q or Ctrl+C quits).
    #[arg(long)]
    pub tui: bool,
    /// Record SECONDS of live mic audio as the source (default 10).
    #[arg(long, value_name = "SECONDS", num_args = 0..=1, default_missing_value = "10")]
    pub record: Option<f64>,
    /// Capture source for --record (see --list-inputs).
    #[arg(long, value_name = "DEV")]
    pub record_device: Option<String>,
    /// Pin the capture backend: pw-record | parecord | ffmpeg | arecord.
    #[arg(long, value_name = "BACKEND")]
    pub record_backend: Option<String>,
    /// List capture backends and sources, then exit.
    #[arg(long)]
    pub list_inputs: bool,
    /// Serve the phone remote ("pult") on the LAN at PORT (default 8731).
    #[arg(long, value_name = "PORT", num_args = 0..=1, default_missing_value = "8731")]
    pub pult: Option<u16>,
    /// Interface for --pult (default 0.0.0.0).
    #[arg(long, value_name = "ADDR")]
    pub pult_bind: Option<String>,
    /// When the source is a search query, pick result N (1-based; default 1).
    #[arg(long, value_name = "N")]
    pub pick: Option<usize>,
    /// Render a sequence whose parameters come from a Uxn ROM (default: the built-in one).
    #[arg(long, value_name = "ROM_PATH", num_args = 0..=1, default_missing_value = "__default__")]
    pub uxn_ctrl: Option<String>,
    /// Number of Uxn ticks (default 8; 0 also means 8; negative is refused).
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    pub uxn_ticks: Option<i64>,
    /// Step between Uxn tick numbers (default 1; 0 and negative are refused).
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    pub uxn_stride: Option<i64>,
    /// First Uxn tick number (default 0; negative is refused).
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    pub uxn_start: Option<i64>,
    /// With --uxn-ctrl: feed the source's measured rhythm density back into each tick.
    #[arg(long)]
    pub uxn_feedback: bool,
}

/// The first Python flag the user set that this binary does not implement yet, with the
/// parity-matrix row that owns it. `None` when every set flag is ported.
pub fn unported_flag(_cli: &Cli) -> Option<&'static str> {
    None
}

impl Cli {
    /// The source path. Only called after `main` has checked the positionals (they are absent with `--tui`).
    pub fn source(&self) -> &Path {
        self.source.as_deref().unwrap_or(Path::new(""))
    }

    /// The destination directory. Same contract as `source`.
    pub fn dest_dir(&self) -> &Path {
        self.dest_dir.as_deref().unwrap_or(Path::new(""))
    }

    /// The positional words as one amc line (Python `handle_input` gets the same list).
    pub fn command_line(&self) -> String {
        self.commands.join(" ")
    }
}

/// Reject arguments outside the M1 scope, and resolve the seed: the `seed <n>` token and `--seed`
/// must agree when both are given. Returns the amc request with the resolved seed.
pub fn check_m1_scope(cli: &Cli) -> Result<AmcRequest, String> {
    check_m1_scope_line(&cli.command_line(), cli.seed)
}

/// `check_m1_scope` for one amc line: `--seed` fills the seed when the line has none.
pub fn check_m1_scope_line(line: &str, seed_flag: Option<u64>) -> Result<AmcRequest, String> {
    let mut req = parse_amc_line(line)?;
    match (req.seed, seed_flag) {
        (Some(t), Some(f)) if t != f => {
            return Err(format!(
                "seed {t} in the amc line conflicts with --seed {f}; give one of them"
            ))
        }
        (None, Some(f)) => req.seed = Some(f),
        _ => {}
    }
    Ok(req)
}

/// What the M1 pipeline decided on the way to the render, for evidence and debugging.
#[derive(Debug, Clone, PartialEq)]
pub struct M1Trace {
    /// Tempo estimate from `beat_track` (BPM).
    pub tempo_bpm: f64,
    /// Beat times in ms, as used for the grid.
    pub beats_ms: Vec<i64>,
    /// Grid boundaries in ms after the 500 ms floor.
    pub grid_ms: Vec<i64>,
    /// Grain plan (window index, start, length).
    pub plan: gk_grains::Plan,
    /// The rw edit list of `plan` (output place, source start, reversed): the same cuts as `plan`, in the
    /// shape `--dump-grains` logs for the other modes. The rw dump itself stays the window log.
    pub edits: Vec<gk_grains::Edit>,
}

/// Whole-track speed (Python `AutoMixerRunner.run`): `change_audioseg_tempo` on the finished mix,
/// only when the speed is not 1.0. Unity returns the mix untouched, so the default M1 path is unchanged.
///
/// The Python mix is a pydub `AudioSegment`, i.e. already int16; the stretch therefore sees the
/// quantised samples. The Rust mix is f32, and the phase vocoder is not scale-invariant to that
/// rounding (a lib mix with `env 8` at `s 1.3` diverged by 4103 LSB from the unquantised input), so
/// quantise to the int16 grid first, exactly as the WAV export would.
pub fn apply_whole_track_speed(mut mix: Audio, speed: Option<f64>) -> Result<Audio, String> {
    match speed {
        Some(s) if s != 1.0 => {
            // Python's mix is int16 already, so the inverse on our f32 grid is floor(v * 32768)
            // clamped. Not round: the stretch's own read-back is 32767 (gk-stretch
            // `quantise_pcm`), so rounding here double-rounds and regressed l2-pin
            // `rw_l_w_s_ss` to max 5050 LSB (floor renders the Python-matching bytes; oracle #1973).
            for v in mix.samples.iter_mut() {
                *v = (v.clamp(-1.0, 1.0) * 32768.0)
                    .floor()
                    .clamp(-32768.0, 32767.0)
                    / 32768.0;
            }
            change_tempo(&mix, s).map_err(|e| format!("UNKNOWN: whole-track speed {s} failed: {e}"))
        }
        _ => Ok(mix),
    }
}

/// The beat period (ms) the M1 beat pipeline gives the source (on the mono mix, as librosa), and the source length (ms). Falls back to the
/// 120 ms sample length when the grid has no beat interval, as Python does.
/// The `tl` length of an amc request in whole ms (Python `target_ms`): `tl src` is the source length, and
/// `tl <seconds>` is `int(round(seconds * 1000))`, half to even as Python rounds. `None` when no `tl` is given.
fn target_ms_for(request: &AmcRequest, source: &Audio) -> Option<i64> {
    match request.target_length? {
        TargetLength::Source => Some(beat_period_and_total_ms(source).1),
        TargetLength::Seconds(s) => Some((s * 1000.0).round_ties_even() as i64),
    }
}

/// Python `len(audio)` in milliseconds: pydub returns `round(1000 * frame_count / frame_rate)` (half to even),
/// not a truncating integer division. Truncating lost up to 1 ms (44 frames at 44.1 kHz) on every render.
fn pydub_len_ms(frames: usize, rate: u32) -> i64 {
    (1000.0 * frames as f64 / f64::from(rate)).round_ties_even() as i64
}

fn beat_period_and_total_ms(source: &Audio) -> (f64, i64) {
    let rate = source.sample_rate;
    let total_ms = pydub_len_ms(source.frames(), rate);
    let grid = beats_ms(source);
    let beat_period = gk_grains::beat_interval(&grid);
    let beat_period = if beat_period > 0 {
        beat_period as f64
    } else {
        M1_SAMPLE_LENGTH_MS as f64
    };
    (beat_period, total_ms)
}

/// The grain length an amc request asks for: its `l` ops resolved against the default base, the beat
/// period of `source` (Python `sample_cut_tool` sets `sample_length = beat` on load).
fn request_length_ms(request: &AmcRequest, source: &Audio) -> Result<f64, String> {
    resolve_length(&request.length_ops, || grain_base_ms(source))
}

fn grain_base_ms(source: &Audio) -> i64 {
    beat_period_and_total_ms(source).0 as i64
}

/// Python `PolyphonicAutoMixer.mix` on decoded mono audio (`m poly`, with `pr` streams or the default
/// 4 against 3). Onsets are snapped to the finest grid the streams share (beat / lcm of the ratios).
/// The render is 16-bit exact (Python works on int16 too); stereo renders per channel, and `ss` on stereo
/// tempo-changes the interleaved grain as `q` does.
#[allow(clippy::too_many_arguments)]
pub fn render_poly(
    source: &Audio,
    seed: u64,
    streams: &[gk_mix::poly_plan::PolyStream],
    env_pct: f64,
    reverse_prob: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
) -> Result<(Audio, Vec<gk_grains::Edit>), String> {
    let rate = source.sample_rate;
    let (beat_period, total_ms) = beat_period_and_total_ms(source);
    let cycle = gk_mix::poly_plan::cycle_of(streams)
        .ok_or_else(|| "amc pr: the ratios' least common multiple is too large".to_string())?;
    let sub_ms = beat_period / cycle as f64;
    let mono = gk_onset::mono(&source.samples, source.channels);
    let onsets = gk_onset::detect::onset_positions_ms(&mono, rate, sub_ms);
    let mut rng = gk_mix::pyrandom::PyRandom::seed(seed);
    let plan = gk_mix::poly_plan::plan_poly(
        beat_period,
        streams,
        total_ms,
        &onsets,
        reverse_prob,
        grain_speed != 1.0,
        &mut rng,
    );
    let edits: Vec<gk_grains::Edit> = plan
        .iter()
        .map(|g| gk_grains::Edit {
            place_ms: g.place_ms,
            source_ms: g.start_ms,
            reversed: g.reverse,
            len_ms: g.len_ms,
            env_pct: env_pct.round_ties_even() as i64,
            speed_milli: (grain_speed * 1000.0).round_ties_even() as i64,
            fill: false,
            slot: 0,
            shaped: false,
            cut_ms: 0,
            stream: 0,
            band: None,
        })
        .collect();
    // Python cuts every channel from the same grain starts (`_create_grain`), so one plan renders all channels.
    let chans = per_channel_i16(source);
    let refs: Vec<&[i16]> = chans.iter().map(Vec::as_slice).collect();
    let out = gk_mix::poly_plan::render_poly_edits_i16(
        &refs,
        rate,
        &gk_mix::poly_plan::poly_edits(&plan),
        streams.len(),
        total_ms,
        env_pct,
        bands,
        grain_speed,
    )
    .map_err(|e| format!("band filter: {e}"))?;
    let audio = Audio {
        samples: out.iter().map(|&v| f32::from(v) / 32768.0).collect(),
        channels: chans.len() as u16,
        sample_rate: rate,
    };
    Ok((audio, edits))
}

/// Python `QuantizedAutoMixer` on decoded mono audio (`m q`): the beat grid of the M1 pipeline sets the beat
/// period, the euclid E(k, n) sets the slot grid, and onsets (snapped to the slot) are the grain sources.
/// Fill grains sit at -6 dB. The render is 16-bit grid exact (Python works on int16 too); stereo is refused.
#[allow(clippy::too_many_arguments)]
pub fn render_q(
    source: &Audio,
    seed: u64,
    k: i64,
    n: i64,
    cycle_beats: f64,
    fill: bool,
    fill_gain_db: f64,
    swing_pct: f64,
    env_pct: f64,
    reverse_prob: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accent_map: Option<&str>,
    snap: bool,
    src2: Option<(&[Vec<i16>], &[bool])>,
) -> Result<(Audio, Vec<gk_grains::Edit>), String> {
    let pattern = gk_mix::quantize::euclidean(k, n);
    // Python cycles a short `acc` map to the pattern length (`resolve_pattern` does the same for `pat`).
    let accents = match accent_map {
        Some(spec) => {
            let map = gk_mix::pattern::parse_accents(spec)?;
            Some(
                (0..pattern.len())
                    .map(|i| map[i % map.len()])
                    .collect::<Vec<f64>>(),
            )
        }
        None => None,
    };
    render_q_pattern(
        source,
        seed,
        &pattern,
        cycle_beats,
        fill,
        fill_gain_db,
        swing_pct,
        env_pct,
        reverse_prob,
        bands,
        grain_speed,
        accents.as_deref(),
        snap,
        src2,
    )
}

/// Split interleaved f32 source samples into one int16 vector per channel (the round-and-clamp Python's
/// int16 AudioSegment samples come from).
fn per_channel_i16(source: &Audio) -> Vec<Vec<i16>> {
    let ch = usize::from(source.channels.max(1));
    (0..ch)
        .map(|c| {
            source
                .samples
                .iter()
                .skip(c)
                .step_by(ch)
                .map(|v| (v * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16)
                .collect()
        })
        .collect()
}

/// `m q` over any hit/rest pattern (Python `pat`/`cyc`): `pattern` is one cycle of `cycle_beats` beats.
/// `render_q` is this with the euclid pattern and a one-beat cycle.
#[allow(clippy::too_many_arguments)]
pub fn render_q_pattern(
    source: &Audio,
    seed: u64,
    pattern: &[u8],
    cycle_beats: f64,
    fill: bool,
    fill_gain_db: f64,
    swing_pct: f64,
    env_pct: f64,
    reverse_prob: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    accents: Option<&[f64]>,
    snap: bool,
    src2: Option<(&[Vec<i16>], &[bool])>,
) -> Result<(Audio, Vec<gk_grains::Edit>), String> {
    let rate = source.sample_rate;
    let (beat_period, total_ms) = beat_period_and_total_ms(source);
    let slot_ms = beat_period * cycle_beats / pattern.len().max(1) as f64;
    let grain_len = gk_mix::q_plan::grain_len_for(slot_ms);
    // The mono mix is only for onset detection: scope it so it is freed before the render holds its copies.
    let onsets = {
        let mono = gk_onset::mono(&source.samples, source.channels);
        gk_onset::detect::onset_positions_ms(&mono, rate, slot_ms)
    };
    let mut rng = gk_mix::pyrandom::PyRandom::seed(seed);
    let plan = gk_mix::q_plan::plan_q(
        beat_period,
        pattern,
        total_ms,
        cycle_beats,
        &onsets,
        fill,
        swing_pct,
        reverse_prob,
        snap,
        grain_speed != 1.0,
        &mut rng,
    );
    let edits: Vec<gk_grains::Edit> = plan
        .iter()
        .map(|g| gk_grains::Edit {
            place_ms: g.place_ms,
            source_ms: g.start_ms,
            reversed: g.reverse,
            len_ms: g.len_ms,
            env_pct: env_pct.round_ties_even() as i64,
            speed_milli: (grain_speed * 1000.0).round_ties_even() as i64,
            fill: g.fill,
            slot: g.slot,
            shaped: g.shaped,
            cut_ms: g.cut_ms,
            stream: 0,
            band: None,
        })
        .collect();
    // Python cuts every channel of the stereo AudioSegment from the same grain starts and reverses
    // (`_create_grain`), so one plan (drawn on the mono mix, as onsets are) renders all channels.
    let fill_db = if fill { fill_gain_db } else { 0.0 };
    let chans = per_channel_i16(source);
    let channels = chans.len() as u16;
    let refs: Vec<&[i16]> = chans.iter().map(Vec::as_slice).collect();
    let src2 = src2.map(|(channels, band_source2)| gk_mix::q_plan::Src2 {
        channels,
        band_source2,
    });
    let out = gk_mix::q_plan::render_q_edits_i16_src2(
        &refs,
        rate,
        &edits,
        total_ms,
        slot_ms,
        grain_len,
        fill_db,
        env_pct,
        bands,
        grain_speed,
        accents,
        src2,
    )
    .map_err(|e| format!("band filter: {e}"))?;
    // The i16 channel copies are not needed once the render is done: free them before the f32 output is built.
    drop(refs);
    drop(chans);
    let audio = Audio {
        samples: out.iter().map(|&v| f32::from(v) / 32768.0).collect(),
        channels,
        sample_rate: rate,
    };
    Ok((audio, edits))
}

/// Python `LibraryAutoMixer` on decoded mono audio (`m lib`): grains are cut on the beat grid, their four
/// axes are calibrated and clustered (k-means), and the sequence walks the clusters (`sim` or `con`).
/// Every grain is enveloped by `env_pct` (Python default 8). The render is f32 like `rw`; stereo renders per channel.
#[allow(clippy::too_many_arguments)]
pub fn render_lib(
    source: &Audio,
    seed: u64,
    k: usize,
    contrast: bool,
    grain_len_ms: i64,
    env_pct: f64,
    bands: &[Option<(f64, f64)>],
    grain_speed: f64,
    reverse_prob: f64,
) -> Result<(Audio, Vec<gk_grains::Edit>), String> {
    // Features are measured on the channel mean (as Python's `_to_mono_float`); the render keeps every
    // channel, and `ss` tempo-changes the interleaved grain.
    let rate = source.sample_rate;
    let total_ms = pydub_len_ms(source.frames(), rate);
    let (_tempo, frames) = {
        let mono = gk_onset::mono(&source.samples, source.channels);
        let env = gk_onset::beat_onset_envelope(&mono, rate);
        gk_onset::beat_track(&env, rate, M1_TIGHTNESS, true)
    };
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    // Python floors the beats before the lib mixer (`beat_grid_floor`): fewer than 4 beats become the even 500 ms grid.
    let beats_ms = gk_grid::grid_ms(&beats_ms, total_ms as f64);
    let positions = gk_mix::lib_plan::grain_positions(&beats_ms, total_ms, grain_len_ms);
    let norm = gk_mix::lib_plan::library_features(source, &positions, grain_len_ms);
    let steps = ((total_ms as f64 / grain_len_ms as f64).round_ties_even() as usize).max(1);
    let seq = gk_mix::lib_plan::lib_sequence(&norm, k, contrast, seed, steps);
    // One draw list for the edit list and the render, so the log records the cuts actually reversed
    // instead of marking every cut forward.
    let reverses = gk_mix::lib_plan::reverse_draws(seq.len(), reverse_prob, seed);
    // The render arguments, not the plan, set the taper and speed of every slot (see step 1b).
    let edits: Vec<gk_grains::Edit> =
        gk_mix::lib_plan::lib_edits(&positions, grain_len_ms, &seq, &reverses)
            .into_iter()
            .map(|e| gk_grains::Edit {
                env_pct: env_pct.round_ties_even() as i64,
                speed_milli: (grain_speed * 1000.0).round_ties_even() as i64,
                ..e
            })
            .collect();
    let audio =
        gk_mix::lib_plan::render_lib(source, &edits, grain_len_ms, env_pct, bands, grain_speed)
            .map_err(|e| format!("band filter: {e}"))?;
    Ok((audio, edits))
}

/// Run the M1 pipeline on decoded audio and return the rendered audio.
pub fn render_m1(
    source: &Audio,
    seed: u64,
    sample_length_ms: f64,
    grain_speed: f64,
    band: Option<(f64, f64)>,
) -> Audio {
    render_m1_traced(
        source,
        seed,
        sample_length_ms,
        grain_speed,
        band,
        false,
        0.0,
        0.0,
        M1_WINDOW_DIVIDER,
        None,
    )
    .0
}

/// The M1 beat tracking on the mono mix: `(tempo_bpm, beat_times_ms, grid_ms)`. Python's `beat_track` with the
/// M1 tightness, then the grid from the beats and the duration in ms.
pub fn m1_grid(source: &Audio) -> (f64, Vec<i64>, Vec<i64>) {
    let mono = gk_onset::mono(&source.samples, source.channels);
    let env = gk_onset::beat_onset_envelope(&mono, source.sample_rate);
    let (tempo, frames) = gk_onset::beat_track(&env, source.sample_rate, M1_TIGHTNESS, true);
    let beats_ms: Vec<i64> = gk_onset::beat_times_s(&frames, source.sample_rate)
        .iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    // Duration in ms as the Python reference: int(round(len * 1000 / SR)).
    let duration_ms =
        (mono.len() as f64 * 1000.0 / f64::from(source.sample_rate)).round_ties_even();
    let grid = gk_grid::grid_ms(&beats_ms, duration_ms);
    (tempo, beats_ms, grid)
}

/// Run the M1 pipeline and also return its trace (tempo, beats, grid, grain plan).
#[allow(clippy::too_many_arguments)]
pub fn render_m1_traced(
    source: &Audio,
    seed: u64,
    sample_length_ms: f64,
    grain_speed: f64,
    band: Option<(f64, f64)>,
    snap: bool,
    env_pct: f64,
    reverse_prob: f64,
    window_divider: usize,
    target_ms: Option<i64>,
) -> (Audio, M1Trace) {
    let (tempo, beats_ms, grid) = m1_grid(source);
    let stretched_ms =
        |length_ms: i64| gk_mix::stretched_grain_ms(length_ms, source.sample_rate, grain_speed);
    let shaped = env_pct > 0.0 || reverse_prob > 0.0 || (snap && grain_speed != 1.0);
    let (plan, rendered) = if shaped {
        // Grain shape (env, rv), and snap together with `ss`.
        let plan = gk_grains::plan_rw_shaped(
            &grid,
            window_divider,
            sample_length_ms,
            seed,
            target_ms,
            snap,
            reverse_prob,
            &stretched_ms,
        );
        let cut_ms = if grain_speed == 1.0 {
            Some(plan.output_ms)
        } else {
            plan.target_ms
        };
        let rendered = gk_mix::play_shaped(
            source,
            &plan.grains,
            snap,
            env_pct,
            band,
            grain_speed,
            cut_ms,
        )
        .expect("shaped grain render");
        (plan, rendered)
    } else if snap {
        let plan =
            gk_grains::plan_rw_snap(&grid, window_divider, sample_length_ms, seed, target_ms);
        let rendered = gk_mix::play_snap(source, &plan.grains, plan.output_ms, band)
            .expect("snap stretch of an in-range slot");
        (plan, rendered)
    } else {
        let plan = gk_grains::plan_rw_speed(
            &grid,
            window_divider,
            sample_length_ms,
            seed,
            target_ms,
            &stretched_ms,
        );
        // Grain speed 1.0 is the unity path; the stretch cannot fail on the slots built here.
        let rendered = if grain_speed == 1.0 {
            gk_mix::play_unity(source, &plan.grains, plan.output_ms, band)
        } else {
            gk_mix::play_stretch(source, &plan.grains, grain_speed, plan.target_ms, band)
        }
        .expect("per-grain stretch of an in-range speed");
        (plan, rendered)
    };
    let trace = M1Trace {
        tempo_bpm: tempo,
        beats_ms,
        grid_ms: grid,
        edits: gk_grains::edit_list(&plan),
        plan,
    };
    (rendered, trace)
}

/// Grain log text: one line per grain, `window start_ms length_ms`.
pub fn grain_log(plan: &gk_grains::Plan) -> String {
    plan.grains
        .iter()
        .map(|g| format!("{} {} {}\n", g.window, g.start_ms, g.length_ms))
        .collect()
}

/// Output path for one combination of a series, as Python `tui/engine.py` `run()` names it:
/// `DEST_DIR/grain_cut<grain_ms>_<label>_<stamp>.wav`, with `<stamp>` the `YYYYMMDD-HHMMSS` of the
/// render (UTC here; Python uses local time).
///
/// The label is sanitised as Python does for `name_suffix`: every character that is not alphanumeric
/// or one of `-_.` becomes `_`, and the result is cut to 80 characters, so a label such as `l1/2`
/// cannot put a directory separator in the file name. An empty label adds no suffix.
/// `grain_ms` is Python's `int(config.sample_length)`, the resolved grain length of the render.
pub fn labeled_output(dest_dir: &Path, grain_ms: i64, label: &str, stamp: &str) -> PathBuf {
    let safe: String = label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let base = if safe.is_empty() {
        format!("grain_cut{grain_ms}_{stamp}")
    } else {
        format!("grain_cut{grain_ms}_{safe}_{stamp}")
    };
    dest_dir.join(clamped_wav_name(&base))
}

/// Output path for a source: `DEST_DIR/<source stem>_rw.wav`.
pub fn output_path(dest_dir: &Path, source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    dest_dir.join(clamped_wav_name(&format!("{stem}_rw")))
}

/// `<stem>.wav` with the stem bounded to NAME_MAX as Python `_clamp_file_name` does (ext `.wav` = 4 bytes),
/// so a long source name cannot make the write fail with ENAMETOOLONG. Names under the limit are unchanged.
fn clamped_wav_name(stem: &str) -> String {
    format!("{}.wav", gk_names::clamp_file_name(stem, 4))
}

/// Where the render is written. An existing directory (as Python requires for DEST, main.py:199)
/// gets `<stem>_rw.wav` inside it, whatever its name. A path that does not exist and ends in `.wav`
/// is the output file itself. Any other path is a directory, as before.
pub fn resolve_output(dest: &Path, source: &Path) -> PathBuf {
    let is_wav = dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if is_wav && !dest.exists() {
        dest.to_path_buf()
    } else {
        output_path(dest, source)
    }
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Python `youtube/search.py` `DEFAULT_N`: how many results a free-text search asks yt-dlp for.
const SEARCH_N: usize = 12;

/// A YouTube search: the query and the number of hits, as ranked results (native HTTPS).
type SearchFn<'a> = dyn Fn(&str, usize) -> Result<Vec<gk_youtube::score::Ranked>, String> + 'a;
/// Downloads a URL into `<dest>/downloads/` and returns the file (`gk_youtube::download_native` in the CLI).
type DownloadFn<'a> = dyn Fn(&str, &Path) -> Result<PathBuf, String> + 'a;

/// Python `main.py` source handling. Free text is searched on YouTube (native HTTPS) and the results are printed
/// as Python does; a URL, or the search hit at `pick` (1-based, default 1), is downloaded into `<dest>/downloads/`
/// with no external program; a local path is returned unchanged. A failure whose text Python prints to stdout (no
/// results, pick out of range) returns an empty `Err` after printing it, so the caller only sets the exit status.
fn resolve_source(source: &Path, dest: &Path, pick: Option<usize>) -> Result<PathBuf, String> {
    resolve_source_with(
        &|q: &str, n: usize| gk_youtube::native::search(q, n),
        &|url: &str, dest: &Path| gk_youtube::download_native(url, dest),
        source,
        dest,
        pick,
    )
}

/// `resolve_source` with the search function injected (tests run a fake one).
fn resolve_source_with(
    search: &SearchFn<'_>,
    download: &DownloadFn<'_>,
    source: &Path,
    dest: &Path,
    pick: Option<usize>,
) -> Result<PathBuf, String> {
    let text = source.to_string_lossy();
    let text = text.trim();
    if gk_youtube::is_url(text) {
        println!("Downloading {text}…");
        return download(text, dest);
    }
    // An existing directory is never an audio file or search text: refuse it before the path and search rules.
    if Path::new(text).is_dir() {
        return Err(format!(
            "UNKNOWN: {text} is a directory, not an audio file; give a file, a YouTube URL or search words"
        ));
    }
    if gk_youtube::is_local_path(text) {
        return Ok(source.to_path_buf());
    }
    println!("Searching YouTube for “{text}”…");
    let results = search(text, SEARCH_N)?;
    if results.is_empty() {
        println!("No results for “{text}”.");
        return Err(String::new());
    }
    // Python: `pick = args.pick - 1 if args.pick and args.pick > 0 else 0`.
    let pick = match pick {
        Some(n) if n > 0 => n - 1,
        _ => 0,
    };
    if pick >= results.len() {
        println!(
            "--pick {} is out of range (only {} results).",
            pick + 1,
            results.len()
        );
        return Err(String::new());
    }
    for (i, r) in results.iter().enumerate() {
        let marker = if i == pick { "▶" } else { " " };
        println!("  {marker} {}. {}", i + 1, r.title);
        println!(
            "       {} · {}",
            r.channel,
            gk_query::format_duration(r.duration)
        );
    }
    let chosen = &results[pick];
    println!("Loading #{}: {}", pick + 1, chosen.title);
    download(&chosen.url, dest)
}

/// Enter on the TUI amc bar: the CLI's own amc parser decides whether the line is valid.
fn parse_amc_for_tui(line: &str) -> Result<String, String> {
    parse_amc_line(line).map(|_| format!("accepted {line}"))
}

/// Enter on a local file in the TUI source panel: the Set source chain (decode, beat track, floor, step),
/// and the summary the Python `SampleCutter` panel shows (`tui/widgets/source_panel.py::_finish`).
fn load_source_for_tui(path: &str) -> Result<(String, i64), String> {
    let cutter = gk_cutter::load::load_cutter(path)?;
    if cutter.beats.is_empty() {
        return Ok((gk_tui::app::NOT_LATCHED.to_string(), cutter.sample_length));
    }
    let summary = format!(
        "{} beats · default cut {} ms · ready to grind",
        cutter.beats.len(),
        cutter.step
    );
    Ok((summary, cutter.sample_length))
}

/// Run on the TUI's Run panel: the same `gk` binary, next to this one, renders the WAV.
fn render_for_tui(
    source: &str,
    tokens: &[String],
    dest_dir: &str,
    label: Option<&str>,
    wav_export: bool,
) -> Result<String, String> {
    // The TUI and the pult spawn this same program: one binary, the amc path with the render's arguments.
    let cli = std::env::current_exe().map_err(|e| e.to_string())?;
    // An empty label names the file `grain_cut<ms>_<stamp>.wav`, as Python's TUI does, so a Run keeps earlier renders.
    gk_cli::tui_render::render_with_cli(
        &cli,
        source,
        tokens,
        dest_dir,
        label.or(Some("")),
        wav_export,
    )
}

/// Run on the TUI's Run panel when the Script line is not blank: the same gk-lang evaluator as `gk -e`,
/// with the output named inside the session's output folder. Notes come back for the Run log.
fn script_for_tui(
    script: &str,
    source: &str,
    dest_dir: &str,
) -> Result<(String, Vec<String>), String> {
    gk_cli::lang::run_script_to_dir(script, source, dest_dir)
        .map(|o| (o.wav.display().to_string(), o.notes))
}

/// Python `pult.server.serve`: bind, print the banner (where the phone opens the pult), then serve until killed.
/// The token is `$GRAINNEUKELN_PULT_TOKEN` when set and non-empty, else a fresh random one for this launch.
fn run_pult(port: u16, bind: &str, out: &Path) -> ExitCode {
    let out = match std::path::absolute(out) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "pult: cannot resolve output directory {}: {e}",
                out.display()
            );
            return ExitCode::from(1);
        }
    };
    if let Err(e) = fs::create_dir_all(&out) {
        eprintln!(
            "pult: cannot create output directory {}: {e}",
            out.display()
        );
        return ExitCode::from(1);
    }
    let token = match std::env::var("GRAINNEUKELN_PULT_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
    {
        Some(t) => t,
        None => match gk_pult::random_token() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("pult: no OS randomness for the access token: {e}");
                return ExitCode::from(1);
            }
        },
    };
    let listener = match std::net::TcpListener::bind((bind, port)) {
        Ok(l) => l,
        Err(e) => {
            // The busy port is the common failure (a pult already up in another pane): one line that says so.
            eprintln!(
                "pult: cannot bind {bind}:{port} — {e}. Another pult may already be running; try --pult <other port>."
            );
            return ExitCode::from(1);
        }
    };
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let addrs = if bind == "0.0.0.0" || bind.is_empty() {
        gk_pult::lan_addresses()
    } else {
        vec![bind.to_string()]
    };
    for line in gk_pult::banner(&out.to_string_lossy(), bind, bound, &token, &addrs) {
        println!("{line}");
    }
    let session = gk_tui::session::default_session_path();
    let mut pult = gk_pult::Pult::new(&out, &session);
    pult.runner = Some(render_for_tui);
    // Python `serve()` catches KeyboardInterrupt, prints "[pult] stopped" and returns (exit 0). Here SIGINT sets a
    // flag (signal-hook's `iterator` is not built for Windows) and a watcher thread prints the same line and exits.
    let interrupted = Arc::new(AtomicBool::new(false));
    match signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&interrupted)) {
        Ok(_) => {
            std::thread::spawn(move || loop {
                if interrupted.load(Ordering::SeqCst) {
                    println!("\n[pult] stopped");
                    std::process::exit(0);
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            });
        }
        Err(e) => eprintln!("pult: Ctrl+C will not print the stop line: {e}"),
    }
    gk_pult::serve_listener(listener, pult, token);
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    // `gk cut SOURCE [DEST_DIR]`: the interactive cutter session, one program with the TUI and the amc CLI.
    let mut raw: Vec<String> = std::env::args().collect();
    // `gk --dump-grains PATH -e SCRIPT SOURCE OUT`: the script form takes its dump option anywhere after the
    // mode, so move a leading `--dump-grains PATH` pair behind OUT (lang::run reads it from any position).
    if raw.get(1).map(String::as_str) == Some("--dump-grains")
        && matches!(raw.get(3).map(String::as_str), Some("-e" | "run"))
    {
        let pair: Vec<String> = raw.drain(1..3).collect();
        raw.extend(pair);
    }
    // `gk --seed 7 -e SCRIPT SOURCE OUT`: the script form refuses --seed with its own sentence (README), so hand
    // the flag to lang::run instead of letting clap reject `-e` as an unknown flag of the amc grammar. Only the
    // seed-then-mode form is moved, so a source file named `run` keeps its amc meaning.
    let seed_then_mode = (raw.get(1).map(String::as_str) == Some("--seed")
        && matches!(raw.get(3).map(String::as_str), Some("-e" | "run")))
        || (raw.get(1).is_some_and(|w| w.starts_with("--seed="))
            && matches!(raw.get(2).map(String::as_str), Some("-e" | "run")));
    if seed_then_mode {
        if raw[1] == "--seed" {
            let pair: Vec<String> = raw.drain(1..3).collect();
            raw.extend(pair);
        } else {
            let word = raw.remove(1);
            raw.push(word);
        }
    }
    if raw.get(1).map(String::as_str) == Some("cut") {
        return gk_cli::cutter::run(&raw[2..]);
    }
    // `gk -e 'SCRIPT' SOURCE OUT` and `gk run FILE SOURCE OUT`: the gk script language (docs/language.md, L3).
    if matches!(raw.get(1).map(String::as_str), Some("-e" | "run")) {
        return gk_cli::lang::run(&raw[1], &raw[2..]);
    }
    // `gk SOURCE OUT -e 'SCRIPT'`: the script goes before the source and output. Clap would answer
    // "unexpected argument '-e'" and suggest `-- -e`, which lands in the amc grammar as an
    // unsupported command (novice PROGRAM #1912): say the real fix instead. Only `-e` is matched:
    // `run` is also a legal destination directory name.
    if raw.iter().any(|w| w == "-e") {
        eprintln!("the script goes before the source and output: gk -e 'SCRIPT' SOURCE OUT.wav");
        return ExitCode::from(2);
    }
    // `gk repl SOURCE OUTDIR`: one script per line over one source (the same evaluator).
    if raw.get(1).map(String::as_str) == Some("repl") {
        return gk_cli::lang::repl(&raw[2..]);
    }
    let mut cli = Cli::parse();
    if cli.effects_imported {
        gk_mix::pyrandom::mark_effects_imported();
    }
    // No arguments (a double-click on Windows, or `gk` typed alone) opens the TUI, where the source is picked.
    if std::env::args_os().len() == 1 {
        cli.tui = true;
    }
    if cli.tui {
        use std::io::IsTerminal;
        if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
            eprintln!("the TUI needs a terminal; run gk --tui in one, or use gk SRC DIR amc ...");
            return ExitCode::from(1);
        }
        // Python `main.py`: a named destination must exist, and the TUI gets it as an absolute path.
        let dest = cli.dest_dir.clone();
        if dest.as_deref().is_some_and(|d| !d.is_dir()) {
            println!("Destination path doesn't exist");
            return ExitCode::from(1);
        }
        let dest = dest.unwrap_or_else(|| PathBuf::from("output"));
        let launch = gk_tui::app::Launch {
            source: cli
                .source
                .as_ref()
                .map(|s| s.to_string_lossy().into_owned()),
            output_dir: std::path::absolute(&dest).unwrap_or(dest),
            seed: cli.seed.and_then(|s| i64::try_from(s).ok()),
            low_memory: cli.low_memory,
            uxn_rom: cli.uxn_ctrl.clone(),
            uxn_ticks: cli.uxn_ticks,
            uxn_feedback: cli.uxn_feedback,
        };
        let session = gk_tui::session::default_session_path();
        return match gk_tui::run(
            parse_amc_for_tui,
            load_source_for_tui,
            render_for_tui,
            script_for_tui,
            session,
            launch,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("TUI: {e}");
                ExitCode::from(1)
            }
        };
    }
    // Python `main.py --list-inputs`: backends, capture sources and holders, then exit (0 when a backend exists).
    if cli.list_inputs {
        let holders = gk_capture::who_holds_capture();
        let (lines, code) = gk_capture::list_inputs_report(
            gk_pult::record::which_on_path,
            gk_capture::run_stdout,
            &holders,
        );
        for line in lines {
            println!("{line}");
        }
        return ExitCode::from(code as u8);
    }
    // Python `main.py --pult`: a pult has no source (the phone chooses one), so a lone positional is the output
    // directory. Checked before the render positionals, which the pult does not need.
    if let Some(port) = cli.pult {
        let out = cli
            .dest_dir
            .as_deref()
            .or(cli.source.as_deref())
            .unwrap_or(Path::new("output"));
        return run_pult(port, cli.pult_bind.as_deref().unwrap_or("0.0.0.0"), out);
    }
    // Python `main.py --record [SECONDS]`: record a take from the mic (or --record-device / --record-backend), refuse a
    // silent or too-short take, and make the file the source. The take is kept, named in the refusal, as Python does.
    if let Some(secs) = cli.record {
        // The take is the source, so `gk --record 15 OUT amc ...` has no source word: clap fills the source slot
        // with OUT, the dest slot with `amc` and the commands after it. Shift them back into place. (An empty
        // string placeholder for the source is refused by clap, so it cannot stand in for it.)
        if let Some(dest) = cli.dest_dir.take() {
            cli.commands.insert(0, dest.to_string_lossy().into_owned());
        }
        cli.dest_dir = cli.source.take();
        let out = cli
            .dest_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("output"));
        let rec_dir = out.join("recordings");
        if let Err(e) = fs::create_dir_all(&rec_dir) {
            eprintln!("Record failed: {e}");
            return ExitCode::from(1);
        }
        let stamp = gk_pult::record::stamp(SystemTime::now());
        let path = rec_dir.join(format!("rec-{stamp}.wav"));
        println!("● Recording {secs}s… (ctrl-c to abort)");
        let (rate, channels) = (44100, 1);
        let plan = gk_capture::plan_take(
            cli.record_backend.as_deref(),
            cli.record_device.as_deref(),
            rate,
            channels,
            &path.to_string_lossy(),
            gk_pult::record::which_on_path,
            gk_capture::run_stdout,
        );
        let m = plan.and_then(|p| {
            gk_capture::record_take(
                p.rung.name,
                &p.argv,
                path.clone(),
                secs,
                rate,
                channels,
                // The CLI take runs its full length: nothing sets this flag.
                &std::sync::atomic::AtomicBool::new(false),
            )
        });
        let m = match m {
            Ok(m) => m,
            Err(e) => {
                eprintln!("Record failed: {}", e.0);
                return ExitCode::from(1);
            }
        };
        let holders = gk_capture::who_holds_capture();
        println!("{}", gk_capture::describe(&m, &holders));
        if m.silent || m.too_short {
            println!(
                "Refusing to grind it. Kept at {} — pass that path to use it anyway.",
                path.display()
            );
            return ExitCode::from(1);
        }
        println!("Source ← {}", path.display());
        cli.source = Some(path);
    }
    // A script file given without `run` (`gk SCRIPT.gk SOURCE OUT.wav`) is not an amc line: say how to run it.
    // With no command words, the next positional is OUT, not DEST_DIR, so name the full form (novice #2297).
    if cli
        .source
        .as_ref()
        .is_some_and(|p| p.extension().is_some_and(|e| e == "gk"))
    {
        let script = cli
            .source
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        // With no command words the positionals are SOURCE then OUT: never show a lone path where
        // `gk run` would read it as SOURCE, or the hint contradicts its own parenthetical (novice #2285).
        let (hint, note) = if cli.commands.is_empty() {
            match cli.dest_dir.as_ref() {
                Some(p) => (
                    format!("gk run {} {} OUT.wav", script, p.display()),
                    format!(
                        "(gk run FILE SOURCE OUT.wav: {} is SOURCE; OUT comes next)",
                        p.display()
                    ),
                ),
                None => (
                    format!("gk run {script} SOURCE OUT.wav"),
                    "(gk run FILE SOURCE OUT.wav)".to_string(),
                ),
            }
        } else {
            let mut hint = vec!["gk run".to_string(), script.clone()];
            hint.extend(cli.dest_dir.as_ref().map(|p| p.display().to_string()));
            hint.extend(cli.commands.iter().cloned());
            (hint.join(" "), "(gk run FILE SOURCE OUT.wav)".to_string())
        };
        eprintln!(
            "UNSUPPORTED: {script} is a gk script, not an amc command; did you mean '{hint}'?"
        );
        eprintln!("{note}");
        return ExitCode::from(2);
    }
    // The positionals are optional at the clap level so that `--tui` alone parses; the amc run needs them here.
    // `--uxn-ctrl` bypasses the positional commands (Python main.py), so they are only required without it.
    if cli.source.is_none()
        || cli.dest_dir.is_none()
        || (cli.commands.is_empty() && cli.uxn_ctrl.is_none())
    {
        if cli.source.as_ref().is_some_and(|p| p.as_os_str() == "run") && cli.commands.is_empty() {
            eprintln!(
                "gk run is not available yet: the gk language is not implemented in this build; use gk SRC OUT amc ... (see docs/language.md)"
            );
            return ExitCode::from(2);
        }
        if let (Some(dest), true) = (cli.dest_dir.as_ref(), cli.commands.is_empty()) {
            if cli.uxn_ctrl.is_none() {
                let src = cli
                    .source
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "<SOURCE>".to_string());
                if dest.is_file()
                    || dest.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("wav") || e.eq_ignore_ascii_case("mp3")
                    })
                {
                    eprintln!(
                        "DEST_DIR must be a directory, not a file: {}. A plain render needs a command: try 'gk {src} <out-dir>/ amc' (default automix into <out-dir>), or a script: 'gk -e 'grid 2 | pick random' {src} {}'",
                        dest.display(),
                        dest.display()
                    );
                } else {
                    eprintln!(
                        "no commands after DEST_DIR {}: a plain render needs one. Try 'gk {src} {}/ amc' (default automix), or a script: 'gk -e 'grid 2 | pick random' {src} out.wav'",
                        dest.display(),
                        dest.display()
                    );
                }
                return ExitCode::from(2);
            }
        }
        eprintln!("usage: gk <SOURCE> <DEST_DIR> <COMMANDS>... (or --tui)");
        return ExitCode::from(2);
    }
    if let Some(flag) = unported_flag(&cli) {
        eprintln!("UNSUPPORTED: {flag} is not ported yet (docs/parity-matrix.md)");
        return ExitCode::from(2);
    }
    if cli.uxn_ctrl.is_some() {
        return run_uxn_open_loop(&mut cli);
    }
    // `amc pat list` prints the named-pattern table and stops, as Python's config_automix does before any
    // source is read (parity-matrix.md, pattern grammar row).
    let words: Vec<&str> = cli
        .commands
        .iter()
        .flat_map(|c| c.split_whitespace())
        .collect();
    if let Some(at) = words.iter().position(|w| *w == "pat") {
        if words.get(at + 1) == Some(&"list") {
            match gk_mix::pattern::pattern_list() {
                Ok(rows) => {
                    // A closed reader (`| head -1`) is a normal end for a listing, not a panic.
                    use std::io::Write;
                    let mut out = std::io::stdout().lock();
                    for row in rows {
                        if let Err(e) = writeln!(out, "{row}") {
                            if e.kind() == std::io::ErrorKind::BrokenPipe {
                                return ExitCode::SUCCESS;
                            }
                            eprintln!("pat list: {e}");
                            return ExitCode::from(2);
                        }
                    }
                    return ExitCode::SUCCESS;
                }
                Err(msg) => {
                    eprintln!("UNSUPPORTED: {msg}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    // A bracketed amc line expands to one plain amc line per combination (series.rs). Every
    // combination is checked before the source is decoded, so a bad token fails as it did before.
    let combos = match series::expand_command_line(&cli.command_line()) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("UNSUPPORTED: {msg}");
            return ExitCode::from(2);
        }
    };
    let mut requests = Vec::with_capacity(combos.len());
    for combo in combos {
        let label = cli.series_label.clone().or(combo.label);
        match check_m1_scope_line(&combo.line, cli.seed) {
            Ok(r) => requests.push((label, r)),
            Err(msg) => {
                eprintln!("UNSUPPORTED: {msg}");
                return ExitCode::from(2);
            }
        }
    }
    let is_series = requests.len() > 1 || requests.iter().any(|(label, _)| label.is_some());
    if is_series && cli.dump_grains.is_some() {
        eprintln!("UNSUPPORTED: --dump-grains with a series amc line (docs/parity-matrix.md)");
        return ExitCode::from(2);
    }
    if is_series
        && cli
            .dest_dir()
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
    {
        eprintln!("UNSUPPORTED: a series amc line needs a directory destination, not a .wav file");
        return ExitCode::from(2);
    }
    match resolve_source(cli.source(), cli.dest_dir(), cli.pick) {
        Ok(path) => cli.source = Some(path),
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            return ExitCode::from(1);
        }
    }
    let source = match gk_audio::read_source(cli.source()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!(
                "UNKNOWN: cannot decode {}: {}",
                cli.source().display(),
                e.plain()
            );
            return ExitCode::from(3);
        }
    };
    for (label, request) in &requests {
        let code = render_request(&cli, &source, request, label.as_deref());
        if code != ExitCode::SUCCESS {
            return code;
        }
    }
    ExitCode::SUCCESS
}

/// The `src2` clip of an `m q` request, as int16 per channel at the primary's rate and channel count (the same conversion as `m rw`).
/// `None` when no `src2` is named. A named `src2` needs a `2:` band, and a `2:` band with no `src2` reads the
/// primary (Python `slice_source` falls back when no second source is loaded).
fn load_mq_src2(
    request: &AmcRequest,
    source: &Audio,
    band_source2: &[bool],
) -> Result<Option<Vec<Vec<i16>>>, ExitCode> {
    let refuse = |msg: &str| {
        eprintln!("UNSUPPORTED: {msg} (docs/parity-matrix.md)");
        ExitCode::from(2)
    };
    let Some(path) = request.src2.as_deref() else {
        return Ok(None);
    };
    if !band_source2.iter().any(|&b| b) {
        return Err(refuse(
            "amc src2 needs a c band list naming the 2: channels",
        ));
    }
    let a = match gk_audio::read_source(path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("UNKNOWN: cannot decode {}: {}", path.display(), e.plain());
            return Err(ExitCode::from(3));
        }
    };
    // A mono second source on a stereo primary is widened the way Python does it: `slice_source` returns the mono
    // segment, `_create_grain` overlays it on the stereo grain, and pydub `_sync` converts it with `audioop.tostereo`
    // (the same samples in both channels). Any other channel mismatch stays refused.
    if a.sample_rate != source.sample_rate || (a.channels != source.channels && a.channels != 1) {
        return Err(refuse(
            "amc src2 must match the primary's channels (or be mono) and sample rate so far",
        ));
    }
    // Per channel, as Python `slice_source` reads each channel of the second AudioSegment.
    let src_ch = usize::from(a.channels.max(1));
    let ch = usize::from(source.channels.max(1));
    Ok(Some(
        (0..ch)
            .map(|c| {
                let read = if src_ch == 1 { 0 } else { c };
                a.samples
                    .iter()
                    .skip(read)
                    .step_by(src_ch)
                    .map(|v| (v * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16)
                    .collect()
            })
            .collect(),
    ))
}

/// Render one checked amc request from the already-decoded source and write it.
/// `rw` with a `c` band list and/or `src2` (Python `default_mixer` with several channels): each grain draws a
/// start per channel, cuts it from the primary or from `src2`, bands it and overlays. Only mono `rw`, with
/// no speed, snap or reverse, is ported.
fn render_channels_request(
    cli: &Cli,
    source: &Audio,
    request: &AmcRequest,
    label: Option<&str>,
) -> ExitCode {
    let refuse = |msg: &str| {
        eprintln!("UNSUPPORTED: {msg} (docs/parity-matrix.md)");
        ExitCode::from(2)
    };
    if request.lib || request.quantized {
        return refuse("amc c band lists and src2 are only ported with m rw and m poly");
    }
    if request.poly {
        return render_poly_channels_request(cli, source, request, label);
    }
    if request.speed.is_some() || request.grain_speed.is_some() || request.snap {
        return refuse("amc c band lists and src2 with s, ss or snap are not ported yet");
    }
    if request.reverse_prob.unwrap_or(0.0) > 0.0 {
        return refuse("amc c band lists and src2 with rv are not ported yet");
    }
    let Some(channels) = request.channels.as_ref() else {
        return refuse("amc src2 needs a c band list naming the 2: channels");
    };
    if source.channels != 1 {
        return refuse("amc c band lists and src2 render mono sources only so far");
    }
    let rate = source.sample_rate;
    let seed = request.seed.unwrap_or_else(clock_seed);
    let sample_length_ms = match request_length_ms(request, source).and_then(whole_ms) {
        Ok(v) => v,
        Err(msg) => return refuse(&msg),
    };
    let env_pct = request.env_pct.unwrap_or(8.0);
    let divider = request.window_divider.unwrap_or(M1_WINDOW_DIVIDER);
    let src2_audio = match request.src2.as_deref() {
        None => None,
        Some(path) => match gk_audio::read_source(path) {
            Ok(a) => Some(a),
            Err(e) => {
                eprintln!("UNKNOWN: cannot decode {}: {}", path.display(), e.plain());
                return ExitCode::from(3);
            }
        },
    };
    if let Some(a) = &src2_audio {
        if a.channels != 1 || a.sample_rate != rate {
            return refuse("amc src2 must be mono at the primary's sample rate so far");
        }
    }
    let to_i16 = |a: &Audio| -> Vec<i16> {
        a.samples
            .iter()
            .map(|v| (v * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16)
            .collect()
    };
    let primary = to_i16(source);
    let src2 = src2_audio.as_ref().map(to_i16);
    let (_, _, grid) = m1_grid(source);
    let rows = gk_grains::plan_rw_channels(
        &grid,
        divider,
        sample_length_ms,
        seed,
        target_ms_for(request, source),
        channels.len(),
    );
    let slots = gk_mix::channels::layer_slots(channels, &rows);
    let out = match gk_mix::channels::play_layers(
        &primary,
        src2.as_deref(),
        rate,
        &slots,
        sample_length_ms,
        env_pct,
        None,
    ) {
        Ok(v) => v,
        Err(msg) => {
            eprintln!("band filter: {msg}");
            return ExitCode::from(2);
        }
    };
    let rendered = Audio {
        samples: out.iter().map(|&v| f32::from(v) / 32768.0).collect(),
        channels: 1,
        sample_rate: rate,
    };
    write_output(
        cli,
        rendered,
        Vec::new(),
        seed,
        label.map(|l| (l, sample_length_ms as i64)),
    )
}

/// `m poly` with a `c` band list on a mono source (Python `PolyphonicAutoMixer` with `channels_config`): each grain
/// keeps the stream's one start and reverse decision, every channel is band-filtered and overlaid, then the
/// envelope. `src2` and `ss`/`snap`/`rv` are refused here as in `render_channels_request`.
fn render_poly_channels_request(
    cli: &Cli,
    source: &Audio,
    request: &AmcRequest,
    label: Option<&str>,
) -> ExitCode {
    let Some(channels) = request.channels.as_ref() else {
        return ExitCode::from(2);
    };
    if request.src2.is_some() {
        eprintln!("UNSUPPORTED: amc m poly with src2 is not ported yet (docs/parity-matrix.md)");
        return ExitCode::from(2);
    }
    if channels.iter().any(|c| c.source2) {
        eprintln!(
            "UNSUPPORTED: amc m poly with a 2: band is not ported yet (docs/parity-matrix.md)"
        );
        return ExitCode::from(2);
    }
    let seed = request.seed.unwrap_or_else(clock_seed);
    let env_pct = request.env_pct.unwrap_or(8.0);
    let reverse_prob = request.reverse_prob.unwrap_or(0.0);
    let default = gk_mix::poly_plan::default_streams();
    let streams = request.streams.as_deref().unwrap_or(&default);
    let bands: Vec<Option<(f64, f64)>> = channels.iter().map(|c| c.band).collect();
    // Python's poly mixer ignores `snap`; `s` stretches the finished mix, as in every mode.
    let (rendered, edits) = match render_poly(
        source,
        seed,
        streams,
        env_pct,
        reverse_prob,
        &bands,
        request.grain_speed.unwrap_or(1.0),
    )
    .and_then(|(mix, edits)| apply_whole_track_speed(mix, request.speed).map(|a| (a, edits)))
    {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let length_ms = request_length_ms(request, source)
        .and_then(whole_ms)
        .unwrap_or(0);
    write_output(
        cli,
        rendered,
        edits,
        seed,
        label.map(|l| (l, length_ms as i64)),
    )
}

/// `--uxn-ctrl` (Python main.py's uxn branch and `run_uxn_sequence`; `--uxn-feedback` sets `closed_loop`, which
/// measures each tick's feedback byte from the source). The ROM gives one `l <ms> w <n>` line per tick, rendered as
/// `amc <line>` with no `--seed` injection, as Python does. The `[uxn tick i]` lines print after the renders.
fn run_uxn_open_loop(cli: &mut Cli) -> ExitCode {
    let rom: Vec<u8> = match cli.uxn_ctrl.as_deref() {
        Some("__default__") | None => gk_uxn::DEFAULT_ROM.to_vec(),
        Some(path) => match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("UNKNOWN: cannot read Uxn ROM {path}: {e}");
                return ExitCode::from(3);
            }
        },
    };
    // Python `args.uxn_ticks or 8`: an absent or zero count means 8. A negative count, a stride
    // below 1 or a negative start is refused with a note, not clamped to a silent empty run
    // (novice PROGRAM #1325).
    let count = match cli.uxn_ticks {
        Some(t) if t != 0 => t,
        _ => 8,
    };
    let stride = cli.uxn_stride.unwrap_or(1);
    let start = cli.uxn_start.unwrap_or(0);
    if count < 0 {
        eprintln!("refused: --uxn-ticks must be 0 or more (0 means 8), got {count}");
        return ExitCode::from(1);
    }
    if stride < 1 {
        eprintln!("refused: --uxn-stride must be 1 or more, got {stride}");
        return ExitCode::from(1);
    }
    if start < 0 {
        eprintln!("refused: --uxn-start must be 0 or more, got {start}");
        return ExitCode::from(1);
    }
    let ticks = gk_uxn::tick_numbers(count, stride, start);
    match resolve_source(cli.source(), cli.dest_dir(), cli.pick) {
        Ok(path) => cli.source = Some(path),
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            return ExitCode::from(1);
        }
    }
    let source = match gk_audio::read_source(cli.source()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!(
                "UNKNOWN: cannot decode {}: {}",
                cli.source().display(),
                e.plain()
            );
            return ExitCode::from(3);
        }
    };
    // Open loop feeds 0 for every tick; closed loop measures the byte from the source (Python `run_uxn_sequence`).
    let feedback = if cli.uxn_feedback {
        uxn_feedback::feedback_bytes(&source, &ticks)
    } else {
        vec![0; ticks.len()]
    };
    let lines = match gk_uxn::param_lines_with_feedback(&rom, &ticks, &feedback) {
        Ok(lines) => lines,
        Err(e) => {
            eprintln!("UNKNOWN: Uxn ROM failed: {e:?}");
            return ExitCode::from(3);
        }
    };
    for (i, line) in lines.iter().enumerate() {
        let request = match check_m1_scope_line(&format!("amc {line}"), cli.seed) {
            Ok(r) => r,
            Err(msg) => {
                eprintln!("UNSUPPORTED: {msg}");
                return ExitCode::from(2);
            }
        };
        // Each tick gets its own file name; the fixed `<stem>_rw.wav` would keep only the last tick.
        let code = render_request(cli, &source, &request, Some(&format!("tick{i}")));
        if code != ExitCode::SUCCESS {
            return code;
        }
    }
    for (i, line) in lines.iter().enumerate() {
        println!("[uxn tick {i}] {line}");
    }
    ExitCode::SUCCESS
}

fn render_request(
    cli: &Cli,
    source: &Audio,
    request: &AmcRequest,
    label: Option<&str>,
) -> ExitCode {
    let seed = request.seed.unwrap_or_else(clock_seed);
    // A series combination's name carries the grain length Python's config holds (int(sample_length)).
    let series = match label {
        None => None,
        Some(label) => match request_length_ms(request, source) {
            Ok(ms) => Some((label, ms as i64)),
            Err(msg) => {
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        },
    };
    // Python's quantized and polyrhythm mixers envelope every grain by `env` (default 8) and may reverse by
    // `rv` (default 0): both are ported for `m q` and `m poly` (mono sources).
    let env_pct = request.env_pct.unwrap_or(8.0);
    let reverse_prob = request.reverse_prob.unwrap_or(0.0);
    // Python's `w` sets `window_divider`, which only the `m rw` mixer reads (automixer/config.py); `m q`,
    // `m poly` and `m lib` accept it and ignore it, so it is accepted with one note line, as `sw` is for `m rw`.
    if request.window_divider.is_some() && (request.lib || request.poly || request.quantized) {
        eprintln!("note: w has no effect with m q, m poly or m lib (as in the Python)");
    }
    // Python's default mixer (`m rw`) accepts `sw` and never reads it: accepted, no effect, one note line.
    if request.swing.is_some() && !request.quantized && !request.lib && !request.poly {
        eprintln!("note: sw has no effect with m rw (as in the Python)");
    }
    // `m q` takes its own `2:` bands (below); every other mode with src2 goes to the band-list renderer.
    if (request.src2.is_some() && !request.quantized)
        || (request.channels.is_some() && !request.quantized && !request.lib)
    {
        return render_channels_request(cli, source, request, label);
    }
    if request.lib {
        // `c` on `m lib` (Python `_render_grain`): every channel reads the same grain position, is band-passed and
        // overlaid, then enveloped. `2:` (src2) is refused.
        let bands: Vec<Option<(f64, f64)>> = match request.channels.as_ref() {
            Some(channels) => {
                if channels.iter().any(|c| c.source2) {
                    eprintln!(
                        "UNSUPPORTED: amc m lib with a 2: band is not ported yet (docs/parity-matrix.md)"
                    );
                    return ExitCode::from(2);
                }
                channels.iter().map(|c| c.band).collect()
            }
            None => vec![request.band],
        };
        let grain_len = match request_length_ms(request, source).and_then(whole_ms) {
            Ok(v) => v,
            Err(msg) => {
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };
        let k = request.lib_clusters.unwrap_or(6) as usize;
        let contrast = request.lib_contrast.unwrap_or(false);
        let env_pct = request.env_pct.unwrap_or(8.0);
        // Python's library mixer ignores `snap`; `s` stretches the finished mix, as in every mode.
        let reverse_prob = request.reverse_prob.unwrap_or(0.0);
        // The wrapper draws the reversals once and logs them; `s` stretches the finished mix, as in every mode.
        let (rendered, edits) = match render_lib(
            source,
            seed,
            k,
            contrast,
            grain_len,
            env_pct,
            &bands,
            request.grain_speed.unwrap_or(1.0),
            reverse_prob,
        )
        .and_then(|(mix, edits)| apply_whole_track_speed(mix, request.speed).map(|a| (a, edits)))
        {
            Ok(a) => a,
            Err(msg) => {
                record_render_failure(
                    &gk_tui::crash_log::default_crash_log_path(),
                    request,
                    seed,
                    cli.source(),
                    source,
                    &msg,
                );
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };
        return write_output(cli, rendered, edits, seed, series);
    }
    if request.poly {
        let default = gk_mix::poly_plan::default_streams();
        let streams = request.streams.as_deref().unwrap_or(&default);
        let bands = [request.band];
        let (rendered, edits) = match render_poly(
            source,
            seed,
            streams,
            env_pct,
            reverse_prob,
            &bands,
            request.grain_speed.unwrap_or(1.0),
        )
        .and_then(|(mix, edits)| apply_whole_track_speed(mix, request.speed).map(|a| (a, edits)))
        {
            Ok(a) => a,
            Err(msg) => {
                record_render_failure(
                    &gk_tui::crash_log::default_crash_log_path(),
                    request,
                    seed,
                    cli.source(),
                    source,
                    &msg,
                );
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };
        return write_output(cli, rendered, edits, seed, series);
    }
    if request.quantized {
        // Whole-track `s` is applied to the finished mix below (Python `AutoMixerRunner.run`, for every mode).
        // Per-grain `ss` is applied inside the quantized render (Python `quantized_mixer` stretches each grain);
        // the golden is `mq_ss2_env{0,8}` (`mod mq_ss_golden` below), GREEN by porter 2026-12-07.
        // Per-grain `snap` (Python `_create_grain`: cut onset to next onset, clamped, snapped to the slot) is
        // rendered inside `render_q_pattern`/`render_q`; a stereo source with snap is refused there.
        // A `c` band list on `m q` (Python `quantized_mixer` `_create_grain`) overlays every channel into one grain,
        // then tempo-changes that grain (`ss`), then envelopes it. `2:` (src2) is refused.
        let bands: Vec<Option<(f64, f64)>> = match request.channels.as_ref() {
            Some(channels) => channels.iter().map(|c| c.band).collect(),
            None => vec![request.band],
        };
        // `2:` bands cut from `src2` (Python `slice_source`, `source2=True`), mono sources only so far.
        let band_source2: Vec<bool> = request
            .channels
            .as_ref()
            .map_or_else(Vec::new, |cs| cs.iter().map(|c| c.source2).collect());
        let src2_pcm = match load_mq_src2(request, source, &band_source2) {
            Ok(v) => v,
            Err(code) => return code,
        };
        let src2 = src2_pcm.as_deref().map(|a| (a, band_source2.as_slice()));
        let fill = request.fill.unwrap_or(true);
        let swing = request.swing.unwrap_or(0.0);
        // `rot` without `pat` rotates the current E(k,n) through the named-pattern path, as Python does
        // (`resolve_pattern(euclidean(ek, en), ...)`): the E(k,n) hits become an x/. glyph spec.
        let euclid_glyphs: Option<String> = if request.pattern.is_none() && request.rotation != 0 {
            let k = request.euclid_k.unwrap_or(3);
            let n = request.euclid_n.unwrap_or(8);
            Some(
                gk_mix::q_plan::euclid_pattern(k, n)
                    .iter()
                    .map(|&p| if p != 0 { 'x' } else { '.' })
                    .collect(),
            )
        } else {
            None
        };
        let rendered = if let Some(spec) = request.pattern.as_deref().or(euclid_glyphs.as_deref()) {
            let (pattern, cycle_beats, accents) = match gk_mix::pattern::resolve_pattern(
                spec,
                request.cycle_beats,
                request.rotation,
                request.accents.as_deref(),
            ) {
                Ok(r) => r,
                Err(msg) => {
                    eprintln!("{msg}");
                    return ExitCode::from(2);
                }
            };
            render_q_pattern(
                source,
                seed,
                &pattern,
                cycle_beats,
                fill,
                request.fill_gain_db.unwrap_or(-6.0),
                swing,
                env_pct,
                reverse_prob,
                &bands,
                request.grain_speed.unwrap_or(1.0),
                accents.as_deref(),
                request.snap,
                src2,
            )
        } else {
            let k = request.euclid_k.unwrap_or(3);
            let n = request.euclid_n.unwrap_or(8);
            render_q(
                source,
                seed,
                k,
                n,
                request.cycle_beats.unwrap_or(1.0),
                fill,
                request.fill_gain_db.unwrap_or(-6.0),
                swing,
                env_pct,
                reverse_prob,
                &bands,
                request.grain_speed.unwrap_or(1.0),
                request.accents.as_deref(),
                request.snap,
                src2,
            )
        };
        let (rendered, edits) = match rendered {
            Ok(a) => a,
            Err(msg) => {
                record_render_failure(
                    &gk_tui::crash_log::default_crash_log_path(),
                    request,
                    seed,
                    cli.source(),
                    source,
                    &msg,
                );
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };
        let rendered = match apply_whole_track_speed(rendered, request.speed) {
            Ok(a) => a,
            Err(msg) => {
                eprintln!("{msg}");
                return ExitCode::from(3);
            }
        };
        return write_output(cli, rendered, edits, seed, series);
    }
    let sample_length_ms = match request_length_ms(request, source) {
        Ok(v) => v,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let grain_speed = request.grain_speed.unwrap_or(1.0);
    // Python AutoMixerConfig default is env_pct=8.0; an unset env means 8.
    let env_pct = request.env_pct.unwrap_or(8.0);
    let reverse_prob = request.reverse_prob.unwrap_or(0.0);
    let (mix, trace) = render_m1_traced(
        source,
        seed,
        sample_length_ms,
        grain_speed,
        request.band,
        request.snap,
        env_pct,
        reverse_prob,
        request.window_divider.unwrap_or(M1_WINDOW_DIVIDER),
        target_ms_for(request, source),
    );
    let rendered = match apply_whole_track_speed(mix, request.speed) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(3);
        }
    };
    if let Some(path) = &cli.dump_grains {
        if let Err(e) = fs::write(path, grain_log(&trace.plan)) {
            eprintln!("UNKNOWN: cannot write grain log {}: {e}", path.display());
            return ExitCode::from(3);
        }
    }
    println!(
        "beats {} tempo_bpm {:.2} grains {} grid_segments {}",
        trace.beats_ms.len(),
        trace.tempo_bpm,
        trace.plan.grains.len(),
        trace.grid_ms.len().saturating_sub(1)
    );
    write_output(cli, rendered, Vec::new(), seed, series)
}

/// Python `engine._record_crash` on the CLI render path: a render that fails appends one record to the crash log
/// (`gk_tui::crash_log`, the file Ctrl+T shows). Best-effort like Python: a write error is ignored so it never
/// masks the render's own message. `UNSUPPORTED:` refusals are port gaps, not grind failures, and are not recorded.
/// Named divergences: the stamp is UTC (Python writes local time); the traceback is the Rust error text (no Python
/// frames); the exception type is `RenderError`; the beat count is 0 on this path (not counted here); `pr`
/// streams are not written into the recipe.
fn record_render_failure(
    log: &Path,
    request: &AmcRequest,
    seed: u64,
    source_path: &Path,
    source: &Audio,
    msg: &str,
) {
    if msg.starts_with("UNSUPPORTED:") {
        return;
    }
    let recipe = gk_tui::recipe::config_to_recipe(&recipe_config(request, seed, source));
    // gk_pult's stamp is `YYYYMMDD-HHMMSS` in UTC; the crash record wants `YYYY-MM-DDTHH:MM:SS`.
    let raw = gk_pult::record::stamp(SystemTime::now());
    let stamp = format!(
        "{}-{}-{}T{}:{}:{}",
        &raw[0..4],
        &raw[4..6],
        &raw[6..8],
        &raw[9..11],
        &raw[11..13],
        &raw[13..15]
    );
    let source_text = source_path.display().to_string();
    // Python's `traceback.format_exc()` opens with this header line before the exception line (golden: crash_record_golden.json).
    let traceback = format!("Traceback (most recent call last):\nRenderError: {msg}\n");
    let record = gk_tui::crash_log::CrashRecord {
        stamp: &stamp,
        recipe: &recipe,
        source: Some(&source_text),
        audio_samples: source.samples.len(),
        beats: 0,
        exception_type: "RenderError",
        exception_msg: msg,
        traceback: &traceback,
    };
    let _ = gk_tui::crash_log::append_record(log, &record);
}

/// The recipe fields the amc request sets, in the shape `gk_tui::recipe::config_to_recipe` reads (the CLI and
/// the TUI share the recipe formatter). Fields the request does not carry keep the recipe's defaults.
fn recipe_config(request: &AmcRequest, seed: u64, source: &Audio) -> gk_tui::recipe::RecipeConfig {
    let mut cfg = gk_tui::recipe::RecipeConfig {
        mode: if request.lib {
            "lib"
        } else if request.poly {
            "poly"
        } else if request.quantized {
            "q"
        } else {
            "rw"
        }
        .into(),
        ..Default::default()
    };
    cfg.sample_length = request_length_ms(request, source).unwrap_or(250.0);
    cfg.window_divider = request
        .window_divider
        .map_or(M1_WINDOW_DIVIDER as i64, |w| w as i64);
    cfg.sample_speed = request.grain_speed.unwrap_or(1.0);
    cfg.speed = request.speed.unwrap_or(1.0);
    if let Some((low, high)) = request.band {
        cfg.channels = vec![gk_tui::recipe::Channel {
            low_pass: low as i64,
            high_pass: high as i64,
            bypass: false,
        }];
    }
    cfg.fill = request.fill.unwrap_or(true);
    cfg.euclid_k = request.euclid_k.unwrap_or(3);
    cfg.euclid_n = request.euclid_n.unwrap_or(8);
    if let Some(label) = &request.pattern {
        // The resolved hit list is not kept on the error path; the label is what the recipe writes.
        cfg.pattern = Some(Vec::new());
        cfg.pattern_label = Some(label.clone());
    }
    cfg.cycle_beats = request.cycle_beats.or(cfg.cycle_beats);
    if request.accents.is_some() {
        // The recipe only reads whether an accent map is set (`acc`), so one placeholder value stands in.
        cfg.accents = vec![1.0];
    }
    cfg.lib_policy = if request.lib_contrast == Some(true) {
        "contrast"
    } else {
        "similarity"
    }
    .into();
    cfg.lib_clusters = request.lib_clusters.unwrap_or(6);
    cfg.snap = request.snap;
    cfg.swing = request.swing.unwrap_or(0.0);
    cfg.seed = Some(seed as i64);
    cfg
}

/// Write the rendered audio as 16-bit WAV to the destination and report it, as the M1 path does.
/// `series` is the label of one series combination and the grain length its name carries.
fn write_output(
    cli: &Cli,
    rendered: Audio,
    edits: Vec<gk_grains::Edit>,
    seed: u64,
    series: Option<(&str, i64)>,
) -> ExitCode {
    if let Some(path) = &cli.dump_grains {
        // The rw path has already written its grain log (`grain_log`) and has no edits, so an empty edit log
        // must not overwrite it. With no edits and no file yet (a grid render with no grains), write an empty
        // file so the path named by --dump-grains exists, as the rw path's does.
        let mut log = edits;
        log.sort_by_key(|e| e.place_ms);
        if !log.is_empty() || !path.exists() {
            let text: String = log
                .iter()
                .map(|e| format!("{} {} {}\n", e.place_ms, e.source_ms, u8::from(e.reversed)))
                .collect();
            if let Err(e) = fs::write(path, text) {
                eprintln!("UNKNOWN: cannot write grain log {}: {e}", path.display());
                return ExitCode::from(3);
            }
        }
    }
    let out = match series {
        None => resolve_output(cli.dest_dir(), cli.source()),
        Some((label, grain_ms)) => {
            let stamp = gk_pult::record::stamp(SystemTime::now());
            labeled_output(cli.dest_dir(), grain_ms, label, &stamp)
        }
    };
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty());
    // Python `_save_mix` (the CLI's `amc` export) and `tui/engine.py` `run` both level the mix with
    // `normalize_loudness` before the WAV or MP3 is written; the raw mixer output is not what the operator gets.
    // The mixer's output is int16 in Python, so quantise (floor, as `encode_wav_i16` does) before the gain.
    // The mix is levelled in place: it is owned here, and a copy of a 20-minute stereo f32 mix doubled the
    // peak RSS of the post-WAV step (2026-12-09 gnawa stall under gk-wake's 1.5 GiB memory.high).
    let (frames, sample_rate) = (rendered.frames(), rendered.sample_rate);
    let mut leveled = rendered;
    for s in leveled.samples.iter_mut() {
        *s = (s.clamp(-1.0, 1.0) * 32768.0).floor() / 32768.0;
    }
    gk_audio::loudness::normalize_loudness(&mut leveled.samples);
    let wav_out = !cli.mp3_only;
    // Every amc render also gets its MP3 except Uxn tick files (row 109), which keep WAV only.
    let mp3_out = cli.mp3_only || cli.series_label.is_some() || cli.uxn_ctrl.is_none();
    // The output's directory is created when missing. If that fails, say which directory could not
    // be made: "permission denied" on the output file itself points at the wrong thing (2026-12-09 #1004).
    if let Some(dir) = parent {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!(
                "UNKNOWN: cannot write {}: the directory {} could not be created: {}",
                out.display(),
                dir.display(),
                gk_audio::plain_io(&e)
            );
            return ExitCode::from(3);
        }
    }
    let created = if wav_out {
        File::create(&out).map(Some)
    } else {
        Ok(None)
    };
    let result = created
        .map_err(gk_audio::AudioError::Io)
        .and_then(|f| match f {
            Some(f) => gk_audio::encode_wav_i16(BufWriter::new(f), &leveled),
            None => Ok(()),
        })
        .and_then(|()| {
            // Python `_save_mix` (every `amc` run, plain or `w` combination) and `tui/engine.py` `run` (series) write
            // an mp3 next to the WAV with the same stem (320k, `mp3_export_kwargs`). Uxn tick files keep WAV only
            // (the mp3 for them is row 109, owner decision pending).
            if !mp3_out {
                return Ok(());
            }
            let mp3 = gk_audio::encode_mp3(&leveled)?;
            fs::write(out.with_extension("mp3"), mp3).map_err(gk_audio::AudioError::Io)
        });
    match result {
        Ok(()) => {
            if wav_out {
                println!(
                    "wrote {} ({} frames at {} Hz, seed {seed})",
                    out.display(),
                    frames,
                    sample_rate
                );
            } else {
                // MP3 only: the line names the MP3, so the caller reads the path it can open.
                println!(
                    "wrote {} ({} frames at {} Hz, seed {seed})",
                    out.with_extension("mp3").display(),
                    frames,
                    sample_rate
                );
            }
            if mp3_out && wav_out {
                println!("wrote {}", out.with_extension("mp3").display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("UNKNOWN: cannot write {}: {}", out.display(), e.plain());
            ExitCode::from(3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_wrapper_argv_from_the_python_golden_parses_in_the_rust_cli() {
        // Parity row 185 (run.sh, run_tui.sh, run_with_params.sh). The Python argv is oracle's golden
        // tests/reference/run_wrappers_golden.tsv. Each `python main.py ...` line must parse as the same words
        // given to gk, except --gui, which the owner dropped (parity-matrix.md, 2026-12-06).
        let tsv = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/run_wrappers_golden.tsv"
        ))
        .unwrap();
        let mut checked = 0;
        for line in tsv.lines().skip(1) {
            let cols: Vec<&str> = line.split('\t').collect();
            let (tool, argv) = (cols[2], cols[3]);
            if tool != "python" && tool != "python3" {
                continue;
            }
            let words: Vec<&str> = argv.split_whitespace().collect();
            assert_eq!(words[0], "main.py", "{argv}");
            let rest = &words[1..];
            let parsed = Cli::try_parse_from(std::iter::once("gk").chain(rest.iter().copied()));
            match rest {
                ["--gui"] => assert!(parsed.is_err(), "--gui is dropped and must not parse"),
                ["--tui"] => {
                    let cli = parsed.unwrap();
                    assert!(cli.tui);
                    assert_eq!(unported_flag(&cli), None);
                }
                ["assets/test_audio.wav", "output/"] => {
                    let cli = parsed.unwrap();
                    assert_eq!(cli.source(), Path::new("assets/test_audio.wav"));
                    assert_eq!(cli.dest_dir(), Path::new("output/"));
                    assert_eq!(cli.command_line(), "");
                }
                [url, "output", "amc", rest_cmd @ ..] => {
                    let cli = parsed.unwrap();
                    assert_eq!(cli.source(), Path::new(url));
                    assert_eq!(cli.dest_dir(), Path::new("output"));
                    assert_eq!(cli.command_line(), format!("amc {}", rest_cmd.join(" ")));
                    assert_eq!(cli.command_line(), "amc ss 1.2 s 0.8 l /3 d 60");
                }
                other => panic!("golden argv not covered by the row 185 check: {other:?}"),
            }
            checked += 1;
        }
        assert_eq!(
            checked, 4,
            "run.sh 1 + run_tui.sh 1 + run_with_params.sh 2 python lines"
        );
    }

    #[test]
    fn a_failed_render_appends_one_crash_record_and_a_port_gap_does_not() {
        // Python test_engine_crash.py: a failure on the grind path appends one record; a refusal is not a crash here.
        let dir = std::env::temp_dir().join(format!("gk-crash-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = dir.join("grainneukeln-crash.log");
        let source = f1_source();
        let request = AmcRequest {
            poly: true,
            band: Some((200.0, 4000.0)),
            ..Default::default()
        };
        let src = Path::new("/tmp/src.wav");
        record_render_failure(
            &log,
            &request,
            7,
            src,
            &source,
            "amc pr: the ratios' least common multiple is too large",
        );
        record_render_failure(
            &log,
            &request,
            7,
            src,
            &source,
            "UNSUPPORTED: amc m poly renders mono sources only so far",
        );
        let text =
            std::fs::read_to_string(&log).expect("the record is written, its directory created");
        assert_eq!(
            text.matches("] CRASH").count(),
            1,
            "one record, the UNSUPPORTED line writes none: {text}"
        );
        assert!(text.contains("\n  recipe: m-poly l"), "recipe: {text}");
        assert!(
            text.contains(" c200-4000 "),
            "band reaches the recipe: {text}"
        );
        assert!(
            text.contains("\n  source: /tmp/src.wav\n"),
            "source: {text}"
        );
        assert!(text.contains("\n  exception: RenderError: amc pr: the ratios' least common multiple is too large\n"), "exception: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tui_amc_bar_with_the_real_parser_reports_a_bad_token() {
        // Python test_command_bar.py::test_bad_token_is_reported_and_the_good_half_still_lands ("w 4 zzz 1").
        // The Rust bar only asks the parser for a verdict: a line with a bad token is reported as refused, and
        // nothing from it is applied. The "good half still lands" part is not ported yet (see the wall).
        let mut app = gk_tui::App::with_amc_parser(parse_amc_for_tui);
        app.amc_line = "amc m q zzz".to_string();
        app.apply_amc();
        let status = app.amc_status.clone().unwrap_or_default();
        assert!(
            status.starts_with("error:"),
            "bad token must be reported: {status:?}"
        );
        assert!(
            status.contains("zzz"),
            "the report names the bad token: {status:?}"
        );
        app.amc_line = "amc m q".to_string();
        app.apply_amc();
        assert!(
            app.amc_status
                .as_deref()
                .is_some_and(|s| s.starts_with("ok:")),
            "a good line is accepted by the same real parser: {:?}",
            app.amc_status
        );
    }

    #[test]
    fn tui_source_loader_decodes_a_wav_and_reports_a_missing_file() {
        let wav = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/m1/m1_F1_canonical.wav"
        );
        let (summary, base_ms) = load_source_for_tui(wav).expect("the reference wav loads");
        assert!(base_ms > 0, "the grain length starts at the beat");
        assert!(
            summary.contains(" beats · default cut "),
            "summary: {summary}"
        );
        let err = load_source_for_tui("/nonexistent/grainneukeln-no-such.wav").unwrap_err();
        assert!(!err.is_empty());
    }

    fn no_search(_: &str, _: usize) -> Result<Vec<gk_youtube::score::Ranked>, String> {
        Err("search not expected here".to_string())
    }

    /// A fake YouTube search: one hit for any query, the first result of the native search.
    fn one_hit(_: &str, _: usize) -> Result<Vec<gk_youtube::score::Ranked>, String> {
        Ok(vec![gk_youtube::score::Ranked {
            url: "https://www.youtube.com/watch?v=karma".to_string(),
            title: "Karma Police".to_string(),
            channel: "Topic".to_string(),
            duration: Some(200.0),
            view_count: Some(1),
            score: 1.0,
            rank: 1,
        }])
    }

    fn no_hits(_: &str, _: usize) -> Result<Vec<gk_youtube::score::Ranked>, String> {
        Ok(Vec::new())
    }

    fn no_download(_: &str, _: &Path) -> Result<PathBuf, String> {
        Err("no download expected in this test".into())
    }

    fn fake_download(url: &str, dest: &Path) -> Result<PathBuf, String> {
        Ok(dest.join("downloads").join(format!("{}.m4a", url.len())))
    }

    #[test]
    fn local_path_is_used_as_given() {
        let got = resolve_source_with(
            &no_search,
            &no_download,
            Path::new("in.wav"),
            Path::new("out"),
            None,
        );
        assert_eq!(got, Ok(PathBuf::from("in.wav")));
    }

    #[test]
    fn an_existing_directory_is_refused_not_searched() {
        let dir = std::env::temp_dir().join(format!("gk-srcdir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let name = dir.to_string_lossy().into_owned();
        let got = resolve_source_with(
            &no_search,
            &no_download,
            Path::new(&name),
            Path::new("out"),
            None,
        );
        let _ = std::fs::remove_dir_all(&dir);
        let msg = got.expect_err("a directory must be refused");
        assert!(msg.starts_with("UNKNOWN: "), "clear message, got: {msg}");
    }

    #[test]
    fn a_url_is_downloaded_into_the_destination() {
        let got = resolve_source_with(
            &no_search,
            &fake_download,
            Path::new("https://www.youtube.com/watch?v=jNQXAC9IVRw"),
            Path::new("out"),
            None,
        );
        assert_eq!(got, Ok(PathBuf::from("out/downloads/43.m4a")));
    }

    #[test]
    fn free_text_is_searched_and_the_pick_is_downloaded() {
        for pick in [None, Some(1)] {
            let got = resolve_source_with(
                &one_hit,
                &fake_download,
                Path::new("Radiohead - Karma Police"),
                Path::new("out"),
                pick,
            );
            assert_eq!(got, Ok(PathBuf::from("out/downloads/37.m4a".to_string())));
        }
    }

    /// Python `main.py`: `--pick N` past the result count prints the out-of-range line and exits 1
    /// (an empty `Err` here, the message already on stdout).
    #[test]
    fn pick_past_the_last_result_is_an_error() {
        let err = resolve_source_with(
            &one_hit,
            &no_download,
            Path::new("Karma Police"),
            Path::new("out"),
            Some(5),
        )
        .unwrap_err();
        assert_eq!(err, "");
    }

    #[test]
    fn free_text_with_no_results_is_an_error() {
        let err = resolve_source_with(
            &no_hits,
            &no_download,
            Path::new("nothing here"),
            Path::new("out"),
            None,
        )
        .unwrap_err();
        assert_eq!(err, "");
    }

    #[test]
    fn parses_positional_grammar_and_seed() {
        let cli = Cli::try_parse_from(["gk", "in.wav", "out", "amc", "--low-memory"]).unwrap();
        assert!(cli.low_memory);
        let cli = Cli::try_parse_from(["gk", "in.wav", "out", "amc", "--seed", "7"]).unwrap();
        assert_eq!(cli.source(), Path::new("in.wav"));
        assert_eq!(cli.dest_dir(), Path::new("out"));
        assert_eq!(cli.command_line(), "amc");
        assert_eq!(cli.seed, Some(7));
    }

    #[test]
    fn seed_is_optional() {
        let cli = Cli::try_parse_from(["gk", "in.wav", "out", "amc"]).unwrap();
        assert_eq!(cli.seed, None);
    }

    #[test]
    fn positional_words_join_into_one_amc_line() {
        let words =
            Cli::try_parse_from(["gk", "in.wav", "out", "amc", "l", "250", "m", "rw"]).unwrap();
        let quoted = Cli::try_parse_from(["gk", "in.wav", "out", "amc l 250 m rw"]).unwrap();
        assert_eq!(words.command_line(), "amc l 250 m rw");
        assert_eq!(words.command_line(), quoted.command_line());
    }

    #[test]
    fn mixer_token_is_free_in_position_as_in_python() {
        let early = parse_amc_line("amc l 250 m q").unwrap();
        let late = parse_amc_line("amc m q l 250").unwrap();
        assert!(early.quantized && late.quantized);
        assert_eq!(early.length_ops, vec![LengthOp::Set(250)]);
        assert_eq!(late.length_ops, vec![LengthOp::Set(250)]);
        assert!(parse_amc_line("amc l 250 m rw").is_ok());
    }

    #[test]
    fn missing_positional_is_empty_and_bare_tui_parses() {
        // Without --tui, main refuses an empty command list (before any source is read); --tui needs no positionals.
        let cli = Cli::try_parse_from(["gk", "in.wav", "out"]).unwrap();
        assert!(cli.commands.is_empty());
        let tui = Cli::try_parse_from(["gk", "--tui"]).unwrap();
        assert!(tui.tui && tui.source.is_none());
    }

    #[test]
    fn non_amc_command_is_unsupported_in_m1() {
        let cli = Cli::try_parse_from(["gk", "in.wav", "out", "xyz"]).unwrap();
        assert!(check_m1_scope(&cli).is_err());
        let amc = Cli::try_parse_from(["gk", "in.wav", "out", "amc"]).unwrap();
        assert!(check_m1_scope(&amc).is_ok());
    }

    #[test]
    fn seed_token_sets_seed_and_must_agree_with_flag() {
        let tok = Cli::try_parse_from(["gk", "in.wav", "out", "amc seed 5"]).unwrap();
        assert_eq!(check_m1_scope(&tok).unwrap().seed, Some(5));
        let both =
            Cli::try_parse_from(["gk", "in.wav", "out", "amc m rw seed 5", "--seed", "5"]).unwrap();
        assert_eq!(check_m1_scope(&both).unwrap().seed, Some(5));
        let clash =
            Cli::try_parse_from(["gk", "in.wav", "out", "amc seed 5", "--seed", "6"]).unwrap();
        assert!(check_m1_scope(&clash).unwrap_err().contains("conflicts"));
        assert!(parse_amc_line("amc seed x").is_err());
        assert!(parse_amc_line("amc seed").is_err());
    }

    #[test]
    fn quantized_mixer_tokens_parse_and_are_gated_to_m_q() {
        let q = parse_amc_line("amc m q ek 3 en 8 nofill").unwrap();
        assert!(q.quantized);
        assert_eq!(
            (q.euclid_k, q.euclid_n, q.fill),
            (Some(3), Some(8), Some(false))
        );
        assert!(parse_amc_line("amc m q fill").unwrap().fill == Some(true));
        assert!(!parse_amc_line("amc m rw").unwrap().quantized);
        assert!(parse_amc_line("amc ek 3").unwrap_err().contains("only for"));
        assert!(parse_amc_line("amc m q ek 0").is_err());
    }

    #[test]
    fn c_raw_is_the_default_band_and_cancels_a_band() {
        assert!(parse_amc_line("amc m rw c raw").unwrap().band.is_none());
        assert!(parse_amc_line("amc m rw c 100 200 c raw")
            .unwrap()
            .band
            .is_none());
        assert!(parse_amc_line("amc m rw c raw c 100 200")
            .unwrap()
            .band
            .is_some());
    }

    #[test]
    fn nosnap_token_is_the_default_and_cancels_snap() {
        assert!(!parse_amc_line("amc m rw nosnap").unwrap().snap);
        assert!(!parse_amc_line("amc m rw snap nosnap").unwrap().snap);
        assert!(parse_amc_line("amc m rw nosnap snap").unwrap().snap);
        assert!(parse_amc_line("amc m q nosnap").is_ok());
    }

    #[test]
    fn pr_token_parses_full_and_banded_streams_and_refuses_other_modes() {
        let p = parse_amc_line("amc m poly pr 3;2@120").unwrap();
        let st = p.streams.clone().unwrap();
        assert_eq!(st.len(), 2);
        assert_eq!((st[0].ratio, st[0].length_ms), (3, None));
        assert_eq!((st[1].ratio, st[1].length_ms), (2, Some(120.0)));
        assert_eq!(st[0].band, None);
        // Python `parse_stream_spec`: `ratio[@length]:low-high`, one band per stream.
        let p = parse_amc_line("amc m poly pr 4:1-2000;3@90:6000-15000").unwrap();
        let st = p.streams.clone().unwrap();
        assert_eq!(st[0].band, Some((1.0, 2000.0)));
        assert_eq!((st[1].ratio, st[1].length_ms), (3, Some(90.0)));
        assert_eq!(st[1].band, Some((6000.0, 15000.0)));
        assert!(parse_amc_line("amc m poly pr 4:1;3").is_err());
        assert!(parse_amc_line("amc m poly pr ;").is_err());
        assert!(parse_amc_line("amc m poly pr x").is_err());
        assert!(parse_amc_line("amc m rw pr 3;2").is_err());
        assert!(parse_amc_line("amc m poly").unwrap().streams.is_none());
    }

    #[test]
    fn fill_gain_token_parses_negative_and_rejects_out_of_range() {
        assert_eq!(
            parse_amc_line("amc m q fg -9").unwrap().fill_gain_db,
            Some(-9.0)
        );
        assert_eq!(
            parse_amc_line("amc m q fg -0").unwrap().fill_gain_db,
            Some(0.0)
        );
        assert_eq!(parse_amc_line("amc m q").unwrap().fill_gain_db, None);
        assert!(parse_amc_line("amc m q fg -61").is_err());
        assert!(parse_amc_line("amc m q fg 1").is_err());
        assert!(parse_amc_line("amc m q fg nan").is_err());
    }

    #[test]
    fn lib_sub_argument_after_the_mode_is_taken_with_it() {
        let con = parse_amc_line("amc m lib con lk 6").unwrap();
        assert!(con.lib);
        assert_eq!(con.lib_contrast, Some(true));
        assert_eq!(con.lib_clusters, Some(6));
        let sim = parse_amc_line("amc m lib sim l 3").unwrap();
        assert_eq!(sim.lib_contrast, Some(false));
        assert!(parse_amc_line("amc m lib lk 5")
            .unwrap()
            .lib_contrast
            .is_none());
    }

    #[test]
    fn target_length_token_parses_seconds_and_src_and_rejects_zero() {
        use gk_cli::amc::TargetLength;
        assert_eq!(
            parse_amc_line("amc m rw tl 2.5").unwrap().target_length,
            Some(TargetLength::Seconds(2.5))
        );
        assert_eq!(
            parse_amc_line("amc m rw tl src").unwrap().target_length,
            Some(TargetLength::Source)
        );
        assert_eq!(parse_amc_line("amc m rw").unwrap().target_length, None);
        assert!(parse_amc_line("amc m rw tl 0").is_err());
        assert!(parse_amc_line("amc m rw tl -3").is_err());
        assert!(parse_amc_line("amc m rw tl nan").is_err());
    }

    #[test]
    fn polyrhythm_token_parses_and_rejects_euclid_and_fill() {
        let p = parse_amc_line("amc m poly").unwrap();
        assert!(p.poly && !p.quantized);
        assert!(parse_amc_line("amc m poly ek 3")
            .unwrap_err()
            .contains("not for"));
        assert!(parse_amc_line("amc m poly nofill").is_err());
        assert!(!parse_amc_line("amc m q").unwrap().poly);
    }

    /// Full-length spot checks from the lib goldens: every 997th int16 sample of the whole render and
    /// the last 4096 samples, exact. Added 2026-12-07 with make_w1_reference.py (stride997_i16le, tail4096_i16le).
    fn assert_full_length_spots(samples: &[f32], g: &serde_json::Value) {
        let to_i16 = |v: f32| (v * 32768.0).round_ties_even() as i64;
        let stride: Vec<i64> = samples.iter().step_by(997).map(|&v| to_i16(v)).collect();
        let want_stride: Vec<i64> = g["stride997_i16le"]
            .as_array()
            .expect("golden has stride997_i16le")
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(stride, want_stride, "stride997 spots");
        let tail: Vec<i64> = samples[samples.len() - 4096..]
            .iter()
            .map(|&v| to_i16(v))
            .collect();
        let want_tail: Vec<i64> = g["tail4096_i16le"]
            .as_array()
            .expect("golden has tail4096_i16le")
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(tail, want_tail, "tail4096 spots");
    }

    #[test]
    fn lib_mixer_stereo_head_matches_oracle_golden() {
        // `amc l 120 m lib lk 6 env 0 seed 0 lib sim` on the stereo fixture (row 93). The clip has no
        // beats, so the floor grid (0 and 500 ms) is what places the grains. Tolerance: 4 LSB (TOLERANCES.md).
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!(
            "{root}/tests/reference/cut_fixture_stereo_22050.wav"
        ))
        .expect("stereo fixture decodes");
        let text =
            std::fs::read_to_string(format!("{root}/tests/reference/lib_stereo_golden.json"))
                .expect("stereo lib golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let (rendered, _) = render_lib(&src, 0, 6, false, 120, 0.0, &[None], 1.0, 0.0)
            .expect("stereo fixture renders");
        // The golden is the leveled file: quantise (floor) and normalise as `write_output` does.
        let mut out = rendered.clone();
        for s in out.samples.iter_mut() {
            *s = (s.clamp(-1.0, 1.0) * 32768.0).floor() / 32768.0;
        }
        gk_audio::loudness::normalize_loudness(&mut out.samples);
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        assert_eq!(i64::from(out.channels), g["channels"].as_i64().unwrap());
        let head = g["head_frames"].as_i64().unwrap() as usize;
        let ch = out.channels as usize;
        for c in 0..ch {
            let want: Vec<i64> = g["head_i16"][format!("ch{c}")]
                .as_array()
                .expect("golden has head channel")
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            assert_eq!(want.len(), head);
            for (i, w) in want.iter().enumerate() {
                let got = (f64::from(out.samples[i * ch + c]) * 32768.0).round() as i64;
                assert!(
                    (got - w).abs() <= 4,
                    "ch{c} frame {i}: got {got}, golden {w}"
                );
            }
        }
    }

    #[test]
    fn lib_mixer_head_matches_oracle_golden() {
        // `amc m lib lib sim lk 6 seed 0 env 0` on F1 (the oracle's env-0 golden): 71442 frames, head exact.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes");
        let text = std::fs::read_to_string(format!(
            "{root}/tests/reference/lib_similarity_6_golden.json"
        ))
        .expect("lib golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let (out, _) = render_lib(&src, 0, 6, false, 120, 0.0, &[None], 1.0, 0.0)
            .expect("mono fixture renders");
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        let head: Vec<i64> = out.samples[..4096]
            .iter()
            .map(|&v| (v * 32768.0).round_ties_even() as i64)
            .collect();
        let want: Vec<i64> = g["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(head, want);
        assert_full_length_spots(&out.samples, &g);
    }

    #[test]
    fn lib_similarity_lk3_matches_oracle_golden() {
        // `amc m lib lib sim lk 3 seed 0 env 0` on F1: oracle's lib_similarity_3_golden.json (lk other than 6).
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes");
        let text = std::fs::read_to_string(format!(
            "{root}/tests/reference/lib_similarity_3_golden.json"
        ))
        .expect("lk 3 golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let (out, _) = render_lib(&src, 0, 3, false, 120, 0.0, &[None], 1.0, 0.0)
            .expect("mono fixture renders");
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        let head: Vec<i64> = out.samples[..4096]
            .iter()
            .map(|&v| (v * 32768.0).round_ties_even() as i64)
            .collect();
        let want: Vec<i64> = g["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(head, want);
        assert_full_length_spots(&out.samples, &g);
    }

    #[test]
    fn lib_similarity_250ms_matches_oracle_golden() {
        // `amc m lib lib sim lk 6 seed 0 env 0 l 250` on F1: oracle's lib_similarity_6_l250_golden.json.
        // 250 ms is not a whole number of frames at 22050 Hz, which panicked the slot copy before the
        // clamp in gk-mix render_lib; the full-length sha256 is checked here too.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes");
        let text = std::fs::read_to_string(format!(
            "{root}/tests/reference/lib_similarity_6_l250_golden.json"
        ))
        .expect("250 ms golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let (out, _) = render_lib(&src, 0, 6, false, 250, 0.0, &[None], 1.0, 0.0)
            .expect("mono fixture renders");
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        let head: Vec<i64> = out.samples[..4096]
            .iter()
            .map(|&v| (v * 32768.0).round_ties_even() as i64)
            .collect();
        let want: Vec<i64> = g["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(head, want);
        assert_full_length_spots(&out.samples, &g);
    }

    #[test]
    fn lib_contrast_head_matches_oracle_golden() {
        // `amc m lib lib con lk 6 seed 0 env 0` on F1: oracle's lib_contrast_6_golden.json. The head
        // (first 4096 samples) is identical to the similarity head in that golden, so this checks the
        // contrast path's start only; the policy split is in the full-length hashes (not yet compared).
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes");
        let text =
            std::fs::read_to_string(format!("{root}/tests/reference/lib_contrast_6_golden.json"))
                .expect("lib contrast golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        let (out, _) = render_lib(&src, 0, 6, true, 120, 0.0, &[None], 1.0, 0.0)
            .expect("mono fixture renders");
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        let head: Vec<i64> = out.samples[..4096]
            .iter()
            .map(|&v| (v * 32768.0).round_ties_even() as i64)
            .collect();
        let want: Vec<i64> = g["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(head, want);
        assert_full_length_spots(&out.samples, &g);
    }

    fn f1_head(audio: &Audio) -> Vec<i64> {
        audio.samples[..4096]
            .iter()
            .map(|&v| (v * 32768.0).round_ties_even() as i64)
            .collect()
    }

    fn f1_source() -> Audio {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes")
    }

    fn golden_head(name: &str) -> Vec<i64> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let text = std::fs::read_to_string(format!("{root}/tests/reference/{name}"))
            .expect("golden is committed");
        let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
        g["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect()
    }

    #[test]
    fn swing_token_parses_with_any_mixer_and_places_off_beats_late() {
        let q = parse_amc_line("amc m q sw 66").unwrap();
        assert_eq!(q.swing, Some(66.0));
        // `m rw` (and the bare default) accept sw and ignore it, as the Python does.
        assert_eq!(parse_amc_line("amc m rw sw 66").unwrap().swing, Some(66.0));
        assert_eq!(parse_amc_line("amc sw 66").unwrap().swing, Some(66.0));
        assert!(parse_amc_line("amc m q sw 101").is_err());
        assert!(parse_amc_line("amc sw -1").is_err());
        // Straight (50 and below) and on-beat slots never move; 66 delays odd slots by 0.32 * slot.
        let pattern = gk_mix::quantize::euclidean(8, 8);
        let mut rng = gk_mix::pyrandom::PyRandom::seed(0);
        let straight = gk_mix::q_plan::plan_q(
            395.0,
            &pattern,
            1600,
            1.0,
            &[],
            false,
            50.0,
            0.0,
            false,
            false,
            &mut rng,
        );
        let mut rng = gk_mix::pyrandom::PyRandom::seed(0);
        let plain = gk_mix::q_plan::plan_q(
            395.0,
            &pattern,
            1600,
            1.0,
            &[],
            false,
            0.0,
            0.0,
            false,
            false,
            &mut rng,
        );
        assert_eq!(straight, plain);
        let slot = 395.0 / 8.0;
        assert!((gk_mix::q_plan::swing_offset(1, 66.0, slot) - 0.32 * slot).abs() < 1e-9);
        assert_eq!(gk_mix::q_plan::swing_offset(2, 66.0, slot), 0.0);
        assert_eq!(gk_mix::q_plan::swing_offset(1, 50.0, slot), 0.0);
    }

    #[test]
    fn quantized_and_poly_heads_match_oracle_goldens_exactly() {
        // Oracle goldens: `m q ek 3 en 8` (fill and nofill, 120 ms) and `m poly` (default streams), seed 0.
        let src = f1_source();
        let (fill, _) = render_q(
            &src,
            0,
            3,
            8,
            1.0,
            true,
            -6.0,
            0.0,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
            false,
            None,
        )
        .expect("mono fixture renders");
        assert_eq!(f1_head(&fill), golden_head("q_e3_8_fill_golden.json"));
        let (nofill, _) = render_q(
            &src,
            0,
            3,
            8,
            1.0,
            false,
            -6.0,
            0.0,
            0.0,
            0.0,
            &[None],
            1.0,
            None,
            false,
            None,
        )
        .expect("mono fixture renders");
        assert_eq!(f1_head(&nofill), golden_head("q_e3_8_nofill_golden.json"));
        let (poly, _) = render_poly(
            &src,
            0,
            &gk_mix::poly_plan::default_streams(),
            0.0,
            0.0,
            &[None],
            1.0,
        )
        .expect("mono fixture renders");
        assert_eq!(f1_head(&poly), golden_head("poly_golden.json"));
    }

    #[test]
    fn snap_head_matches_oracle_golden_within_four_lsb() {
        // `amc m rw snap w 4 env 0 l 120 seed 0` against rw_snap_d4_golden.json. The stretch is a float
        // recurrence, so the fixed seam bound is 4 LSB (tests/reference/TOLERANCES.md); measured 4 LSB max.
        let want = golden_head("rw_snap_d4_golden.json");
        let src = f1_source();
        // snap, window divider 4, env 0, 120 ms, seed 0 (render_request's snap arm without shaping).
        let (out, _) = render_m1_traced(&src, 0, 120.0, 1.0, None, true, 0.0, 0.0, 4, None);
        let head = f1_head(&out);
        let worst = head
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .max()
            .unwrap_or(0);
        assert!(worst <= 4, "snap head max diff {worst} LSB exceeds 4");
    }

    #[test]
    fn default_envelope_matches_the_python_length_and_head() {
        // A short pydub fade drops the last frame of each 120 ms grain, so 28 grains make 74060 frames,
        // not 74088, and every later grain starts one frame earlier.
        let src = f1_source();
        for (golden, rv) in [
            ("rw_bare_d4_golden.json", 0.0),
            ("rw_env8_rv50_d4_golden.json", 0.5),
        ] {
            let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
            let text = std::fs::read_to_string(format!("{root}/tests/reference/{golden}"))
                .expect("golden is committed");
            let g: serde_json::Value = serde_json::from_str(&text).expect("golden is JSON");
            let (out, _) = render_m1_traced(&src, 0, 120.0, 1.0, None, false, 8.0, rv, 4, None);
            assert_eq!(
                out.frames() as i64,
                g["frames"].as_i64().unwrap(),
                "{golden}"
            );
            // The head runs past the first grain boundary (frame 2645).
            let worst = f1_head(&out)
                .iter()
                .zip(&golden_head(golden))
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap();
            assert!(worst <= 4, "{golden}: head max diff {worst} LSB");
        }
    }

    #[test]
    fn grain_speed_with_the_envelope_has_the_python_lengths() {
        // Frame counts of Python `_create_chunk` + concat on F1 (`l 120 seed 0 w 4`, porter 2026-12-07).
        let src = f1_source();
        for (speed, snap, env, rv, frames) in [
            (2.0, false, 8.0, 0.0, 64778),
            (0.6, false, 8.0, 0.0, 61726),
            (1.3, false, 30.0, 0.5, 70980),
            (0.7, false, 0.0, 0.5, 79380),
            (0.8, true, 8.0, 0.0, 69426),
        ] {
            let (out, _) = render_m1_traced(&src, 0, 120.0, speed, None, snap, env, rv, 4, None);
            assert_eq!(
                out.frames(),
                frames,
                "ss {speed} snap {snap} env {env} rv {rv}"
            );
        }
    }

    #[test]
    fn float_length_l_div7_head_and_frames_match_oracle_golden_exactly() {
        // `amc m rw seed 0 l /7` (default env 8) on F1 (base 395 ms, the beat period) against rw_l_div7_d4_golden.json:
        // sample_length 395/7 = 56.43 ms (Python float), 56 slots of int() = 56 ms, 69104 frames. The head is
        // within 4 LSB. The slice end is floored in float, so this checks the float cut end.
        let golden_text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/rw_l_div7_d4_golden.json"
        ))
        .expect("golden is committed");
        let g: serde_json::Value = serde_json::from_str(&golden_text).expect("golden is JSON");
        let want = golden_head("rw_l_div7_d4_golden.json");
        let ops = parse_amc_line("amc m rw seed 0 l /7").unwrap().length_ops;
        let length = resolve_length(&ops, || 395).unwrap();
        assert!((length - 395.0 / 7.0).abs() < 1e-12);
        let src = f1_source();
        // The golden's params say env_pct 8.0 (the default env), not env 0.
        let (out, _) = render_m1_traced(&src, 0, length, 1.0, None, false, 8.0, 0.0, 4, None);
        assert_eq!(out.frames() as i64, g["frames"].as_i64().unwrap());
        // Shaped (env 8) head: 4 LSB is the fixed bound for env-8 rw goldens (tests/reference/TOLERANCES.md).
        let worst = f1_head(&out)
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .max()
            .unwrap_or(0);
        assert!(worst <= 4, "l /7 head max diff {worst} LSB exceeds 4");
    }

    #[test]
    fn window_divider_token_parses_and_w4_is_the_default_render() {
        assert_eq!(
            parse_amc_line("amc m rw w 2").unwrap().window_divider,
            Some(2)
        );
        assert!(parse_amc_line("amc m rw w 0")
            .unwrap_err()
            .contains("w takes"));
        assert!(parse_amc_line("amc w x").is_err());
        // `w 4` is the M1 default, so the explicit divider must render the same audio as the bare line.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src = gk_audio::read_wav(format!("{root}/tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture decodes");
        let (bare, _) = render_m1_traced(
            &src,
            0,
            M1_SAMPLE_LENGTH_MS as f64,
            1.0,
            None,
            false,
            0.0,
            0.0,
            M1_WINDOW_DIVIDER,
            None,
        );
        let (w4, _) = render_m1_traced(
            &src,
            0,
            M1_SAMPLE_LENGTH_MS as f64,
            1.0,
            None,
            false,
            0.0,
            0.0,
            4,
            None,
        );
        let (w1, _) = render_m1_traced(
            &src,
            0,
            M1_SAMPLE_LENGTH_MS as f64,
            1.0,
            None,
            false,
            0.0,
            0.0,
            1,
            None,
        );
        assert_eq!(bare.samples, w4.samples);
        assert_ne!(
            bare.samples, w1.samples,
            "w 1 must change the grain selection"
        );
    }

    #[test]
    fn amc_line_accepts_m1_tokens_only() {
        assert_eq!(parse_amc_line("amc"), Ok(AmcRequest::default()));
        assert_eq!(parse_amc_line("amc m rw"), Ok(AmcRequest::default()));
        assert_eq!(parse_amc_line("amc  m   rw "), Ok(AmcRequest::default()));
        // `m q` is the quantized mixer (see quantized_mixer_tokens_parse_and_are_gated_to_m_q); an
        // unknown mixer name is still named in the error, not silently dropped.
        assert!(parse_amc_line("amc m zz").unwrap_err().contains("\"zz\""));
        assert_eq!(parse_amc_line("amc ss 4").unwrap().grain_speed, Some(4.0));
        assert!(parse_amc_line("xyz").is_err());
    }

    #[test]
    fn channel_list_token_parses_bands_src2_and_zero_edges() {
        let req = parse_amc_line("amc src2 a.wav c 0,250;2:250,15000 seed 0 env 0").unwrap();
        assert_eq!(req.src2, Some(PathBuf::from("a.wav")));
        let chans = req.channels.unwrap();
        assert_eq!(chans.len(), 2);
        // Python ChannelConfig turns a 0 edge into 1 Hz; channel 1 reads source2.
        assert_eq!(chans[0].band, Some((1.0, 250.0)));
        assert!(!chans[0].source2);
        assert_eq!(chans[1].band, Some((250.0, 15000.0)));
        assert!(chans[1].source2);
        // A single `c <low> <high>` stays the TUI band, not a channel list.
        let single = parse_amc_line("amc c 200 3000").unwrap();
        assert!(single.channels.is_none());
        assert_eq!(single.band, Some((200.0, 3000.0)));
        assert!(parse_amc_line("amc c 0,x").is_err());
        assert!(parse_amc_line("amc c -5,10").is_err());
    }

    #[test]
    fn src2_head_matches_oracle_golden() {
        // Oracle golden src2_band_golden.json: `amc src2 ... c 0,250;2:250,15000 seed 0 env 0`, rw, window
        // divider 2 (the Python AutoMixerConfig default the generator used). Frames exact, head 4096 samples.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let src2 = gk_audio::read_wav(format!(
            "{root}/tests/reference/src2/src2_sine440_22050.wav"
        ))
        .expect("src2 fixture decodes");
        let primary = f1_source();
        let to_i16 = |a: &Audio| -> Vec<i16> {
            a.samples
                .iter()
                .map(|v| (v * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16)
                .collect()
        };
        let (_, _, grid) = m1_grid(&primary);
        let channels = parse_channels("0,250;2:250,15000").unwrap();
        let rows = gk_grains::plan_rw_channels(&grid, 2, 120, 0, None, channels.len());
        let slots = gk_mix::channels::layer_slots(&channels, &rows);
        let out = gk_mix::channels::play_layers(
            &to_i16(&primary),
            Some(&to_i16(&src2)),
            primary.sample_rate,
            &slots,
            120,
            0.0,
            None,
        )
        .unwrap();
        let golden = golden_head("src2_band_golden.json");
        assert_eq!(out.len(), 52920);
        let head: Vec<i64> = out[..4096].iter().map(|&v| i64::from(v)).collect();
        assert_eq!(head, golden);
    }

    #[test]
    fn band_token_takes_two_hz_edges_and_composes_with_seed() {
        // Python `c <low> <high>`: one band channel, bypass false (oracle golden amc c 200 3000).
        assert_eq!(
            parse_amc_line("amc c 200 3000").unwrap().band,
            Some((200.0, 3000.0))
        );
        let with_seed = parse_amc_line("amc c 200 3000 seed 0").unwrap();
        assert_eq!(
            (with_seed.band, with_seed.seed),
            (Some((200.0, 3000.0)), Some(0))
        );
        assert_eq!(parse_amc_line("amc").unwrap().band, None);
        assert!(parse_amc_line("amc c 200").is_err());
        assert!(parse_amc_line("amc c 0 3000").unwrap_err().contains("Hz"));
        assert!(parse_amc_line("amc c x 3000").unwrap_err().contains("Hz"));
    }

    #[test]
    fn speed_tokens_are_range_checked_and_per_grain_speed_is_named() {
        // Python `_num`: a float in 0.1-10 inclusive. Whole-track `s` is kept; unity is a no-op.
        assert_eq!(parse_amc_line("amc s 1").unwrap().speed, Some(1.0));
        assert_eq!(parse_amc_line("amc s 4").unwrap().speed, Some(4.0));
        assert_eq!(parse_amc_line("amc s 0.5 seed 3").unwrap().seed, Some(3));
        assert_eq!(parse_amc_line("amc").unwrap().speed, None);
        assert_eq!(
            parse_amc_line("amc ss 1.0 seed 2").map(|r| r.seed),
            Ok(Some(2))
        );
        assert_eq!(parse_amc_line("amc ss 0.5").unwrap().grain_speed, Some(0.5));
        assert_eq!(parse_amc_line("amc").unwrap().grain_speed, None);
        // Out of range, not a number, and NaN are errors (Python raises AmcError).
        assert!(parse_amc_line("amc s 0.05").unwrap_err().contains("0.1-10"));
        assert!(parse_amc_line("amc ss 11").unwrap_err().contains("0.1-10"));
        assert!(parse_amc_line("amc s x").is_err());
        assert!(parse_amc_line("amc ss nan").is_err());
        assert!(parse_amc_line("amc s").is_err());
    }

    #[test]
    fn whole_track_speed_is_identity_at_unity_and_shortens_otherwise() {
        let mix = Audio {
            samples: (0..22050)
                .map(|i| ((i as f32) * 0.01).sin() * 0.5)
                .collect(),
            channels: 1,
            sample_rate: 22050,
        };
        let same = apply_whole_track_speed(mix.clone(), None).unwrap();
        assert_eq!(same.samples, mix.samples);
        let same = apply_whole_track_speed(mix.clone(), Some(1.0)).unwrap();
        assert_eq!(same.samples, mix.samples);
        // s 2 halves the length (rate > 1 shortens, as librosa time_stretch).
        let fast = apply_whole_track_speed(mix.clone(), Some(2.0)).unwrap();
        assert!(
            (fast.frames() as i64 - 11025).abs() <= 2,
            "{}",
            fast.frames()
        );
        let slow = apply_whole_track_speed(mix.clone(), Some(0.5)).unwrap();
        assert!(
            (slow.frames() as i64 - 44100).abs() <= 2,
            "{}",
            slow.frames()
        );
    }

    #[test]
    fn length_token_sets_and_scales_grain_length_in_order() {
        // The base is 120 ms here; the default base in the render is the beat period.
        let len = |line: &str| {
            parse_amc_line(line).and_then(|r| resolve_length(&r.length_ops, || 120).map(Some))
        };
        assert_eq!(len("amc l 250"), Ok(Some(250.0)));
        assert_eq!(len("amc m rw l 250"), Ok(Some(250.0)));
        assert_eq!(len("amc l *2"), Ok(Some(240.0)));
        assert_eq!(len("amc l /2"), Ok(Some(60.0)));
        // Applied in order to the current length (Python set_length): 120 /2 *3 = 180.
        assert_eq!(len("amc l /2 l *3"), Ok(Some(180.0)));
        assert_eq!(len("amc l 300 l /2 seed 1"), Ok(Some(150.0)));
        // Python keeps the float: 120 / 7 = 17.142857...; the slot is int() of it.
        let seven = len("amc l /7").unwrap().unwrap();
        assert!((seven - 120.0 / 7.0).abs() < 1e-12, "{seven}");
        // Zero and junk stay errors.
        assert!(len("amc l /0").is_err());
        assert!(whole_ms(seven).unwrap_err().contains("whole number"));
        assert_eq!(whole_ms(150.0), Ok(150));
        assert!(len("amc l 0").is_err());
        assert!(len("amc l *0").is_err());
        assert!(len("amc l x").is_err());
        assert!(len("amc l").is_err());
        assert!(len("amc l -5").is_err());
    }

    #[test]
    fn python_flags_parse_and_unported_ones_are_refused() {
        let parse = |args: &[&str]| Cli::try_parse_from(args);
        // A set-but-unported flag is named; ported and unset flags pass through.
        let c = parse(&["g", "in.wav", "out", "amc", "--tui"]).unwrap();
        assert!(c.tui);
        assert!(
            unported_flag(&c).is_none(),
            "--tui launches the gk-tui loop, it is not refused"
        );
        let c = parse(&["g", "in.wav", "out", "amc", "--record"]).unwrap();
        assert_eq!(c.record, Some(10.0));
        assert_eq!(unported_flag(&c), None, "--record is ported (record_take)");
        let c = parse(&["g", "in.wav", "out", "amc", "--pult", "9000"]).unwrap();
        assert_eq!(c.pult, Some(9000));
        // --pult-bind is ported (run_pult binds the given address): it is parsed, not refused, and it
        // defaults to unset so run_pult falls back to 0.0.0.0 (Python serve's default host).
        let c = parse(&["g", "in.wav", "out", "--pult", "--pult-bind", "127.0.0.1"]).unwrap();
        assert_eq!(c.pult_bind.as_deref(), Some("127.0.0.1"));
        assert_eq!(unported_flag(&c), None);
        let c = parse(&["g", "in.wav", "out", "--pult"]).unwrap();
        assert_eq!(c.pult_bind, None);
        let c = parse(&[
            "g",
            "in.wav",
            "out",
            "amc",
            "--uxn-ticks",
            "12",
            "--seed",
            "3",
        ])
        .unwrap();
        assert_eq!(
            unported_flag(&c),
            None,
            "--uxn-ticks is ported (open-loop --uxn-ctrl)"
        );
        let c = parse(&["g", "in.wav", "out", "--uxn-ctrl", "--uxn-feedback"]).unwrap();
        assert_eq!(
            unported_flag(&c),
            None,
            "--uxn-feedback is ported (closed-loop --uxn-ctrl)"
        );
        let c = parse(&["g", "in.wav", "out", "amc", "--seed", "3", "--low-memory"]).unwrap();
        assert_eq!(unported_flag(&c), None);
        // Python's `--gui` is dropped (owner 2026-12-06), so it is not a Rust flag at all.
        assert!(parse(&["g", "in.wav", "out", "amc", "--gui"]).is_err());
    }

    #[test]
    fn labeled_output_sanitises_the_label_like_python() {
        let dir = Path::new("/out");
        let t = "20260724-044212";
        assert_eq!(
            labeled_output(dir, 320, "l1/2", t),
            Path::new("/out/grain_cut320_l1_2_20260724-044212.wav")
        );
        assert_eq!(
            labeled_output(dir, 320, "w2 s0.9", t),
            Path::new("/out/grain_cut320_w2_s0.9_20260724-044212.wav")
        );
        assert_eq!(
            labeled_output(dir, 320, "", t),
            Path::new("/out/grain_cut320_20260724-044212.wav")
        );
        let long = "a".repeat(100);
        let name = labeled_output(dir, 320, &long, t);
        let name = name.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name, format!("grain_cut320_{}_{t}.wav", "a".repeat(80)));
    }

    /// Oracle: tests/reference/name_suffix_golden.tsv, written by make_name_suffix_reference.py
    /// from the sanitiser in tui/engine.py run(). Exact byte equality of the sanitised suffix.
    #[test]
    fn labeled_output_matches_name_suffix_oracle_golden() {
        fn unhex(s: &str) -> String {
            let bytes: Vec<u8> = (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect();
            String::from_utf8(bytes).unwrap()
        }
        let golden = include_str!("../../../tests/reference/name_suffix_golden.tsv");
        let dir = Path::new("/out");
        let t = "20260724-044212";
        let mut checked = 0;
        for line in golden
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (label_hex, safe_hex) = line.split_once('\t').expect("tab-separated golden line");
            let label = unhex(label_hex);
            let safe = unhex(safe_hex);
            let expected = if safe.is_empty() {
                format!("grain_cut320_{t}.wav")
            } else {
                format!("grain_cut320_{safe}_{t}.wav")
            };
            let got = labeled_output(dir, 320, &label, t);
            assert_eq!(
                got.file_name().unwrap().to_string_lossy(),
                expected,
                "label {label:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 20, "golden case count");
    }

    #[test]
    fn output_path_uses_source_stem() {
        assert_eq!(
            output_path(Path::new("out"), Path::new("/x/track.wav")),
            PathBuf::from("out/track_rw.wav")
        );
    }

    /// Python `_clamp_file_name` on the export name: a stem over NAME_MAX is bounded, the file name stays
    /// within 255 bytes, and two different long stems do not collide.
    #[test]
    fn long_source_names_are_clamped_to_name_max() {
        let long_a = format!("{}A", "x".repeat(300));
        let long_b = format!("{}B", "x".repeat(300));
        let a = output_path(Path::new("out"), Path::new(&format!("/in/{long_a}.wav")));
        let b = output_path(Path::new("out"), Path::new(&format!("/in/{long_b}.wav")));
        let name_a = a.file_name().unwrap().to_string_lossy().into_owned();
        let name_b = b.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name_a.len() <= gk_names::NAME_MAX, "{} bytes", name_a.len());
        assert!(name_a.ends_with("_rw.wav"), "{name_a}");
        assert_ne!(name_a, name_b, "different long stems must not share a name");
        // A label on top of a long stem is clamped too.
        let labeled = labeled_output(Path::new("out"), 320, &"l".repeat(80), "20260724-044212");
        assert!(labeled.file_name().unwrap().to_string_lossy().len() <= gk_names::NAME_MAX);
        // A short name is untouched.
        assert_eq!(
            output_path(Path::new("out"), Path::new("/x/track.wav")),
            PathBuf::from("out/track_rw.wav")
        );
    }

    #[test]
    fn dest_ending_wav_that_does_not_exist_is_the_file() {
        let src = Path::new("/x/track.wav");
        let missing = Path::new("/nonexistent-porter-dir/render.wav");
        assert_eq!(
            resolve_output(missing, src),
            PathBuf::from("/nonexistent-porter-dir/render.wav")
        );
        // A plain name that is not .wav stays a directory, even if it does not exist yet.
        assert_eq!(
            resolve_output(Path::new("/nonexistent-porter-dir/out"), src),
            PathBuf::from("/nonexistent-porter-dir/out/track_rw.wav")
        );
    }

    #[test]
    fn existing_directory_named_wav_stays_a_directory() {
        let dir = std::env::temp_dir().join(format!("porter-wavdir-{}.wav", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let out = resolve_output(&dir, Path::new("/x/track.wav"));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(out, dir.join("track_rw.wav"));
    }

    #[test]
    fn render_m1_is_deterministic_for_a_seed_and_never_empty_on_noise() {
        // Deterministic pseudo-noise: the rhythm hallucinator must still produce a grid (floor).
        let mut s = 12345u64;
        let samples: Vec<f32> = (0..44100 * 2)
            .map(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
            })
            .collect();
        let src = Audio {
            samples,
            channels: 1,
            sample_rate: 44100,
        };
        let a = render_m1(&src, 0, M1_SAMPLE_LENGTH_MS as f64, 1.0, None);
        let b = render_m1(&src, 0, M1_SAMPLE_LENGTH_MS as f64, 1.0, None);
        assert_eq!(a, b);
        assert!(a.frames() > 0);
        assert_eq!(a.channels, 1);
        assert_eq!(a.sample_rate, 44100);
    }

    #[test]
    fn rw_trace_edits_follow_the_plan_in_every_rw_variant() {
        // The rw edit list (M1Trace.edits) must be the plan's grains, in order, for the plain, snap and
        // shaped (env, rv) renders. The renderer does not play it yet; this pins what it will play.
        let mut s = 777u64;
        let samples: Vec<f32> = (0..44100 * 3)
            .map(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
            })
            .collect();
        let src = Audio {
            samples,
            channels: 1,
            sample_rate: 44100,
        };
        let variants: [(bool, f64, f64); 3] =
            [(false, 0.0, 0.0), (true, 0.0, 0.0), (false, 10.0, 0.5)];
        for (snap, env_pct, reverse_prob) in variants {
            let (_, trace) = render_m1_traced(
                &src,
                3,
                M1_SAMPLE_LENGTH_MS as f64,
                1.0,
                None,
                snap,
                env_pct,
                reverse_prob,
                2,
                None,
            );
            assert!(
                !trace.plan.grains.is_empty(),
                "snap={snap} env={env_pct} rv={reverse_prob}: no grains"
            );
            assert_eq!(trace.edits.len(), trace.plan.grains.len());
            let expected = gk_grains::edit_list(&trace.plan);
            let mut at = 0i64;
            for ((e, x), g) in trace.edits.iter().zip(&expected).zip(&trace.plan.grains) {
                assert_eq!(e.place_ms, x.place_ms);
                assert_eq!(e.source_ms, g.start_ms);
                assert_eq!(e.reversed, g.reversed);
                assert_eq!(e.place_ms, at, "placement must be cumulative");
                at += g.out_ms;
            }
        }
    }
}

/// Per-grain `ss` with `m q` against the Python golden (`tests/reference/mq_ss2_env{0,8}_golden.json`, oracle).
/// The CLI levels its export (`write_output`, Python `_save_mix`), so the golden is checked on the raw mixer
/// output that `render_q` returns: frame count exact, first 4096 int16 samples within 4 LSB
/// (`tests/reference/compare_mq_ss.py`, TOLERANCES.md).
#[cfg(test)]
mod mq_ss_golden {
    use super::render_q;
    use std::path::Path;

    fn check(case: &str, env_pct: f64) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let src = gk_audio::read_wav(root.join("tests/reference/m1/m1_F1_canonical.wav"))
            .expect("fixture F1 reads");
        let gold: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join(format!("tests/reference/{case}_golden.json")))
                .expect("golden reads"),
        )
        .expect("golden parses");
        let (rendered, _) = render_q(
            &src,
            24204,
            3,
            8,
            1.0,
            true,
            -6.0,
            0.0,
            env_pct,
            0.0,
            &[None],
            2.0,
            None,
            false,
            None,
        )
        .expect("m q ss renders");
        let raw: Vec<i16> = rendered
            .samples
            .iter()
            .map(|&v| (v * 32768.0).round() as i16)
            .collect();
        assert_eq!(
            raw.len() as i64,
            gold["frames"].as_i64().unwrap(),
            "{case}: frame count"
        );
        let head: Vec<i64> = gold["head_i16le"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        let worst = head
            .iter()
            .enumerate()
            .map(|(i, &g)| (i64::from(raw[i]) - g).abs())
            .max()
            .unwrap_or(0);
        assert!(worst <= 4, "{case}: head max |diff| {worst} LSB > 4");
    }

    #[test]
    fn mq_ss2_env0_matches_golden_head() {
        check("mq_ss2_env0", 0.0);
    }

    #[test]
    fn mq_ss2_env8_matches_golden_head() {
        check("mq_ss2_env8", 8.0);
    }
}

#[cfg(test)]
mod pydub_len_tests {
    use super::pydub_len_ms;

    #[test]
    fn total_ms_rounds_like_pydub_len() {
        // gonggede-besakih: 9869301 frames at 44100 Hz is 223793.67 ms; pydub len() rounds to 223794
        // (truncating gave 223793 and cut 44 frames from every stereo m q render).
        assert_eq!(pydub_len_ms(9_869_301, 44_100), 223_794);
        assert_eq!(pydub_len_ms(44_100, 44_100), 1000);
    }
}
