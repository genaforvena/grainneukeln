//! The app model: a screen stack (main, then modal help on top), the focused control, the amc line and the
//! key dispatch. It holds no terminal state, so `handle_key` takes ratatui `KeyEvent`s and a headless test
//! can script them.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::keys::{self, Action};
use crate::mixer::{self, MixerFields, MixerValues};
use crate::outputs::{self, OutputsPanel};
use crate::params::{self, ParamsFields, ParamsValues};
use crate::player;
use crate::run_panel::{self, RunPanel, Start};
use crate::session::SessionState;
use crate::source_picker::{self, SourcePicker, SourceSearcher};
use crate::tracks::TracksPanel;
use crate::uxn;
use std::path::PathBuf;

/// The params panel's inputs in the Python Grid order (`tui/widgets/params_panel.py` compose).
pub const PARAMS_FIELDS: [&str; 7] = [
    "speed",
    "sample_speed",
    "window_divider",
    "sample_length",
    "env_pct",
    "reverse_prob",
    "seed",
];
/// One focus stop on the mixer panel, in the Python Grid order (`tui/widgets/mode_panel.py`): the mode and lib
/// policy selects, the ten text inputs (`Text(i)` is `MIXER_FIELDS[i]`), then the snap and gap-fill checkboxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerStop {
    Mode,
    LibPolicy,
    Text(usize),
    Snap,
    Fill,
}

/// Tab order of the mixer panel: Textual's DOM order for `ModePanel`.
pub const MIXER_STOPS: [MixerStop; 14] = [
    MixerStop::Mode,
    MixerStop::LibPolicy,
    MixerStop::Text(0),
    MixerStop::Text(1),
    MixerStop::Text(2),
    MixerStop::Text(3),
    MixerStop::Text(4),
    MixerStop::Text(5),
    MixerStop::Text(6),
    MixerStop::Text(7),
    MixerStop::Text(8),
    MixerStop::Text(9),
    MixerStop::Snap,
    MixerStop::Fill,
];

/// The mixer panel's text inputs, in the Python Grid order (`tui/widgets/mode_panel.py`).
pub const MIXER_FIELDS: [&str; 10] = [
    "euclid_k",
    "euclid_n",
    "lib_clusters",
    "swing",
    "fill_gain_db",
    "streams_spec",
    "pattern_spec",
    "cycle_beats",
    "pattern_rot",
    "accents_spec",
];
/// The option one step from `current` in `options`, wrapping at either end as Python's Textual Select does
/// (Down past the last option goes to the first, Up before the first goes to the last).
fn step_option(options: &[&str], current: &str, step: isize) -> String {
    let i = options.iter().position(|o| *o == current).unwrap_or(0) as isize;
    let j = (i + step).rem_euclid(options.len() as isize) as usize;
    options[j].to_string()
}

/// A Textual Select over `options`, driven by the keys: a closed select opens on Down, Up, Enter or Space with the
/// highlight on the current value; an open one moves the highlight on Up or Down (wrapping) and takes it on Enter
/// or Space. Picks stay in `value` only once selected.
fn select_key(
    highlight: &mut Option<String>,
    value: &mut String,
    options: &[&str],
    code: KeyCode,
    step: isize,
) {
    match (highlight.clone(), code) {
        (None, KeyCode::Down | KeyCode::Up | KeyCode::Enter | KeyCode::Char(' ')) => {
            *highlight = Some(value.clone());
        }
        (Some(h), KeyCode::Down | KeyCode::Up) => {
            *highlight = Some(step_option(options, &h, step));
        }
        (Some(h), KeyCode::Enter | KeyCode::Char(' ')) => {
            *value = h;
            *highlight = None;
        }
        _ => {}
    }
}

/// Index of `sample_length` in `PARAMS_FIELDS`: the one field that resolves `/N` and `*N` on Enter.
pub const SAMPLE_LENGTH: usize = 3;

/// The screen on top of the stack. `Main` is the base screen; `Help` is the modal `?` / F1 overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Help,
    /// The last crash record (Ctrl+T), its text in `App::crash_text`.
    Crash,
}

/// Where typed text goes. `Panel` is one of the numbered panels (`'1'`..`'6'`, `'o'`); `Amc` is the amc bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Panel(char),
    Amc,
}

/// The source-panel stops that Tab passes, in Python's order, before Source B. The REC button and the device
/// picker take no typed text; their own keys (Enter, Space, the picker's arrows) are not ported yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStop {
    Input,
    RecordButton,
    RecordDevice,
}

/// Checks one amc line (the CLI's grammar, injected by the caller because gk-tui cannot depend on gk-cli).
/// `Ok` carries a short status for the amc bar; `Err` carries the reason the line was refused.
pub type AmcParser = fn(&str) -> Result<String, String>;

/// Python `tui/amc.py` `is_series`: true when any token is bracketed, or is a malformed bracket (which the bar
/// also sends to the series field, as Python does, rather than applying it).
pub fn is_series(text: &str) -> bool {
    text.split_whitespace()
        .any(|tok| match gk_series::parse_series_token(tok) {
            Ok(Some(_)) | Err(_) => true,
            Ok(None) => false,
        })
}

fn no_parser(_: &str) -> Result<String, String> {
    Err("no amc parser is wired into this TUI".to_string())
}

/// Renders one grind through the CLI's engine (the caller's, injected because gk-cli depends on gk-tui): the
/// source path, the amc words, the output directory, and the series label of one combination (`None` for a
/// plain grind), which names the output file as Python's `name_suffix` does. `Ok` carries the written file,
/// `Err` the reason.
pub type RenderRunner = fn(&str, &[String], &str, Option<&str>, bool) -> Result<String, String>;

/// Runs one Script line from the Run panel through the CLI's script engine (injected for the same reason as
/// `RenderRunner`): the script text, the loaded source path and the output directory. `Ok` carries the written
/// file and the notes the run produced (dropped statements, unapplied speed, ...), which the Run log shows;
/// `Err` the reason.
pub type ScriptRunner = fn(&str, &str, &str) -> Result<(String, Vec<String>), String>;

fn no_script_runner(_: &str, _: &str, _: &str) -> Result<(String, Vec<String>), String> {
    Err("no script engine is wired into this TUI".to_string())
}

/// A series on a worker thread: the log lines it sends, in order. The worker drops its sender when the series ends
/// (done, or stopped by a failed render), which is how `poll_series` knows it is over.
pub struct SeriesRun {
    events: std::sync::mpsc::Receiver<SeriesEvent>,
}

/// What the series worker sends: log lines in order, then once at the end the last path it rendered (Python
/// `_run_series` returns `last_path_holder["path"]`, which is the last successful render even after a failure).
pub enum SeriesEvent {
    Line(String),
    Finished(Option<String>),
}

/// The worker's body: one render per job, in order. A failed render logs its reason and stops the series.
/// Ends with `Finished` carrying the last path that rendered, if any.
fn render_series(
    renderer: RenderRunner,
    source: &str,
    output_dir: &str,
    jobs: &[(Vec<String>, String)],
    wav_export: bool,
    events: &std::sync::mpsc::Sender<SeriesEvent>,
) {
    let n = jobs.len();
    let mut last = None;
    for (i, (tokens, label)) in jobs.iter().enumerate() {
        let _ = events.send(SeriesEvent::Line(format!("[{}/{n}] {label}", i + 1)));
        match renderer(source, tokens, output_dir, Some(label), wav_export) {
            Ok(path) => {
                let _ = events.send(SeriesEvent::Line(format!("[{}/{n}] done → {path}", i + 1)));
                last = Some(path);
            }
            Err(reason) => {
                let _ = events.send(SeriesEvent::Line(format!("Run failed: {reason}")));
                break;
            }
        }
    }
    let _ = events.send(SeriesEvent::Finished(last));
}

struct UxnJob {
    rom: Vec<u8>,
    session: SessionState,
    ticks: Vec<i64>,
    closed_loop: bool,
    source: String,
    output_dir: String,
}

fn render_uxn(
    renderer: RenderRunner,
    job: &UxnJob,
    wav_export: bool,
    events: &std::sync::mpsc::Sender<SeriesEvent>,
) {
    let say = |line: String| {
        let _ = events.send(SeriesEvent::Line(line));
    };
    let feedback = if job.closed_loop {
        gk_feedback::uxn_feedback::feedback_bytes_of_file(&job.source, &job.ticks)
            .map_err(|e| e.to_string())
    } else {
        Ok(vec![0; job.ticks.len()])
    };
    let lines = feedback.and_then(|f| {
        gk_uxn::param_lines_with_feedback(&job.rom, &job.ticks, &f).map_err(|e| format!("{e:?}"))
    });
    match lines {
        Err(e) => say(format!("Uxn run failed: {e}")),
        Ok(lines) => {
            let n = lines.len();
            let mut failed = false;
            for (i, line) in lines.iter().enumerate() {
                let mode = mode_token(line).unwrap_or_else(|| "?".to_string());
                say(format!("[tick {}/{n} · m {mode}] {line}", i + 1));
                let mut tokens = run_panel::uxn_preseed_tokens(&job.session, &mode);
                tokens.extend(line.split_whitespace().map(str::to_string));
                let label = format!("tick{i}");
                if let Err(e) = renderer(
                    &job.source,
                    &tokens,
                    &job.output_dir,
                    Some(&label),
                    wav_export,
                ) {
                    say(format!("Uxn run failed: {e}"));
                    failed = true;
                    break;
                }
            }
            if !failed {
                say(format!("Uxn: {n} tick(s) complete"));
            }
        }
    }
    let _ = events.send(SeriesEvent::Finished(None));
}

/// The ROM check the Run gate asks for a non-blank path: a plain file test.
fn rom_is_file(path: &str) -> bool {
    std::path::Path::new(path).is_file()
}

fn no_renderer(_: &str, _: &[String], _: &str, _: Option<&str>, _: bool) -> Result<String, String> {
    Err("no render engine is wired into this TUI".to_string())
}

/// Loads a local source file on Enter in the source panel (the caller's decoder, injected because gk-tui does not
/// depend on gk-audio). `Ok` carries a short summary for the status line and the source's base grain length in ms
/// (Python: the beat period, else the navigation step); `Err` carries why the file did not load.
pub type SourceLoader = fn(&str) -> Result<(String, i64), String>;

/// Downloads the audio of a YouTube URL into a directory and returns the file (`gk_youtube::download_native`, wired
/// by `run.rs`). Unwired, a URL says so.
pub type SourceDownloader = fn(&str, &std::path::Path) -> Result<PathBuf, String>;

fn no_downloader(_: &str, _: &std::path::Path) -> Result<PathBuf, String> {
    Err("no YouTube downloader is wired into this TUI".to_string())
}

/// The status line while a URL downloads on its worker thread.
pub const DOWNLOADING: &str = "Downloading the audio of this URL…";
/// The status line for a loaded source with no beat (Python `SourcePanel._finish`): a loader returns exactly this
/// text as its summary, and the status shows it without the "✓ Loaded:" tick.
pub const NOT_LATCHED: &str = "Loaded, but 0 beats — source too steady/silent to latch a pulse";
/// The status while a local file is read on a worker thread (Python `load()` shows "Loading…").
pub const LOADING: &str = "Loading…";

fn no_loader(_: &str) -> Result<(String, i64), String> {
    Err("no source loader is wired into this TUI".to_string())
}

/// A search running on its worker thread (Python `SourcePanel` worker).
pub struct LiveSource {
    events: std::sync::mpsc::Receiver<SourceEvent>,
}

/// What a source worker reports back.
enum SourceEvent {
    Searched(String, Result<Vec<gk_youtube::Ranked>, String>),
    Downloaded(Result<PathBuf, String>),
    Loaded(String, Result<(String, i64), String>),
}

/// A RECORD take on a worker thread: the stop flag the second press sets, and the worker's answer (the file and its
/// measurement, or the reason it failed).
pub struct LiveTake {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    done: std::sync::mpsc::Receiver<Result<(std::path::PathBuf, gk_capture::Measurement), String>>,
}

/// Python `stop_record` has no length: the take ends on the second press. The recorder wants a cap, so it is an hour.
const OPEN_TAKE_SECONDS: f64 = 3600.0;

/// The worker's body: plan the take on the same 44.1 kHz mono the CLI records, then record until the flag is set.
fn run_take(
    dir: &std::path::Path,
    path: std::path::PathBuf,
    stop: &std::sync::atomic::AtomicBool,
    which: fn(&str) -> Option<String>,
    device: Option<String>,
) -> Result<(std::path::PathBuf, gk_capture::Measurement), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Record failed: {e}"))?;
    let (rate, channels) = (44100, 1);
    let plan_into = |target: &std::path::Path| {
        gk_capture::plan_take(
            None,
            device.as_deref(),
            rate,
            channels,
            &target.to_string_lossy(),
            which,
            gk_capture::run_stdout,
        )
        .map_err(|e| format!("Record failed: {}", e.0))
    };
    // PRE-FLIGHT (Python `start_record`): refuse a DEAD source before the take, not after it. The probe records into a
    // scratch file that is deleted; "could not look" is not "dead" and does not refuse.
    let probe_plan = plan_into(&path.with_file_name(format!(
        "probe-{}",
        path.file_name().unwrap_or_default().to_string_lossy()
    )))?;
    let scratch = path.with_file_name(format!(
        "probe-{}",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    if let Some(p) = gk_capture::probe_take(
        probe_plan.rung.name,
        &probe_plan.argv,
        scratch,
        rate,
        channels,
    ) {
        if p.dead {
            let holders = gk_capture::who_holds_capture();
            let held = if holders.is_empty() {
                String::new()
            } else {
                let names: Vec<String> = holders
                    .iter()
                    .map(|h| {
                        let cmd = h.command.split_whitespace().next().unwrap_or("");
                        format!("{cmd}(pid {})", h.pid)
                    })
                    .collect();
                format!("; the live capture card is held by {}", names.join(", "))
            };
            let source = probe_plan
                .device
                .clone()
                .unwrap_or_else(|| "default".to_string());
            return Err(format!(
                "Record failed to start: source {source} reads digital silence (peak {}){held} — pick another input before recording",
                p.peak
            ));
        }
    }
    let plan = plan_into(&path)?;
    let m = gk_capture::record_take(
        plan.rung.name,
        &plan.argv,
        path.clone(),
        OPEN_TAKE_SECONDS,
        rate,
        channels,
        stop,
    )
    .map_err(|e| format!("Record failed: {}", e.0))?;
    Ok((path, m))
}

/// `gk_pult::record::which_on_path`, copied: gk-pult depends on this crate, so it cannot be imported here.
fn which_on_path(binary: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

pub struct App {
    pub screens: Vec<Screen>,
    pub focus: Focus,
    pub amc_line: String,
    pub quit: bool,
    /// The last action dispatched. The real run/record/info behaviour lands with its seam; until then this is
    /// what a scripted test can observe.
    pub last_action: Option<Action>,
    /// The result of the last Enter on the amc bar: what the parser said about the line.
    pub amc_status: Option<String>,
    /// Submitted amc lines, oldest first (Python `CommandBar.history`), and the one Up or Down is showing.
    /// `None` is the line being typed.
    pub amc_history: Vec<String>,
    pub amc_history_pos: Option<usize>,
    /// The source panel's input text (typed in panel 1, as Python's source Input takes it).
    pub source_text: String,
    /// The crash log Ctrl+T reads (Python `CRASH_LOG`), the record it shows, and the toast it leaves when there is none.
    pub crash_log: std::path::PathBuf,
    pub crash_text: String,
    pub crash_notice: Option<String>,
    /// What the source panel last made of an Enter: the kind of the typed source, or nothing yet.
    pub source_status: Option<String>,
    parser: AmcParser,
    loader: SourceLoader,
    renderer: RenderRunner,
    /// The Script route's engine (the CLI's, injected like the renderer): a Script line in the Run panel.
    script_runner: ScriptRunner,
    /// The path of the loaded local source (Python `cutter` source), read by Run.
    pub source_path: String,
    /// The params the session runs with (Python `state.py` defaults until a value is typed and Run applies it).
    pub params: ParamsValues,
    /// The seven params inputs as typed, in `PARAMS_FIELDS` order.
    pub params_text: [String; 7],
    /// Which params input receives typed text (Tab moves it, as Textual's focus does).
    pub params_cursor: usize,
    /// What Run made of the params: the refusal reasons, or `applied`. `None` until Run.
    pub params_status: Option<String>,
    /// The mixer knobs the session runs with (Python `SessionState` defaults until Run applies typed values).
    pub mixer: MixerValues,
    /// The mixer widgets as the user left them (selects and checkboxes); Run applies them, as Python's
    /// `apply_to_state` reads the widgets, so a change does not reach the session before Run.
    pub mixer_pick: MixerPick,
    /// The ten mixer text inputs as typed, in `MIXER_FIELDS` order.
    pub mixer_text: [String; 10],
    /// Which mixer focus stop has the focus: an index into `MIXER_STOPS`.
    pub mixer_cursor: usize,
    /// The mode select's overlay while it is open: the highlighted option. Python's Textual Select opens on
    /// Down, Up, Enter or Space and keeps the value until Enter or Space selects the highlight.
    pub mixer_mode_highlight: Option<String>,
    /// The lib policy select's overlay while it is open (the same keys as the mode select).
    pub mixer_lib_highlight: Option<String>,
    /// The session file (Python `SESSION_PATH`): restored on start, written before each grind and on quit. `None`
    /// (the model default) touches no file, so a test model never writes to disk.
    pub session_path: Option<PathBuf>,
    /// The bands panel (Ctrl+4): the tracks and the selected row. Its keys are a, d, t and b.
    pub tracks: TracksPanel,
    /// Which bands control has focus: 0 the table, 1 the low input, 2 the high input (Tab cycles them).
    pub tracks_focus: usize,
    /// The low and high band inputs as typed. Each follows the selected row when the selection moves.
    pub track_text: [String; 2],
    /// Whether a local source loaded (Python `cutter is not None`). The Run gate reads it.
    pub source_loaded: bool,
    /// The Run panel's series input as typed (Python `series_spec`); blank means one render.
    pub series_text: String,
    /// The Run panel's Script line as typed (docs/language.md "TUI script entry"): when it is not blank,
    /// Run renders it through the script engine instead of the amc tokens.
    pub script_text: String,
    /// The Run panel's four render options, in Python's order: WAV, Verbose, Self-feed, Low-mem (the checkboxes
    /// `opt_wav`, `opt_verbose`, `opt_self_feed`, `opt_low_memory` in `tui/widgets/run_panel.py`).
    pub run_options: [bool; 4],
    /// Which Run panel control has focus: 0 to 3 the options, 4 the series input (Tab cycles).
    pub run_cursor: usize,
    /// The Run panel: its log and the start gate's decisions.
    pub run: RunPanel,
    /// The Uxn panel (Ctrl+6): the two toggles, the ROM path as typed, and the ticks as typed and as parsed.
    pub uxn_enabled: bool,
    pub uxn_feedback: bool,
    pub uxn_rom_text: String,
    pub uxn_ticks: i64,
    pub uxn_ticks_text: String,
    /// Which Uxn control has focus: 0 the ROM path, 1 the ticks, 2 Drive from ROM, 3 Closed-loop, 4 Preview.
    /// Tab cycles them in the Python panel's DOM order (see `uxn_key`).
    pub uxn_cursor: usize,
    /// The Uxn panel log (Python `UxnPanel` RichLog): preview plans, appended one line at a time.
    pub uxn_plan: Vec<String>,
    /// The Outputs panel (Ctrl+O): the renders in `output_dir`, newest first. Its keys are g, Up, Down, space, s.
    pub outputs: OutputsPanel,
    /// The platform player found on PATH when the app started (`None`: no player, playback says so).
    pub player: Option<crate::player::Backend>,
    /// The directory the Outputs panel lists (Python `output_dir`, default `output`).
    pub output_dir: std::path::PathBuf,
    /// The source panel's search picker: the results of the last search and the highlight.
    pub source_picker: SourcePicker,
    /// The injected YouTube search (Python `_searcher`). Unwired, a search says so.
    pub searcher: SourceSearcher,
    /// The injected YouTube download: a URL's audio lands in `output_dir/downloads` and is then loaded as a source.
    pub downloader: SourceDownloader,
    /// The search or download in flight; one at a time.
    pub source_job: Option<LiveSource>,
    /// Source B (optional) as typed, and whether Tab has put the focus on it (Python `source2_path` input).
    pub source2_text: String,
    pub source2_focus: bool,
    /// Which source-panel widget Tab has reached before Source B: the source input, then the REC button, then the
    /// device picker (Python `source_panel.py` order: source_input, record_btn, record_device, source2_path).
    pub source_stop: SourceStop,
    /// What Enter on Source B last said (Python `_set_status` for the B input). `None` until Enter.
    pub source2_status: Option<String>,
    /// A RECORD take running on a worker thread (Python `MicRecorder`), `None` when idle.
    pub take: Option<LiveTake>,
    /// A series running on a worker thread (Python `_run_series` in its worker), `None` when idle.
    pub series: Option<SeriesRun>,
    /// How a take finds its recorder on PATH (`which_on_path`). Tests put a `None` here so no mic is touched.
    pub take_which: fn(&str) -> Option<String>,
    /// The device a take records from (Python `_rec_device`): `None` is "auto", the backend's default input.
    pub record_device: Option<String>,
    /// The devices the picker offers after auto, in the order the audio server lists them (Python `_device_options`).
    pub record_devices: fn() -> Vec<String>,
    /// The devices last listed for the picker, cached so a draw never runs the listing (`pactl`). Refreshed when Tab
    /// lands on the picker and on each Up, Down or Enter on it; the picker's option list is drawn from this.
    pub record_device_options: Vec<String>,
    /// A device listing running on a worker thread (`pactl` must not run on the UI thread), `None` when none is in
    /// flight. Its result replaces `record_device_options` when `poll_record_devices` collects it.
    pub record_devices_job: Option<std::sync::mpsc::Receiver<Vec<String>>>,
}

/// The capture devices the audio server lists right now (`gk_capture::list_devices`), by id.
fn list_capture_devices() -> Vec<String> {
    gk_capture::list_devices(which_on_path, gk_capture::run_stdout)
        .into_iter()
        .map(|d| d.id)
        .collect()
}

/// The value after the `m` key of one ROM param line (Python `describe_line(line).get("m")`): the line is read as
/// key-value pairs, and a key with no value is dropped.
fn mode_token(line: &str) -> Option<String> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.chunks_exact(2)
        .find(|pair| pair[0] == "m")
        .map(|pair| pair[1].to_string())
}

/// The mixer panel's selects and checkboxes as the widgets hold them (Python `ModePanel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixerPick {
    pub mode: String,
    pub lib_policy: String,
    pub snap: bool,
    pub fill: bool,
}

impl MixerPick {
    pub fn from_values(v: &MixerValues) -> Self {
        Self {
            mode: v.mode.clone(),
            lib_policy: v.lib_policy.clone(),
            snap: v.snap,
            fill: v.fill,
        }
    }
}

/// The mixer knobs as `tui/state.py` initialises them.
pub fn default_mixer() -> MixerValues {
    MixerValues {
        mode: "rw".to_string(),
        lib_policy: "similarity".to_string(),
        euclid_k: 3,
        euclid_n: 8,
        lib_clusters: 6,
        swing: 0.0,
        fill_gain_db: -6.0,
        streams_spec: String::new(),
        pattern_spec: String::new(),
        accents_spec: String::new(),
        cycle_beats: None,
        pattern_rot: 0,
        snap: false,
        fill: true,
    }
}

/// The params as `tui/state.py` initialises them (the TUI's `AutomixState` defaults).
pub fn default_params() -> ParamsValues {
    ParamsValues {
        speed: 1.0,
        sample_speed: 1.0,
        window_divider: 2,
        sample_length_ms: 0,
        env_pct: 8.0,
        reverse_prob: 0.0,
        seed: None,
    }
}

/// The params inputs as Python's `str(...)` shows them on a fresh session.
fn default_params_text() -> [String; 7] {
    [
        "1.0".into(),
        "1.0".into(),
        "2".into(),
        "0".into(),
        "8.0".into(),
        "0.0".into(),
        String::new(),
    ]
}

/// The three kinds of source the Python source panel tells apart on submit (`tui/widgets/source_panel.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Url,
    Path,
    Search,
}

/// Python source-panel classification: an http(s) URL, a local path or audio file name, else a YouTube search.
/// The helpers are `gk_youtube`'s, the same ones the CLI uses, so the TUI and the CLI cannot disagree.
pub fn classify_source(text: &str) -> SourceKind {
    if gk_youtube::is_url(text) {
        SourceKind::Url
    } else if gk_youtube::is_local_path(text) {
        SourceKind::Path
    } else {
        SourceKind::Search
    }
}

/// The `--tui` command line (Python `run_tui`'s arguments).
#[derive(Debug, Default)]
pub struct Launch {
    pub source: Option<String>,
    pub output_dir: std::path::PathBuf,
    pub seed: Option<i64>,
    pub low_memory: bool,
    pub uxn_rom: Option<String>,
    pub uxn_ticks: Option<i64>,
    pub uxn_feedback: bool,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            screens: vec![Screen::Main],
            focus: Focus::Panel('1'),
            amc_line: String::new(),
            quit: false,
            last_action: None,
            amc_status: None,
            amc_history: Vec::new(),
            amc_history_pos: None,
            source_text: String::new(),
            crash_log: crate::crash_log::default_crash_log_path(),
            crash_text: String::new(),
            crash_notice: None,
            source_status: None,
            parser: no_parser,
            loader: no_loader,
            renderer: no_renderer,
            script_runner: no_script_runner,
            source_path: String::new(),
            params: default_params(),
            params_text: default_params_text(),
            params_cursor: 0,
            params_status: None,
            mixer: default_mixer(),
            mixer_pick: MixerPick::from_values(&default_mixer()),
            mixer_text: mixer::text_from_values(&default_mixer()),
            mixer_cursor: 0,
            mixer_mode_highlight: None,
            mixer_lib_highlight: None,
            session_path: None,
            tracks: TracksPanel::new(crate::session::SessionState::default().tracks),
            tracks_focus: 0,
            track_text: ["0".to_string(), "15000".to_string()],
            source_loaded: false,
            series_text: String::new(),
            script_text: String::new(),
            run_options: [false; 4],
            run_cursor: 4,
            run: RunPanel::new(),
            uxn_enabled: false,
            uxn_feedback: false,
            uxn_rom_text: String::new(),
            uxn_ticks: 8,
            uxn_ticks_text: "8".to_string(),
            uxn_cursor: 0,
            uxn_plan: Vec::new(),
            outputs: OutputsPanel::new(),
            player: crate::player::detect(crate::player::on_path),
            output_dir: std::path::PathBuf::from("output"),
            take: None,
            series: None,
            take_which: which_on_path,
            record_device: None,
            record_devices: list_capture_devices,
            record_device_options: Vec::new(),
            record_devices_job: None,
            source_picker: SourcePicker::new(),
            searcher: source_picker::no_searcher,
            downloader: no_downloader,
            source_job: None,
            source2_text: String::new(),
            source2_focus: false,
            source_stop: SourceStop::Input,
            source2_status: None,
        }
    }

    /// A model whose Enter on the amc bar checks the line with `parser`.
    pub fn with_amc_parser(parser: AmcParser) -> Self {
        Self {
            parser,
            ..Self::new()
        }
    }

    /// A model wired with both the amc parser and the local source loader.
    pub fn with_wiring(parser: AmcParser, loader: SourceLoader) -> Self {
        Self {
            parser,
            loader,
            ..Self::new()
        }
    }

    /// A model wired with the parser, the loader and the render engine that Run calls.
    pub fn with_engine(parser: AmcParser, loader: SourceLoader, renderer: RenderRunner) -> Self {
        Self {
            parser,
            loader,
            renderer,
            ..Self::new()
        }
    }

    /// Wire the Script route's engine (the CLI's script runner). Kept apart from `with_engine` so a test
    /// (and the amc-only launch) never needs a script engine.
    pub fn with_script_runner(mut self, script_runner: ScriptRunner) -> Self {
        self.script_runner = script_runner;
        self
    }

    /// Enter on the amc bar (Python `on_input_submitted`): a blank line does nothing; otherwise the trimmed line joins
    /// the history, the bar clears, the line's valid tokens are written onto the session (Python `apply_amc`, so a
    /// bad token does not stop the good half), the panels are re-seeded from the session (Python
    /// `refresh_panels_from_state`) and the session is checkpointed. The bar shows the parser's verdict, or the
    /// first error the apply reported.
    pub fn apply_amc(&mut self) {
        let text = self.amc_line.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.amc_history.push(text.clone());
        self.amc_history_pos = None;
        self.amc_line.clear();
        if is_series(&text) {
            // A bracketed line is a sweep, not a value: it goes to the series field verbatim, minus a leading `amc`
            // (the series runner adds it back). Python `CommandBar.on_input_submitted`.
            self.series_text = text
                .strip_prefix("amc ")
                .unwrap_or(&text)
                .trim()
                .to_string();
            self.amc_status = None;
            return;
        }
        let verdict = (self.parser)(&text);
        let errors = self.apply_amc_line(&text);
        self.amc_status = Some(match (verdict, errors.is_empty()) {
            (Err(reason), _) => format!("error: {reason}"),
            (Ok(_), false) => format!("error: {}", errors.join("; ")),
            (Ok(status), true) => format!("ok: {status}"),
        });
    }

    /// Write one amc line onto the session the panels hold, re-seed the panels from it, and checkpoint. The typed
    /// source text is kept as typed (the loaded path is only pre-filled on restore, not on an amc line).
    fn apply_amc_line(&mut self, text: &str) -> Vec<String> {
        let mut s = self.full_session();
        let errors = crate::amc::apply_amc(&mut s, text);
        let typed_source = self.source_text.clone();
        self.restore_session(&s);
        self.source_text = typed_source;
        self.checkpoint();
        errors
    }

    /// Up on the amc bar (Python `action_history_prev`): the previous submitted line, or the newest one at first.
    pub fn amc_history_prev(&mut self) {
        if self.amc_history.is_empty() {
            return;
        }
        let pos = match self.amc_history_pos {
            None => self.amc_history.len() - 1,
            Some(p) => p.saturating_sub(1),
        };
        self.amc_history_pos = Some(pos);
        self.amc_line = self.amc_history[pos].clone();
    }

    /// Down on the amc bar (Python `action_history_next`): the next submitted line; past the newest, the bar clears.
    pub fn amc_history_next(&mut self) {
        let Some(pos) = self.amc_history_pos else {
            return;
        };
        if pos + 1 >= self.amc_history.len() {
            self.amc_history_pos = None;
            self.amc_line.clear();
            return;
        }
        self.amc_history_pos = Some(pos + 1);
        self.amc_line = self.amc_history[pos + 1].clone();
    }

    /// The screen the user sees (the top of the stack).
    pub fn top(&self) -> Screen {
        *self.screens.last().unwrap_or(&Screen::Main)
    }

    /// One key press. On the help screen only Esc, F1, `?` and `q` act (they close it, as Python's `_Modal`).
    /// Otherwise a binding runs, except that plain text keys belong to the amc bar while it has focus, as
    /// Textual's Input takes them.
    /// Control chords run from any focus, including the amc bar (see `ctrl+e` in the test below).
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.poll_take();
        self.poll_source();
        self.poll_series();
        self.poll_record_devices();
        self.crash_notice = None;
        if self.top() == Screen::Help {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::F(1) | KeyCode::Char('?' | 'q')
            ) {
                self.screens.pop();
            }
            return;
        }
        if self.top() == Screen::Crash {
            // Python `_Modal`: Escape and q close it, nothing else reaches the screen below.
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
                self.screens.pop();
            }
            return;
        }
        let plain = !key.modifiers.contains(KeyModifiers::CONTROL);
        // The bands panel's table takes the bare letters; its band inputs take typed text, as Textual's Input does.
        let bands_input = self.focus == Focus::Panel('4') && self.tracks_focus != 0;
        let text_focus = bands_input
            || matches!(
                self.focus,
                Focus::Amc
                    | Focus::Panel('1')
                    | Focus::Panel('2')
                    | Focus::Panel('3')
                    | Focus::Panel('5')
                    | Focus::Panel('6')
            );
        // Textual's Input takes Ctrl+E (cursor to end) while it has focus, so from the source input the chord
        // never reaches the amc bar (oracle golden focus_amc, owner decision 2026-12-07).
        if self.focus == Focus::Panel('1') && key.code == KeyCode::Char('e') && !plain {
            return;
        }
        if let Some(action) = keys::lookup(&key) {
            let typing = text_focus && plain && matches!(key.code, KeyCode::Char(_));
            if !typing {
                self.dispatch(action);
                return;
            }
        }
        if self.focus == Focus::Panel('4') && plain {
            self.bands_key(key.code);
            return;
        }
        if self.focus == Focus::Panel('5') && plain {
            self.run_key(key.code);
            return;
        }
        if self.focus == Focus::Panel('6') && plain {
            self.uxn_key(key.code);
            return;
        }
        if self.focus == Focus::Panel('1') && self.source2_focus {
            self.source2_key(key.code);
            return;
        }
        if self.focus == Focus::Panel('1')
            && self.source_picker.visible()
            && self.picker_key(key.code, plain)
        {
            return;
        }
        if self.focus == Focus::Panel('1') && key.code == KeyCode::Tab {
            match self.source_stop {
                SourceStop::Input => self.source_stop = SourceStop::RecordButton,
                SourceStop::RecordButton => {
                    self.source_stop = SourceStop::RecordDevice;
                    self.refresh_record_devices();
                }
                SourceStop::RecordDevice => {
                    self.source_stop = SourceStop::Input;
                    self.source2_focus = true;
                }
            }
            return;
        }
        if self.focus == Focus::Panel('1')
            && self.source_stop == SourceStop::RecordButton
            && key.code == KeyCode::Enter
        {
            self.toggle_record();
            return;
        }
        if self.focus == Focus::Panel('1')
            && self.source_stop == SourceStop::RecordDevice
            && self.take.is_none()
        {
            match key.code {
                KeyCode::Up => self.cycle_record_device(true),
                KeyCode::Down | KeyCode::Enter => self.cycle_record_device(false),
                _ => {}
            }
            return;
        }
        if self.focus == Focus::Panel('1') && self.source_stop != SourceStop::Input {
            return;
        }
        if self.focus == Focus::Panel('o') && plain {
            self.outputs_key(key.code);
            return;
        }
        if text_focus && plain {
            if self.focus == Focus::Panel('2') {
                self.params_key(key.code);
                return;
            }
            if self.focus == Focus::Panel('3') {
                self.mixer_key(key.code);
                return;
            }
            if self.focus == Focus::Amc {
                match key.code {
                    KeyCode::Up => return self.amc_history_prev(),
                    KeyCode::Down => return self.amc_history_next(),
                    _ => {}
                }
            }
            let (text, submit): (&mut String, fn(&mut App)) = if self.focus == Focus::Amc {
                (&mut self.amc_line, App::apply_amc)
            } else {
                (&mut self.source_text, App::submit_source)
            };
            match key.code {
                KeyCode::Char(c) => text.push(c),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Enter => submit(self),
                _ => {}
            }
        }
    }

    /// RECORD (Enter on the record button, ctrl+g): the first press starts a take on a worker thread, the second
    /// sets its stop flag (Python `toggle_record`). The take lands in `poll_take`.
    pub fn toggle_record(&mut self) {
        if let Some(take) = &self.take {
            take.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            self.source_status = Some("■ Stopping the take…".to_string());
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dir = self.output_dir.join("recordings");
        let path = dir.join(format!("rec-{stamp}.wav"));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, done) = std::sync::mpsc::channel();
        let flag = stop.clone();
        let which = self.take_which;
        let device = self.record_device.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run_take(&dir, path, &flag, which, device));
        });
        self.take = Some(LiveTake { stop, done });
        self.source_status = Some("● Recording… — press Enter on RECORD again to stop".to_string());
    }

    /// Up, Down or Enter on the device picker (Python `Select`): auto first, then each listed device, wrapping.
    fn cycle_record_device(&mut self, back: bool) {
        self.poll_record_devices();
        let mut options: Vec<Option<String>> = vec![None];
        self.refresh_record_devices();
        options.extend(self.record_device_options.iter().cloned().map(Some));
        let at = options
            .iter()
            .position(|o| *o == self.record_device)
            .unwrap_or(0);
        let next = if back {
            (at + options.len() - 1) % options.len()
        } else {
            (at + 1) % options.len()
        };
        self.record_device = options[next].clone();
        self.source_status = Some(format!(
            "Record device: {}",
            self.record_device
                .as_deref()
                .unwrap_or("auto (default input)")
        ));
    }

    /// Start a device listing on a worker thread; the cached `record_device_options` is replaced when
    /// `poll_record_devices` collects it. A listing already in flight is not doubled, so the picker's next key
    /// press cycles the list from the last listing that finished.
    pub fn refresh_record_devices(&mut self) {
        if self.record_devices_job.is_some() {
            return;
        }
        let list = self.record_devices;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(list());
        });
        self.record_devices_job = Some(rx);
    }

    /// Collect a finished device listing (called on every key and each loop turn).
    pub fn poll_record_devices(&mut self) {
        let Some(job) = &self.record_devices_job else {
            return;
        };
        match job.try_recv() {
            Ok(list) => {
                self.record_device_options = list;
                self.record_devices_job = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.record_devices_job = None,
        }
    }

    /// Wait until the device listing in flight (if any) has been collected. Tests only: a draw never waits.
    #[cfg(test)]
    pub fn settle_record_devices(&mut self) {
        let started = std::time::Instant::now();
        while self.record_devices_job.is_some()
            && started.elapsed() < std::time::Duration::from_secs(5)
        {
            self.poll_record_devices();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Collect a finished take (called on every key). A silent or too-short take is kept and named, not loaded;
    /// otherwise the file becomes the source, as Python `stop_record` does.
    pub fn poll_take(&mut self) {
        let Some(take) = &self.take else { return };
        let result = match take.done.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Record failed: the recorder thread ended".to_string())
            }
        };
        self.take = None;
        match result {
            Err(reason) => self.source_status = Some(reason),
            Ok((path, m)) => {
                let line = gk_capture::describe(&m, &[]);
                if m.silent || m.too_short {
                    self.source_status = Some(format!(
                        "{line} · kept at {} — type that path + Enter to grind it anyway",
                        path.display()
                    ));
                } else {
                    self.source_text = path.to_string_lossy().into_owned();
                    self.submit_source();
                }
            }
        }
    }

    /// Enter in the source panel: classify the typed source. A local file is loaded through the injected loader
    /// (Python `load()`: "Loading…", then the result or "Load failed"). A URL is downloaded and a free-text line
    /// searched on a worker thread, collected by `poll_source`.
    pub fn submit_source(&mut self) {
        if self.source_job.is_some() {
            self.source_status =
                Some("Still loading the previous source — one moment…".to_string());
            return;
        }
        let text = self.source_text.trim().to_string();
        if !matches!(classify_source(&text), SourceKind::Search) || text.is_empty() {
            self.source_picker.hide();
        }
        self.source_status = Some(match classify_source(&text) {
            _ if text.is_empty() => "empty: type a path, a URL or an artist - track".to_string(),
            SourceKind::Path => self.start_load(&text),
            SourceKind::Url => self.download_source(&text),
            SourceKind::Search => self.search_source(&text),
        });
    }

    /// Reads a local file on a worker thread (decoding a long file must not freeze the screen); `poll_source`
    /// applies the result through `finish_load`.
    fn start_load(&mut self, text: &str) -> String {
        let (tx, events) = std::sync::mpsc::channel();
        let (loader, path) = (self.loader, text.to_string());
        std::thread::spawn(move || {
            let result = loader(&path);
            let _ = tx.send(SourceEvent::Loaded(path, result));
        });
        self.source_job = Some(LiveSource { events });
        LOADING.to_string()
    }

    /// Makes a loaded local file the source (Python `on_source_panel_loaded`) and returns the status line.
    fn finish_load(&mut self, text: &str, result: Result<(String, i64), String>) -> String {
        match result {
            Ok((summary, base_ms)) => {
                // Python `on_source_panel_loaded`: the grain length starts at the source's beat.
                if base_ms > 0 {
                    self.params.sample_length_ms = base_ms;
                    self.params_text[SAMPLE_LENGTH] = base_ms.to_string();
                }
                self.source_loaded = true;
                self.source_path = text.to_string();
                // Python saves the session when a source finishes loading, so a restart recovers the path.
                self.checkpoint();
                if summary == NOT_LATCHED {
                    // Python `_finish`: a source with no beat is "Loaded, but", with no tick.
                    return NOT_LATCHED.to_string();
                }
                format!("✓ Loaded: {summary}")
            }
            Err(reason) => format!("Load failed: {reason}"),
        }
    }

    /// A URL's audio is downloaded on a worker thread into `output_dir/downloads`, then loaded as the source.
    fn download_source(&mut self, url: &str) -> String {
        let (tx, events) = std::sync::mpsc::channel();
        let (downloader, url) = (self.downloader, url.to_string());
        let dest = self.output_dir.clone();
        std::thread::spawn(move || {
            let result = downloader(&url, &dest);
            let _ = tx.send(SourceEvent::Downloaded(result));
        });
        self.source_job = Some(LiveSource { events });
        DOWNLOADING.to_string()
    }

    /// A free-text source is a YouTube search (Python `_search`), run on a worker thread.
    fn search_source(&mut self, query: &str) -> String {
        let (tx, events) = std::sync::mpsc::channel();
        let (searcher, query) = (self.searcher, query.to_string());
        let line = format!("Searching YouTube for “{query}”…");
        std::thread::spawn(move || {
            let result = searcher(&query, source_picker::PICK_N);
            let _ = tx.send(SourceEvent::Searched(query, result));
        });
        self.source_job = Some(LiveSource { events });
        line
    }

    /// Collect what the search worker has reported (called on every key and every loop pass). Search results fill
    /// the picker.
    pub fn poll_source(&mut self) {
        while let Some(job) = &self.source_job {
            let event = match job.events.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.source_job = None;
                    self.source_status = Some("Load failed: the source worker ended".to_string());
                    return;
                }
            };
            self.apply_source_event(event);
        }
    }

    /// Block until the search in flight has been applied (headless drivers and tests).
    pub fn wait_source(&mut self) {
        while let Some(job) = &self.source_job {
            match job.events.recv() {
                Ok(event) => self.apply_source_event(event),
                Err(_) => self.poll_source(),
            }
        }
    }

    fn apply_source_event(&mut self, event: SourceEvent) {
        match event {
            SourceEvent::Downloaded(result) => {
                self.source_job = None;
                self.source_status = Some(match result {
                    Ok(path) => self.start_load(&path.to_string_lossy()),
                    Err(reason) => format!("Download failed: {reason}"),
                });
            }
            SourceEvent::Loaded(path, result) => {
                self.source_job = None;
                self.source_status = Some(self.finish_load(&path, result));
            }
            SourceEvent::Searched(query, result) => {
                self.source_job = None;
                self.source_status = Some(match result {
                    Ok(results) if results.is_empty() => {
                        self.source_picker.hide();
                        source_picker::no_results_status(&query)
                    }
                    Ok(results) => {
                        self.source_picker.show(&query, results);
                        self.source_picker.results_status()
                    }
                    Err(reason) => {
                        self.source_picker.hide();
                        source_picker::failed_status(&reason)
                    }
                });
            }
        }
    }

    /// A key on the params panel: Tab moves to the next input, Enter on sample length resolves `/N` `*N` in place
    /// (Python `ParamsPanel.on_input_submitted`), and typed text and Backspace edit the input under the cursor.
    fn params_key(&mut self, code: KeyCode) {
        let text = &mut self.params_text[self.params_cursor];
        match code {
            KeyCode::Char(c) => text.push(c),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Tab => self.params_cursor = (self.params_cursor + 1) % PARAMS_FIELDS.len(),
            KeyCode::Enter if self.params_cursor == SAMPLE_LENGTH => {
                match params::resolve_length(text, self.params.sample_length_ms) {
                    Ok(v) => {
                        self.params.sample_length_ms = v;
                        *text = v.to_string();
                        self.params_status = None;
                    }
                    Err(reason) => self.params_status = Some(reason),
                }
            }
            _ => {}
        }
    }

    /// A key on the mixer panel, in Python's Grid order (`MIXER_STOPS`). Tab moves the focus. The mode and lib
    /// policy selects are Textual Selects (`select_key`). On the checkboxes Space or Enter toggles. Typed text and
    /// Backspace edit the text input under the focus.
    fn mixer_key(&mut self, code: KeyCode) {
        if code == KeyCode::Tab {
            self.mixer_cursor = (self.mixer_cursor + 1) % MIXER_STOPS.len();
            return;
        }
        let step: isize = match code {
            KeyCode::Up | KeyCode::Left => -1,
            KeyCode::Down | KeyCode::Right => 1,
            _ => 0,
        };
        let toggle = matches!(code, KeyCode::Char(' ') | KeyCode::Enter);
        match MIXER_STOPS[self.mixer_cursor] {
            MixerStop::Mode => select_key(
                &mut self.mixer_mode_highlight,
                &mut self.mixer_pick.mode,
                &mixer::MODES,
                code,
                step,
            ),
            MixerStop::LibPolicy => select_key(
                &mut self.mixer_lib_highlight,
                &mut self.mixer_pick.lib_policy,
                &mixer::LIB_POLICIES,
                code,
                step,
            ),
            MixerStop::Snap if toggle => self.mixer_pick.snap = !self.mixer_pick.snap,
            MixerStop::Fill if toggle => self.mixer_pick.fill = !self.mixer_pick.fill,
            MixerStop::Text(i) => {
                let text = &mut self.mixer_text[i];
                match code {
                    KeyCode::Char(c) => text.push(c),
                    KeyCode::Backspace => {
                        text.pop();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// A key on the Uxn panel: Tab cycles the four controls; on a toggle, Space flips it; on the ROM path and the
    /// ticks, typed text and Backspace edit the field (the ticks keep their last valid value, as Python does).
    fn uxn_key(&mut self, code: KeyCode) {
        match (self.uxn_cursor, code) {
            // Tab follows the Python panel's DOM order: Drive -> Closed-loop -> ROM -> Ticks -> Preview -> Drive.
            (_, KeyCode::Tab) => {
                self.uxn_cursor = match self.uxn_cursor {
                    2 => 3,
                    3 => 0,
                    0 => 1,
                    1 => 4,
                    _ => 2,
                }
            }
            (4, KeyCode::Enter | KeyCode::Char(' ')) => self.uxn_preview(),
            (2, KeyCode::Char(' ')) => self.uxn_enabled = !self.uxn_enabled,
            (3, KeyCode::Char(' ')) => self.uxn_feedback = !self.uxn_feedback,
            (0, KeyCode::Char(c)) => self.uxn_rom_text.push(c),
            (0, KeyCode::Backspace) => {
                self.uxn_rom_text.pop();
            }
            (1, KeyCode::Char(c)) => {
                self.uxn_ticks_text.push(c);
                self.uxn_ticks = uxn::parse_ticks(&self.uxn_ticks_text, self.uxn_ticks);
            }
            (1, KeyCode::Backspace) => {
                self.uxn_ticks_text.pop();
                self.uxn_ticks = uxn::parse_ticks(&self.uxn_ticks_text, self.uxn_ticks);
            }
            _ => {}
        }
    }

    /// The Preview plan button (Python `UxnPanel.preview` and `_preview_worker`): ticks the ROM with no render and
    /// appends the plan to the panel log. Open-loop only: closed-loop needs a measured source, which the Rust
    /// preview does not have yet, so the feedback byte is 0 as the open-loop Python preview uses.
    fn uxn_preview(&mut self) {
        let bytes = match uxn::load_rom(&self.uxn_rom_text) {
            Ok(b) => b,
            Err(msg) => {
                self.uxn_plan.push(format!("Cannot preview: {msg}"));
                return;
            }
        };
        let ticks = self.uxn_ticks.clamp(1, 64);
        let name = uxn::rom_name(&self.uxn_rom_text);
        self.uxn_plan
            .push(format!("— preview: {ticks} tick(s) from {name} —"));
        let numbers = gk_uxn::tick_numbers(ticks, 1, 0);
        // Closed loop measures each tick's feedback byte from the loaded source (Python `_preview_worker`); with no
        // source loaded there is nothing to measure, so the preview stays open loop and says so.
        let lines = if self.uxn_feedback && self.source_loaded {
            match gk_feedback::uxn_feedback::feedback_bytes_of_file(&self.source_path, &numbers) {
                Ok(feedback) => gk_uxn::param_lines_with_feedback(&bytes, &numbers, &feedback),
                Err(e) => {
                    self.uxn_plan.push(format!("Preview failed: {e}"));
                    return;
                }
            }
        } else {
            if self.uxn_feedback {
                self.uxn_plan.push(
                    "(open-loop preview — closed-loop needs a loaded source to measure)"
                        .to_string(),
                );
            }
            gk_uxn::param_lines(&bytes, &numbers)
        };
        let lines = match lines {
            Ok(lines) => lines,
            Err(e) => {
                self.uxn_plan.push(format!("Preview failed: {e:?}"));
                return;
            }
        };
        // Python marks the tick where the algorithm (the `m` token) changes, and lists the modes of the plan.
        let mut prev: Option<String> = None;
        let mut modes: Vec<String> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let mode = mode_token(line);
            let mark = if mode.is_some() && mode != prev {
                "  ← mode"
            } else {
                ""
            };
            self.uxn_plan.push(format!("[{i:2}] {line}{mark}"));
            let shown = mode.clone().unwrap_or_else(|| "?".to_string());
            if !modes.contains(&shown) {
                modes.push(shown);
            }
            prev = mode;
        }
        self.uxn_plan.push(format!(
            "— plan: {} render(s), modes: {} —",
            lines.len(),
            modes.join(" → ")
        ));
    }

    /// Ctrl+T (Python `action_open_crash_log`): the last crash block in a modal, or a notice that there is none.
    /// Any read failure counts as no log (Python re-raises other OSErrors; the TUI does not crash on them here).
    fn open_crash_log(&mut self) {
        let path = self.crash_log.display().to_string();
        match std::fs::read_to_string(&self.crash_log) {
            Err(_) => {
                self.crash_notice =
                    Some(format!("No crash log yet ({path} absent) — clean record."));
            }
            Ok(text) if text.trim().is_empty() => {
                self.crash_notice = Some("Crash log is empty — clean record.".to_string());
            }
            Ok(text) => {
                self.crash_text = crate::crash_log::last_record(&text);
                self.screens.push(Screen::Crash);
            }
        }
    }

    /// Focusing the source panel puts the focus on its input again (Python `focus_source` / Ctrl+1).
    fn reset_source_focus(&mut self) {
        self.source_stop = SourceStop::Input;
        self.source2_focus = false;
    }

    /// A key on Source B (Python `source2_path`): typed text and Backspace edit it, Tab gives the focus back to Source A,
    /// and Enter checks the path (Python `on_input_submitted`: empty clears it, a file is set, otherwise not found).
    fn source2_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char(c) => self.source2_text.push(c),
            KeyCode::Backspace => {
                self.source2_text.pop();
            }
            KeyCode::Tab => self.source2_focus = false,
            KeyCode::Enter => {
                let path = self.source2_text.trim().to_string();
                self.source2_status = Some(if path.is_empty() {
                    "Source B cleared — single-source grinding".to_string()
                } else if std::path::Path::new(&path).is_file() {
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                    format!("Source B set → {name}")
                } else {
                    format!("Source B: file not found — {path}")
                });
            }
            _ => {}
        }
    }

    /// A key while the search picker is on screen: Up and Down move the highlight, Enter loads the highlighted row (when
    /// the picker has the focus), and typing gives the focus back to the source input. Returns true when the key is used.
    fn picker_key(&mut self, code: KeyCode, plain: bool) -> bool {
        match code {
            KeyCode::Up if plain => self.source_picker.move_cursor(-1),
            KeyCode::Down if plain => self.source_picker.move_cursor(1),
            KeyCode::Enter => match self.source_picker.picked_url().map(str::to_string) {
                Some(url) => {
                    self.source_picker.hide();
                    self.source_text = url;
                    self.submit_source();
                }
                None => return false,
            },
            KeyCode::Char(_) if plain => {
                self.source_picker.focused = false;
                return false;
            }
            _ => return false,
        }
        true
    }

    /// Rescan the output directory into the Outputs panel (Python `refresh_list`, the `g` key and the panel's mount).
    pub fn refresh_outputs(&mut self) {
        self.outputs.refresh(outputs::scan(&self.output_dir));
    }

    /// A key on the Outputs panel: g rescans, Up and Down move the selection, space plays the selected file, s stops
    /// it, and `.` and `,` say seeking is not wired yet (see `outputs`).
    fn outputs_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('g') => self.refresh_outputs(),
            KeyCode::Up => self
                .outputs
                .move_cursor(self.outputs.cursor().unwrap_or(0).saturating_sub(1)),
            KeyCode::Down => self
                .outputs
                .move_cursor(self.outputs.cursor().map_or(0, |i| i + 1)),
            KeyCode::Char(' ') => {
                let dir = self.output_dir.clone();
                self.outputs.space(&dir, self.player, player::spawn)
            }
            KeyCode::Char('s') => self.outputs.stop(),
            KeyCode::Char('.') | KeyCode::Char(',') => {
                self.outputs.note = outputs::SEEK_NOTE.to_string()
            }
            _ => {}
        }
    }

    /// A key on the Run panel. Tab cycles the four options, the series input (4) and the Script line (5). On
    /// an option, Space or Enter toggles it (Python Checkbox). On an input, typed text and Backspace edit it.
    fn run_key(&mut self, code: KeyCode) {
        if code == KeyCode::Tab {
            self.run_cursor = (self.run_cursor + 1) % 6;
            return;
        }
        match self.run_cursor {
            4 => self.line_key(code, |s| &mut s.series_text),
            5 => self.line_key(code, |s| &mut s.script_text),
            _ => {
                if matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                    self.run_options[self.run_cursor] = !self.run_options[self.run_cursor];
                }
            }
        }
    }

    /// Typed text and Backspace on one Run panel input.
    fn line_key(&mut self, code: KeyCode, field: impl FnOnce(&mut Self) -> &mut String) {
        let text = field(self);
        match code {
            KeyCode::Char(c) => text.push(c),
            KeyCode::Backspace => {
                text.pop();
            }
            _ => {}
        }
    }

    /// A key on the bands panel. On the table: a, d, t and b edit the rows, Up and Down move the selection (the
    /// low and high inputs follow it), and Tab moves to the low input. On a band input: typed text edits it, Tab
    /// cycles, and Enter sets the band on the selected row (Python `_apply_edit`).
    fn bands_key(&mut self, code: KeyCode) {
        if self.tracks_focus == 0 {
            match code {
                KeyCode::Char('a') => self.tracks.add_track(),
                KeyCode::Char('d') => self.tracks.remove_selected(),
                KeyCode::Char('t') => self.tracks.toggle_selected_source(),
                KeyCode::Char('b') => self.tracks.toggle_selected_bypass(),
                KeyCode::Up => self.move_track_cursor(self.tracks.cursor().saturating_sub(1)),
                KeyCode::Down => self.move_track_cursor(self.tracks.cursor() + 1),
                KeyCode::Tab => self.tracks_focus = 1,
                _ => {}
            }
            return;
        }
        // Focus 1 is low, 2 is high, 3 is the Set button (Python `#track_set`): Tab cycles 0..=3.
        if self.tracks_focus == 3 {
            match code {
                KeyCode::Tab => self.tracks_focus = 0,
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let [low, high] = self.track_text.clone();
                    self.tracks.apply_edit(&low, &high);
                }
                _ => {}
            }
            return;
        }
        let text = &mut self.track_text[self.tracks_focus - 1];
        match code {
            KeyCode::Char(c) => text.push(c),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Tab => self.tracks_focus = (self.tracks_focus + 1) % 4,
            KeyCode::Enter => {
                let [low, high] = self.track_text.clone();
                self.tracks.apply_edit(&low, &high);
            }
            _ => {}
        }
    }

    /// Move the bands selection and show the selected row's band in the inputs (Python `_sync_inputs_to_cursor`).
    fn move_track_cursor(&mut self, row: usize) {
        self.tracks.move_cursor(row);
        if let Some(t) = self.tracks.tracks().get(self.tracks.cursor()) {
            self.track_text = [t.low.to_string(), t.high.to_string()];
        }
    }

    /// Run (Ctrl+R): apply the params and then the mixer inputs to the session, as Python `action_run` does first.
    /// Both panels apply every field that validates, and the reasons for the rest are kept for the panel to show.
    /// The grind itself is a later slice.
    pub fn apply_params(&mut self) -> bool {
        let fields = ParamsFields {
            speed: &self.params_text[0],
            sample_speed: &self.params_text[1],
            window_divider: &self.params_text[2],
            sample_length: &self.params_text[3],
            env_pct: &self.params_text[4],
            reverse_prob: &self.params_text[5],
            seed: &self.params_text[6],
        };
        let mut errors = params::apply(&mut self.params, &fields);
        let t = &self.mixer_text;
        let mode = self.mixer_pick.mode.clone();
        let lib_policy = self.mixer_pick.lib_policy.clone();
        let (snap, fill) = (self.mixer_pick.snap, self.mixer_pick.fill);
        errors.extend(mixer::apply(
            &mut self.mixer,
            &MixerFields {
                mode: &mode,
                lib_policy: &lib_policy,
                euclid_k: &t[0],
                euclid_n: &t[1],
                lib_clusters: &t[2],
                swing: &t[3],
                fill_gain_db: &t[4],
                streams_spec: &t[5],
                pattern_spec: &t[6],
                accents_spec: &t[9],
                cycle_beats: &t[7],
                pattern_rot: &t[8],
                snap,
                fill,
            },
        ));
        let all_applied = errors.is_empty();
        self.params_status = Some(if all_applied {
            "applied".to_string()
        } else {
            errors.join("; ")
        });
        all_applied
    }

    /// Python `refresh_from_state`: re-seed the seven inputs from the params the session holds, so the panel
    /// never shows numbers that Run would not render.
    pub fn refresh_params_text(&mut self) {
        self.params_text = params::text_from_values(&self.params);
    }

    /// Ctrl+R, as Python `action_run`: apply the params and the mixer, then the Run panel's start gate. A passed gate
    /// renders one WAV through the injected engine (the CLI's own binary), and the log says where it went. Series
    /// runs and the Uxn control are not rendered yet; the log says so instead of rendering something else.
    pub fn run_grind(&mut self) {
        // Python `action_run` returns before saving when any param or mixer field is rejected: the session file
        // stays as it was, and nothing starts. The reasons stay in `params_status` for the panel.
        if !self.apply_params() {
            return;
        }
        self.checkpoint();
        // A second Ctrl+R during a series is refused before the Run panel logs its start, so the refusal is the only
        // line it adds (a start logged first put a second "Running..." between the worker's lines).
        if self.series.is_some() {
            self.run
                .log
                .push("A series is already running: wait for it to finish.".to_string());
            return;
        }
        // The whole session, mixer fields included: Python action_run renders from the full state.
        let session = self.full_session();
        if let Start::Refused = self.run.start(&session, rom_is_file) {
            return;
        }
        if session.uxn_enabled {
            self.run_uxn(&session);
            return;
        }
        // The Script line, when not blank, runs through the script engine instead of the amc tokens
        // (docs/language.md "TUI script entry"); the series spec and the Uxn controls stay their own routes.
        let script = self.script_text.trim().to_string();
        if !script.is_empty() && !session.uxn_enabled && session.series_spec.trim().is_empty() {
            self.run_script(&script, &session.output_dir);
            return;
        }
        let tokens = match run_panel::amc_tokens(&session) {
            Ok(tokens) => tokens,
            Err(reason) => {
                self.run.log.push(format!("Run failed: {reason}"));
                return;
            }
        };
        if !session.series_spec.trim().is_empty() {
            self.run_series(&session, &tokens);
            return;
        }
        match (self.renderer)(
            &self.source_path,
            &tokens,
            &session.output_dir,
            None,
            session.wav_export,
        ) {
            Ok(path) => {
                self.run.log.push(format!("Done: {path}"));
                self.finish_grind(path);
            }
            Err(reason) => self.run.log.push(format!("Run failed: {reason}")),
        }
    }

    /// Python `_run_uxn`: one render per ROM tick, the panel settings the ROM does not emit seeded first and the
    /// ROM's line last so it wins. Runs on the series worker; nothing is self-fed, as in Python.
    fn run_uxn(&mut self, session: &SessionState) {
        let rom = match uxn::load_rom(&session.uxn_rom_path) {
            Ok(rom) => rom,
            Err(msg) => {
                self.run.log.push(format!("Uxn run failed: {msg}"));
                return;
            }
        };
        if session.tracks.iter().any(|t| t.source2) || !session.source2_path.trim().is_empty() {
            self.run.log.push(
                "Uxn mode: ROM owns the bands — per-track A/B tags and Source B don't apply \
                 (env/rv/euclid/pattern/poly/lib/snap/swing/seed do)"
                    .to_string(),
            );
        }
        self.run.log.push(format!(
            "Uxn: driving {} tick(s) from {}{}...",
            session.uxn_ticks.max(1),
            uxn::rom_name(&session.uxn_rom_path),
            if session.uxn_feedback {
                " (closed-loop)"
            } else {
                ""
            }
        ));
        let job = UxnJob {
            rom,
            session: session.clone(),
            ticks: gk_uxn::tick_numbers(session.uxn_ticks.max(1), 1, 0),
            closed_loop: session.uxn_feedback,
            source: self.source_path.clone(),
            output_dir: session.output_dir.clone(),
        };
        let (tx, events) = std::sync::mpsc::channel();
        let renderer = self.renderer;
        let wav_export = session.wav_export;
        std::thread::spawn(move || render_uxn(renderer, &job, wav_export, &tx));
        self.series = Some(SeriesRun { events });
    }

    /// Python `_run_series`: expand the series spec and render one grind per combination. Each render takes the
    /// session's base tokens and then the combination's tokens, so the combination wins where they overlap, as
    /// Python's clone-and-apply does. The live session is not changed. A failed render stops the series. The renders
    /// run on a worker thread; their log lines land in `poll_series`, so the event loop keeps drawing meanwhile.
    fn run_series(&mut self, session: &SessionState, base: &[String]) {
        let mut tokens = vec!["amc".to_string()];
        tokens.extend(session.series_spec.split_whitespace().map(str::to_string));
        let combos = match gk_series::expand_amc_series(&tokens) {
            Ok(combos) => combos,
            Err(e) => {
                self.run.log.push(format!("Series error: {e}"));
                return;
            }
        };
        let jobs: Vec<(Vec<String>, String)> = combos
            .iter()
            .map(|combo| {
                let mut full = base.to_vec();
                full.extend(combo[1..].iter().cloned());
                (full, gk_series::describe_combination(&combo[1..]))
            })
            .collect();
        let (tx, events) = std::sync::mpsc::channel();
        let renderer = self.renderer;
        let source = self.source_path.clone();
        let output_dir = session.output_dir.clone();
        let wav_export = session.wav_export;
        std::thread::spawn(move || {
            render_series(renderer, &source, &output_dir, &jobs, wav_export, &tx);
        });
        self.series = Some(SeriesRun { events });
    }

    /// Render one Script line through the injected engine on the series worker, so the event loop keeps
    /// drawing; the notes and the render error land in the Run log through `poll_series`.
    fn run_script(&mut self, script: &str, output_dir: &str) {
        if self.source_path.is_empty() {
            self.run
                .log
                .push("Script needs a loaded source: load one first.".to_string());
            return;
        }
        self.run.log.push(format!("Script: {script}"));
        let runner = self.script_runner;
        let source = self.source_path.clone();
        let script = script.to_string();
        let output_dir = output_dir.to_string();
        let (tx, events) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = runner(&script, &source, &output_dir);
            let last = match result {
                Ok((path, notes)) => {
                    for note in notes {
                        let _ = tx.send(SeriesEvent::Line(format!("note: {note}")));
                    }
                    let _ = tx.send(SeriesEvent::Line(format!("Done: {path}")));
                    Some(path)
                }
                Err(reason) => {
                    let _ = tx.send(SeriesEvent::Line(format!("Run failed: {reason}")));
                    None
                }
            };
            let _ = tx.send(SeriesEvent::Finished(last));
        });
        self.series = Some(SeriesRun { events });
    }

    /// Move the series' log lines into the run log, in the order the worker sent them. Called on every key and
    /// every pass of the event loop, as `poll_take` is for RECORD. A finished series is cleared; with Self-feed on
    /// its last rendered path becomes the next source, as Python's `on_worker_state_changed` → `_on_finished` does.
    pub fn poll_series(&mut self) {
        let Some(series) = &self.series else { return };
        let mut finished = None;
        loop {
            match series.events.try_recv() {
                Ok(SeriesEvent::Line(line)) => self.run.log.push(line),
                Ok(SeriesEvent::Finished(last)) => {
                    finished = Some(last);
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = Some(None);
                    break;
                }
            }
        }
        if let Some(last) = finished {
            self.series = None;
            if let Some(path) = last {
                self.finish_grind(path);
            }
        }
    }

    /// Python `on_run_panel_finished` + `_self_feed_from`: with Self-feed on, a finished grind becomes the next
    /// source, loaded through the same path as typing it into Source.
    fn finish_grind(&mut self, path: String) {
        if self.run_options[2] {
            let name = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            self.run
                .log
                .push(format!("Self-feed → reloading {name} as source…"));
            self.source_text = path;
            self.submit_source();
        }
    }

    /// Python `SessionState` restore on start: the params, bands, mixer, series, Uxn fields, and the source path
    /// pre-filled in the input (not loaded: a crash during a grind of that source may want it edited first).
    pub fn restore_session(&mut self, s: &SessionState) {
        self.params = ParamsValues {
            speed: s.speed,
            sample_speed: s.sample_speed,
            window_divider: s.window_divider,
            sample_length_ms: s.sample_length_ms,
            env_pct: s.env_pct,
            reverse_prob: s.reverse_prob,
            seed: s.seed.as_i64(),
        };
        self.params_text = params::text_from_values(&self.params);
        self.tracks = TracksPanel::new(s.tracks.clone());
        self.mixer = MixerValues {
            mode: s.mode.clone(),
            lib_policy: s.lib_policy.clone(),
            euclid_k: s.euclid_k,
            euclid_n: s.euclid_n,
            lib_clusters: s.lib_clusters,
            swing: s.swing,
            fill_gain_db: s.fill_gain_db,
            streams_spec: s.streams_spec.clone(),
            pattern_spec: s.pattern_spec.clone(),
            accents_spec: s.accents_spec.clone(),
            cycle_beats: s.cycle_beats,
            pattern_rot: s.pattern_rot,
            snap: s.snap,
            fill: s.fill,
        };
        self.mixer_pick = MixerPick::from_values(&self.mixer);
        self.mixer_text = mixer::text_from_values(&self.mixer);
        self.series_text = s.series_spec.clone();
        self.run_options = [s.wav_export, s.verbose, s.self_feed, s.low_memory];
        self.uxn_enabled = s.uxn_enabled;
        self.uxn_feedback = s.uxn_feedback;
        self.uxn_rom_text = s.uxn_rom_path.clone();
        self.uxn_ticks = s.uxn_ticks;
        self.uxn_ticks_text = s.uxn_ticks.to_string();
        self.source_text = s.source_path.clone();
    }

    /// Apply the `--tui` command line over the restored session, as Python `run_tui` does: what was typed just now
    /// wins. A named source is loaded at once; a restored one only fills the input.
    pub fn apply_launch(&mut self, launch: &Launch) {
        self.output_dir = launch.output_dir.clone();
        if let Some(seed) = launch.seed {
            self.params.seed = Some(seed);
            self.params_text[6] = seed.to_string();
        }
        if launch.low_memory {
            self.run_options[3] = true;
        }
        if let Some(rom) = &launch.uxn_rom {
            self.uxn_enabled = true;
            self.uxn_rom_text = if rom == "__default__" {
                String::new()
            } else {
                rom.clone()
            };
        }
        if let Some(ticks) = launch.uxn_ticks {
            self.uxn_ticks = ticks;
            self.uxn_ticks_text = ticks.to_string();
        }
        if launch.uxn_feedback {
            self.uxn_feedback = true;
        }
        if let Some(source) = &launch.source {
            self.source_text = source.clone();
            self.submit_source();
        }
    }

    /// Python `SessionState.save()` at the checkpoints (before each grind, on quit): the panels' values, the applied
    /// mixer values and the loaded source path. Best-effort, as `save` is: a failed write never stops the TUI.
    pub fn checkpoint(&self) {
        let Some(path) = &self.session_path else {
            return;
        };
        self.full_session().save(path);
    }

    /// Every field of the session the panels and the loaded source hold: `session_view` plus the mixer knobs
    /// `session_view` leaves out. The checkpoint and the amc bar both build it, so neither loses a field.
    pub fn full_session(&self) -> SessionState {
        let mut s = self.session_view();
        s.source_path = self.source_path.clone();
        s.lib_policy = self.mixer.lib_policy.clone();
        s.euclid_k = self.mixer.euclid_k;
        s.euclid_n = self.mixer.euclid_n;
        s.lib_clusters = self.mixer.lib_clusters;
        s.swing = self.mixer.swing;
        s.fill_gain_db = self.mixer.fill_gain_db;
        s.streams_spec = self.mixer.streams_spec.clone();
        s.pattern_spec = self.mixer.pattern_spec.clone();
        s.accents_spec = self.mixer.accents_spec.clone();
        s.cycle_beats = self.mixer.cycle_beats;
        s.pattern_rot = self.mixer.pattern_rot;
        s.snap = self.mixer.snap;
        s.fill = self.mixer.fill;
        s
    }

    /// The session the Run gate reads, built from the panels' values.
    pub fn session_view(&self) -> SessionState {
        SessionState {
            loaded: self.source_loaded,
            speed: self.params.speed,
            sample_speed: self.params.sample_speed,
            window_divider: self.params.window_divider,
            sample_length_ms: self.params.sample_length_ms,
            tracks: self.tracks.tracks().to_vec(),
            uxn_enabled: self.uxn_enabled,
            uxn_feedback: self.uxn_feedback,
            uxn_rom_path: self.uxn_rom_text.clone(),
            uxn_ticks: self.uxn_ticks,
            mode: self.mixer.mode.clone(),
            series_spec: self.series_text.clone(),
            wav_export: self.run_options[0],
            verbose: self.run_options[1],
            self_feed: self.run_options[2],
            low_memory: self.run_options[3],
            env_pct: self.params.env_pct,
            reverse_prob: self.params.reverse_prob,
            output_dir: self.output_dir.to_string_lossy().into_owned(),
            seed: match self.params.seed {
                Some(n) => serde_json::Value::from(n),
                None => serde_json::Value::Null,
            },
            ..SessionState::default()
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        self.last_action = Some(action);
        match action {
            Action::FocusAmc => self.focus = Focus::Amc,
            Action::FocusSource => {
                self.focus = Focus::Panel('1');
                self.reset_source_focus();
            }
            Action::FocusPanel(c) => {
                self.focus = Focus::Panel(c);
                if c == '1' {
                    self.reset_source_focus();
                }
            }
            Action::Help => self.screens.push(Screen::Help),
            Action::Quit => self.quit = true,
            Action::Run => self.run_grind(),
            Action::OpenCrashLog => self.open_crash_log(),
            Action::Record => self.toggle_record(),
            Action::Info => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }
    fn ch(c: char) -> KeyEvent {
        press(KeyCode::Char(c), KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        press(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    /// Opening the picker starts the device listing on a worker thread: a slow listing (`pactl`) does not hold the
    /// key press, and the list arrives when it is collected.
    #[test]
    fn a_slow_device_listing_does_not_hold_the_picker_key() {
        fn slow_listing() -> Vec<String> {
            std::thread::sleep(std::time::Duration::from_millis(400));
            vec!["mic-a".to_string()]
        }
        let mut app = App::new();
        app.record_devices = slow_listing;
        app.focus = Focus::Panel('1');
        app.source_stop = SourceStop::RecordButton;
        let started = std::time::Instant::now();
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert!(
            started.elapsed() < std::time::Duration::from_millis(200),
            "Tab does not wait for the listing"
        );
        assert!(app.record_device_options.is_empty(), "nothing cached yet");
        app.settle_record_devices();
        assert_eq!(app.record_device_options, vec!["mic-a".to_string()]);
    }

    /// The device picker starts on auto (no device named), then Down walks each listed device and wraps to auto;
    /// Up walks back. The chosen device is what the next take records from (`record_device`).
    #[test]
    fn the_device_picker_cycles_auto_then_each_listed_device() {
        let mut app = App::new();
        app.record_devices = || vec!["mic-a".to_string(), "monitor-b".to_string()];
        app.focus = Focus::Panel('1');
        app.source_stop = SourceStop::RecordDevice;
        assert_eq!(app.record_device, None, "the picker starts on auto");
        app.refresh_record_devices();
        app.settle_record_devices();
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.settle_record_devices();
        assert_eq!(app.record_device.as_deref(), Some("mic-a"));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.settle_record_devices();
        assert_eq!(app.record_device.as_deref(), Some("monitor-b"));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.settle_record_devices();
        assert_eq!(
            app.record_device, None,
            "Down past the last device wraps to auto"
        );
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        app.settle_record_devices();
        assert_eq!(
            app.record_device.as_deref(),
            Some("monitor-b"),
            "Up walks back"
        );
        assert_eq!(
            app.source_status.as_deref(),
            Some("Record device: monitor-b")
        );
    }

    /// Enter on the RECORD button starts a take, the second Enter sets its stop flag, and the worker's answer lands
    /// in the status. No recorder is on PATH here (`take_which` is `None`), so the take fails with a named reason,
    /// which is the wiring this test is for. On macOS and Windows the native rung still plans and probes the default
    /// input before it gives up, so the reason may be the dead-source refusal ("Record failed to start: ...") rather
    /// than the planning failure ("Record failed: ..."); both are named failures.
    #[test]
    fn enter_on_the_record_button_starts_a_take_and_reports_its_outcome() {
        let mut app = App::new();
        app.take_which = |_| None;
        app.output_dir = std::env::temp_dir().join(format!("gk-tui-record-{}", std::process::id()));
        app.source_stop = SourceStop::RecordButton;
        app.focus = Focus::Panel('1');
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.take.is_some(), "Enter on RECORD must start a take");
        assert!(app
            .source_status
            .as_deref()
            .is_some_and(|s| s.starts_with("● Recording")));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        let started = std::time::Instant::now();
        while app.take.is_some() && started.elapsed() < std::time::Duration::from_secs(10) {
            app.poll_take();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.take.is_none(), "the worker must hand its answer back");
        assert!(
            app.source_status
                .as_deref()
                .is_some_and(|s| s.starts_with("Record failed")),
            "a take with no recorder must name the failure, not stay silent: {:?}",
            app.source_status
        );
    }

    /// The dead-source refusal: a recorder stub that writes a silent WAV is probed before the take, the take never
    /// starts (no `rec-*.wav`), and the status names the source, its peak and the refusal. The stub is found through
    /// `take_which`, so PATH is not touched; it copies a silent WAV onto its last argument and then sleeps.
    // Not on macOS or Windows: there `plan_take` returns the native rung before it asks `which` (owner order #705),
    // so a named stub is never consulted and the probe reads the machine's default input instead.
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "windows"))))]
    fn silent_stub_which(name: &str) -> Option<String> {
        (name == "pw-record").then(|| {
            std::env::temp_dir()
                .join(format!("gk-tui-preflight-{}", std::process::id()))
                .join("pw-record")
                .to_string_lossy()
                .into_owned()
        })
    }

    // Unix only, and not macOS: the stub is a shell script and is chmod'ed through std::os::unix. macOS CI failed
    // here because the native rung ignores the stub (see `silent_stub_which`).
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "windows"))))]
    #[test]
    fn record_refuses_a_dead_source_before_the_take_and_names_it() {
        let dir = std::env::temp_dir().join(format!("gk-tui-preflight-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 44100 mono 16-bit, one second of zeros: digital silence.
        let mut wav = Vec::new();
        let data: u32 = 44100 * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&(44100u32 * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        wav.resize(44 + data as usize, 0);
        let silent = dir.join("silent.wav");
        std::fs::write(&silent, &wav).unwrap();
        let stub = dir.join("pw-record");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\nfor last; do :; done\ncp '{}' \"$last\"\nexec sleep 30\n",
                silent.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut app = App::new();
        app.take_which = silent_stub_which;
        app.output_dir = dir.clone();
        app.source_stop = SourceStop::RecordButton;
        app.focus = Focus::Panel('1');
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        let started = std::time::Instant::now();
        while app.take.is_some() && started.elapsed() < std::time::Duration::from_secs(20) {
            app.poll_take();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let status = app.source_status.clone().unwrap_or_default();
        assert!(
            status.starts_with("Record failed to start: source")
                && status.contains("reads digital silence (peak 0)"),
            "a dead source must be refused by name: {status:?}"
        );
        let takes = std::fs::read_dir(dir.join("recordings"))
            .map(|d| {
                d.filter_map(|e| e.ok())
                    .filter(|e| e.file_name().to_string_lossy().starts_with("rec-"))
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(takes, 0, "the refused take must not start a recording");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_e_from_the_source_input_stays_in_the_input_as_python() {
        // Python: from the initial source Input, Ctrl+E is the Input's cursor-to-end and never reaches the amc bar.
        // Oracle golden focus_amc (owner decision 2026-12-07): the focus stays on source_input.
        let mut app = App::new();
        assert_eq!(app.focus, Focus::Panel('1'));
        app.handle_key(ctrl('e'));
        assert_eq!(app.focus, Focus::Panel('1'));
    }

    #[test]
    fn ctrl_e_focuses_the_amc_bar_from_a_non_input_panel() {
        let mut app = App::new();
        app.handle_key(ctrl('2'));
        assert_eq!(app.focus, Focus::Panel('2'));
        app.handle_key(ctrl('e'));
        assert_eq!(app.focus, Focus::Amc);
    }

    #[test]
    fn ctrl_l_from_another_panel_focuses_the_source_input() {
        // Python tui/test_keyboard_and_restore.py::test_ctrl_l_focuses_source_input: Ctrl+L (Focus source)
        // from elsewhere lands the focus on the source input, the field that takes typed text.
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        assert_eq!(app.focus, Focus::Panel('4'));
        app.handle_key(ctrl('l'));
        assert_eq!(app.focus, Focus::Panel('1'));
        assert!(
            matches!(app.source_stop, SourceStop::Input),
            "Ctrl+L must put the focus on the source input, not on the record button or device picker"
        );
        assert!(
            !app.source2_focus,
            "Ctrl+L must leave Source B, not keep its focus"
        );
    }

    #[test]
    fn typed_letters_go_to_the_amc_bar_and_not_to_quit() {
        let mut app = App::new();
        app.focus = Focus::Amc;
        for c in "m q".chars() {
            app.handle_key(ch(c));
        }
        assert_eq!(app.amc_line, "m q");
        assert!(!app.quit, "q typed into the amc bar must not quit");
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "m ");
    }

    #[test]
    fn q_quits_outside_the_text_inputs() {
        // Panel 4's table takes no text, so q quits there; panels 5 and 6 hold text inputs and type q.
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        app.handle_key(ch('q'));
        assert!(app.quit);
    }

    /// A stand-in loader: a path containing "missing" fails the way a missing file does, any other path loads.
    fn fake_loader(path: &str) -> Result<(String, i64), String> {
        if path.contains("missing") {
            Err(format!("{path}: No such file or directory"))
        } else {
            Ok(("44100 frames · 44100 Hz".to_string(), 395))
        }
    }

    #[test]
    fn the_command_line_preloads_the_source_and_its_beat_sets_the_grain_length() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        app.apply_launch(&Launch {
            source: Some("./take.wav".into()),
            output_dir: "/tmp/tout".into(),
            seed: Some(5),
            ..Launch::default()
        });
        app.wait_source();
        assert!(app.source_loaded);
        assert_eq!(app.params.sample_length_ms, 395);
        let session = app.session_view();
        assert_eq!(session.output_dir, "/tmp/tout");
        assert_eq!(session.seed.as_i64(), Some(5));
    }

    #[test]
    fn a_local_load_runs_off_the_ui_thread_and_says_loading_first() {
        // A slow loader must not hold the Enter key: the status says "Loading…" at once, and the file is the
        // source only when the worker's result is applied.
        fn slow_loader(_: &str) -> Result<(String, i64), String> {
            std::thread::sleep(std::time::Duration::from_millis(300));
            Ok(("slow clip".to_string(), 0))
        }
        let mut app = App::with_wiring(accept_only_amc, slow_loader);
        app.source_text = "./slow.wav".to_string();
        app.submit_source();
        assert_eq!(app.source_status.as_deref(), Some(LOADING));
        assert!(!app.source_loaded);
        app.wait_source();
        assert!(app.source_loaded);
        assert_eq!(app.source_status.as_deref(), Some("✓ Loaded: slow clip"));
    }

    #[test]
    fn a_source_with_no_beat_says_loaded_but_without_tick() {
        // Python `SourcePanel._finish`: "Loaded, but 0 beats — ..." and no tick, the source still loads.
        fn steady_loader(_: &str) -> Result<(String, i64), String> {
            Ok((NOT_LATCHED.to_string(), 0))
        }
        let mut app = App::with_wiring(accept_only_amc, steady_loader);
        app.source_text = "./steady.wav".to_string();
        app.submit_source();
        app.wait_source();
        assert!(app.source_loaded);
        assert_eq!(
            app.source_status.as_deref(),
            Some("Loaded, but 0 beats — source too steady/silent to latch a pulse")
        );
    }

    #[test]
    fn typed_source_is_classified_on_enter() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        assert_eq!(app.focus, Focus::Panel('1'));
        for c in "./take.wav".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        assert_eq!(
            app.source_status.as_deref(),
            Some("✓ Loaded: 44100 frames · 44100 Hz")
        );
        assert!(!app.quit);

        for _ in 0.."./take.wav".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "https://example.org/v".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.source_status.as_deref(), Some(DOWNLOADING));
        // The unwired download finishes on its worker thread; wait for it so the next Enter is not refused as
        // "Still loading the previous source" (a race that only lost on slower runners).
        app.wait_source();

        for _ in 0.."https://example.org/v".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "miles - so what".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        assert_eq!(
            app.source_status.as_deref(),
            Some("Search failed: no YouTube search is wired into this TUI")
        );
    }

    #[test]
    fn source_b_tab_focus_checks_the_path_on_enter_and_tab_returns_to_source_a() {
        let mut app = App::new();
        // Python order: source input, REC button, device picker, then Source B.
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.source_stop, SourceStop::RecordButton);
        assert!(!app.source2_focus);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.source_stop, SourceStop::RecordDevice);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert!(app.source2_focus);
        for c in "/no/such/b.wav".chars() {
            app.handle_key(ch(c));
        }
        assert_eq!(app.source_text, "");
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source2_status.as_deref(),
            Some("Source B: file not found — /no/such/b.wav")
        );
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert!(!app.source2_focus);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert!(app.source2_focus);
        for _ in 0.."/no/such/b.wav".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        assert_eq!(app.source2_text, "");
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.source2_status.as_deref(),
            Some("Source B cleared — single-source grinding")
        );
    }

    #[test]
    fn ctrl_t_shows_the_last_crash_record_and_esc_or_q_closes_it() {
        let dir = std::env::temp_dir().join(format!("gk-tui-crash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("crash.log");
        std::fs::write(
            &log,
            "[2026-12-01T00:00:00Z] CRASH\n  recipe: old\n[2026-12-02T00:00:00Z] CRASH\n  recipe: m-rw l250\nTraceback\n",
        )
        .unwrap();
        let mut app = App::new();
        app.crash_log = log.clone();
        app.handle_key(ctrl('t'));
        assert_eq!(app.top(), Screen::Crash);
        assert_eq!(
            app.crash_text,
            "[2026-12-02T00:00:00Z] CRASH\n  recipe: m-rw l250\nTraceback"
        );
        app.handle_key(press(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Main);
        app.handle_key(ctrl('t'));
        app.handle_key(ch('q'));
        assert_eq!(
            app.top(),
            Screen::Main,
            "q closes the crash modal, not the app"
        );
        assert!(!app.quit);

        std::fs::write(&log, "  \n").unwrap();
        app.handle_key(ctrl('t'));
        assert_eq!(app.top(), Screen::Main);
        assert_eq!(
            app.crash_notice.as_deref(),
            Some("Crash log is empty — clean record.")
        );

        app.crash_log = dir.join("absent.log");
        app.handle_key(ctrl('t'));
        assert!(app
            .crash_notice
            .as_deref()
            .unwrap()
            .starts_with("No crash log yet ("));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tab_from_the_source_input_matches_the_python_golden_focus() {
        // tests/reference/tui_scenarios_golden.json: tab_once -> record_btn, tab_twice -> record_device,
        // tab_from_panel_1 (ctrl+1, tab) -> record_btn.
        let mut app = App::new();
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.source_stop, SourceStop::RecordButton);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.source_stop, SourceStop::RecordDevice);
        app.handle_key(ctrl('1'));
        assert_eq!(app.source_stop, SourceStop::Input);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.source_stop, SourceStop::RecordButton);
    }

    fn fake_search(query: &str, n: usize) -> Result<Vec<gk_youtube::Ranked>, String> {
        assert!(query.starts_with("miles"));
        assert_eq!(n, source_picker::PICK_N);
        Ok(vec![
            gk_youtube::Ranked {
                url: "https://youtu.be/so-what".to_string(),
                title: "So What".to_string(),
                channel: "Miles".to_string(),
                duration: Some(562.0),
                view_count: None,
                score: 9.0,
                rank: 1,
            },
            gk_youtube::Ranked {
                url: "https://youtu.be/blue".to_string(),
                title: "Blue in Green".to_string(),
                channel: "Miles".to_string(),
                duration: Some(330.0),
                view_count: None,
                score: 8.0,
                rank: 2,
            },
        ])
    }

    #[test]
    fn a_search_fills_the_picker_and_enter_loads_the_highlighted_url() {
        let mut app = App::new();
        app.searcher = fake_search;
        for c in "miles".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        assert!(app.source_picker.visible());
        assert_eq!(
            app.source_status.as_deref(),
            Some("2 results for “miles” — Enter loads #1 · ↑↓ to pick · retype to refine")
        );
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.source_picker.visible());
        assert_eq!(app.source_text, "https://youtu.be/blue");
        assert_eq!(app.source_status.as_deref(), Some(DOWNLOADING));
    }

    #[test]
    fn typing_gives_the_focus_back_to_the_input_and_enter_searches_again() {
        let mut app = App::new();
        app.searcher = fake_search;
        for c in "miles".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        app.handle_key(ch('x'));
        assert!(!app.source_picker.focused);
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        assert_eq!(
            app.source_status.as_deref(),
            Some("2 results for “milesx” — Enter loads #1 · ↑↓ to pick · retype to refine")
        );
    }

    #[test]
    fn a_url_downloads_then_loads_the_file_it_got() {
        fn fake_download(url: &str, dest: &std::path::Path) -> Result<PathBuf, String> {
            assert_eq!(url, "https://www.example.org/v");
            assert_eq!(dest, std::path::Path::new("output"));
            Ok(PathBuf::from("output/downloads/take.m4a"))
        }
        fn load_seen(path: &str) -> Result<(String, i64), String> {
            assert_eq!(path, "output/downloads/take.m4a");
            Ok(("44100 frames · 44100 Hz".to_string(), 500))
        }
        let mut app = App::with_wiring(accept_only_amc, load_seen);
        app.downloader = fake_download;
        app.source_text = "https://www.example.org/v".to_string();
        app.submit_source();
        assert_eq!(app.source_status.as_deref(), Some(DOWNLOADING));
        app.wait_source();
        assert!(app.source_job.is_none());
        assert!(app.source_loaded);
        assert_eq!(app.source_path, "output/downloads/take.m4a");
        assert_eq!(app.params.sample_length_ms, 500);
        assert_eq!(
            app.source_status.as_deref(),
            Some("✓ Loaded: 44100 frames · 44100 Hz")
        );
    }

    #[test]
    fn an_unwired_or_failed_download_is_reported_and_nothing_loads() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        app.source_text = "https://www.example.org/v".to_string();
        app.submit_source();
        app.wait_source();
        assert!(!app.source_loaded);
        assert_eq!(
            app.source_status.as_deref(),
            Some("Download failed: no YouTube downloader is wired into this TUI")
        );
    }

    #[test]
    fn a_failed_local_load_is_reported_and_the_url_path_is_not_loaded() {
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        for c in "./missing.wav".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        app.wait_source();
        assert_eq!(
            app.source_status.as_deref(),
            Some("Load failed: ./missing.wav: No such file or directory")
        );
        // A URL is not downloaded: the status says so and it never reaches the loader.
        for _ in 0.."./missing.wav".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "https://example.org/v".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.source_status.as_deref(), Some(DOWNLOADING));
    }

    #[test]
    fn params_inputs_take_typed_text_and_tab_moves_between_them() {
        let mut app = App::new();
        app.handle_key(ctrl('2'));
        assert_eq!(app.focus, Focus::Panel('2'));
        // Speed is the first input: "1.0" + "5" typed after a Backspace.
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        app.handle_key(ch('5'));
        assert_eq!(app.params_text[0], "1.5");
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.params_cursor, 1);
        assert_eq!(
            app.params_text[1], "1.0",
            "Tab leaves the other inputs alone"
        );
    }

    #[test]
    fn refresh_shows_the_session_values_in_the_inputs() {
        // Python test_params_panel: env and reverse inputs render the state they were given.
        let mut app = App::new();
        app.params.env_pct = 12.0;
        app.params.reverse_prob = 0.25;
        app.params.seed = Some(42);
        app.refresh_params_text();
        assert_eq!(app.params_text[4], "12");
        assert_eq!(app.params_text[5], "0.25");
        assert_eq!(app.params_text[6], "42");
        app.params.seed = None;
        app.refresh_params_text();
        assert_eq!(app.params_text[6], "", "unseeded shows a blank seed");
    }

    #[test]
    fn mixer_inputs_take_typed_text_and_run_applies_them() {
        let mut app = App::new();
        app.handle_key(ctrl('3'));
        assert_eq!(app.focus, Focus::Panel('3'));
        // Focus starts on the mode select; two Tabs reach Euclid k: "3" -> "5". Typing 'q' here must type, not quit.
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        app.handle_key(ch('5'));
        app.handle_key(ch('q'));
        assert_eq!(app.mixer_text[0], "5q");
        assert!(!app.quit);
        app.mixer_text[0] = "5".to_string();
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.mixer_text[1] = "13".to_string();
        app.apply_params();
        assert_eq!((app.mixer.euclid_k, app.mixer.euclid_n), (5, 13));
        assert_eq!(app.params_status.as_deref(), Some("applied"));
    }

    #[test]
    fn mixer_selects_and_checkboxes_take_keys_and_run_applies_them() {
        let mut app = App::new();
        app.handle_key(ctrl('3'));
        // Tab order: mode, lib policy, euclid k, ... , snap, gap-fill.
        assert_eq!(MIXER_STOPS[app.mixer_cursor], MixerStop::Mode);
        // Python's Select: one Down opens the overlay and the value stays; Down moves the highlight (wrapping); Enter selects.
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            app.mixer_pick.mode, "rw",
            "the first Down only opens the select"
        );
        assert_eq!(app.mixer_mode_highlight.as_deref(), Some("rw"));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.mixer_mode_highlight.as_deref(), Some("q"));
        assert_eq!(app.mixer_pick.mode, "rw");
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.mode, "q");
        assert_eq!(app.mixer_mode_highlight, None);
        // Reopened on q, Down, Down reach lib; the next open starts on lib and Down wraps to the first option (rw).
        for _ in 0..3 {
            app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.mode, "lib");
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.mixer_mode_highlight.as_deref(), Some("lib"));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            app.mixer_mode_highlight.as_deref(),
            Some("rw"),
            "Down past the last option wraps"
        );
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.mode, "rw");
        // Picks stay on the widget until Run, as Python's apply_to_state reads them.
        assert_eq!(app.mixer.mode, "rw");
        // Lib policy: Down opens on similarity, Down moves to contrast, Enter selects it (Python's Select).
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.lib_policy, "similarity");
        assert_eq!(app.mixer_lib_highlight.as_deref(), Some("similarity"));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.lib_policy, "contrast");
        assert_eq!(app.mixer_lib_highlight, None);
        // From contrast: open, Down wraps past the last option to similarity, Enter selects it.
        for _ in 0..2 {
            app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.lib_policy, "similarity");
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.lib_policy, "contrast");
        for _ in 0..11 {
            app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        }
        assert_eq!(MIXER_STOPS[app.mixer_cursor], MixerStop::Snap);
        app.handle_key(ch(' '));
        assert!(app.mixer_pick.snap);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(MIXER_STOPS[app.mixer_cursor], MixerStop::Fill);
        assert!(
            app.mixer_pick.fill,
            "gap-fill starts on, as the state default"
        );
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.mixer_pick.fill);
        app.apply_params();
        assert_eq!(app.mixer.mode, "rw");
        assert_eq!(app.mixer.lib_policy, "contrast");
        assert!(app.mixer.snap);
        assert!(!app.mixer.fill);
        assert_eq!(app.params_status.as_deref(), Some("applied"));
    }

    #[test]
    fn a_checkpoint_before_run_is_restored_on_the_next_start() {
        let dir = std::env::temp_dir().join(format!("gk-session-test-{}", std::process::id()));
        let path = dir.join("session.json");
        let _ = std::fs::remove_file(&path);
        let mut app = App::new();
        app.session_path = Some(path.clone());
        app.params_text[0] = "3.5".to_string();
        app.mixer_text[0] = "5".to_string();
        app.source_path = "/tmp/previous.wav".to_string();
        app.handle_key(ctrl('3'));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer_pick.mode, "q");
        app.run_grind();
        assert!(
            path.exists(),
            "Run checkpoints the session before the grind starts"
        );
        let prior = SessionState::load(&path).expect("the checkpoint is readable");
        assert_eq!(prior.speed, 3.5);
        assert_eq!(prior.mode, "q");
        assert_eq!(prior.euclid_k, 5);
        assert_eq!(prior.source_path, "/tmp/previous.wav");

        let mut next = App::new();
        next.restore_session(&prior);
        assert_eq!(next.params.speed, 3.5);
        assert_eq!(next.params_text[0], "3.5");
        assert_eq!(next.mixer.mode, "q");
        assert_eq!(next.mixer_pick.mode, "q");
        assert_eq!(next.mixer_text[0], "5");
        assert_eq!(
            next.source_text, "/tmp/previous.wav",
            "the source path is pre-filled, not loaded"
        );
        assert!(!next.source_loaded);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_loaded_source_is_checkpointed_as_its_path() {
        let dir = std::env::temp_dir().join(format!("gk-source-test-{}", std::process::id()));
        let path = dir.join("session.json");
        let _ = std::fs::remove_file(&path);
        let mut app = App::with_wiring(accept_only_amc, fake_loader);
        app.session_path = Some(path.clone());
        app.source_text = "/tmp/the-source.wav".to_string();
        app.submit_source();
        app.wait_source();
        let saved = SessionState::load(&path).expect("the load checkpoints the session");
        assert_eq!(saved.source_path, "/tmp/the-source.wav");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rejected_run_press_leaves_the_session_file_unchanged() {
        // Python action_run: a rejected param returns before the save, so the file on disk is not touched.
        // Probe: oracle row 63 (/tmp/oracle-probe/row63_probe2.py, speed=abc, seed=77).
        let dir = std::env::temp_dir().join(format!("gk-reject-test-{}", std::process::id()));
        let path = dir.join("session.json");
        let _ = std::fs::remove_file(&path);
        let mut app = App::new();
        app.session_path = Some(path.clone());
        app.params_text[0] = "abc".to_string();
        app.params_text[6] = "77".to_string();
        app.run_grind();
        assert!(
            !path.exists(),
            "a rejected Run press must not write the session file"
        );
        assert!(
            app.params_status.as_deref().is_some_and(|s| s != "applied"),
            "the rejection reason stays on the panel"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_model_without_a_session_path_writes_nothing() {
        let mut app = App::new();
        app.params_text[0] = "2".to_string();
        app.checkpoint();
        assert!(app.session_path.is_none());
    }

    #[test]
    fn run_reports_a_refused_mixer_field_and_keeps_the_old_value() {
        let mut app = App::new();
        app.mixer_text[0] = "9".to_string(); // k 9 > n 8
        app.apply_params();
        assert_eq!(app.mixer.euclid_k, 3);
        assert_eq!(
            app.params_status.as_deref(),
            Some("Euclid: k (9) must be <= n (8)")
        );
    }

    #[test]
    fn bands_panel_keys_a_d_t_b_edit_the_selected_track() {
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        app.handle_key(ch('a'));
        assert_eq!(app.tracks.tracks().len(), 2);
        assert!(!app.tracks.tracks()[1].bypass, "a later track is a band");
        app.handle_key(ch('t'));
        assert_eq!(
            app.tracks.row(0)[3],
            "B",
            "t flips the selected (first) row"
        );
        app.handle_key(ch('b'));
        assert_eq!(app.tracks.row(0)[4], "band", "b flips raw to filtered");
        app.handle_key(ch('d'));
        assert_eq!(app.tracks.tracks().len(), 1);
        app.handle_key(ch('q'));
        assert!(app.quit, "q still quits from the bands panel");
    }

    #[test]
    fn bands_inputs_take_typed_text_and_enter_sets_the_selected_band() {
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE)); // table -> low input
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        app.handle_key(ch('3'));
        app.handle_key(ch('0'));
        app.handle_key(ch('0'));
        app.handle_key(ch('q')); // typed into the input, not quit
        assert!(!app.quit);
        assert_eq!(app.track_text[0], "300q");
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE)); // low -> high input
        for _ in 0..5 {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        app.handle_key(ch('1'));
        app.handle_key(ch('2'));
        app.handle_key(ch('0'));
        app.handle_key(ch('0'));
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        app.handle_key(ch('0'));
        app.handle_key(ch('0'));
        app.track_text[0] = "300".to_string();
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            (app.tracks.tracks()[0].low, app.tracks.tracks()[0].high),
            (300, 1200)
        );
        assert!(app.tracks.status.starts_with("Set band → 300..1200"));
        // Tab from the high input reaches the Set button, and Tab from Set returns to the table, where 'a' adds a row again.
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.tracks_focus, 3);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.tracks_focus, 0);
        app.handle_key(ch('a'));
        assert_eq!(app.tracks.tracks().len(), 2);
    }

    #[test]
    fn an_inverted_band_typed_on_the_inputs_is_refused_and_the_track_keeps_its_range() {
        // Python `TracksPanel._apply_edit`: low >= high is refused with a status line, nothing is set.
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        let before = (app.tracks.tracks()[0].low, app.tracks.tracks()[0].high);
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE)); // table -> low input
        for _ in 0..8 {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "20000".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        let after = (app.tracks.tracks()[0].low, app.tracks.tracks()[0].high);
        assert_eq!(after, before, "an inverted band must not reach the track");
        assert!(
            app.tracks
                .status
                .starts_with("Invalid band: need 0 ≤ low < high (got 20000..15000)"),
            "{:?}",
            app.tracks.status
        );
    }

    #[test]
    fn the_set_button_applies_the_band_like_enter_on_the_inputs() {
        // Python test_tracks_panel: on_button_pressed(#track_set) runs _apply_edit.
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        app.handle_key(ch('a'));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.tracks_focus, 3, "Tab cycles table, low, high, then Set");
        app.track_text = ["300".to_string(), "1200".to_string()];
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            (app.tracks.tracks()[0].low, app.tracks.tracks()[0].high),
            (300, 1200)
        );
        // Space presses the focused Set button too; letters do not type into it.
        app.track_text = ["400".to_string(), "900".to_string()];
        app.handle_key(ch('x'));
        assert_eq!(app.track_text, ["400".to_string(), "900".to_string()]);
        app.handle_key(ch(' '));
        assert_eq!(
            (app.tracks.tracks()[0].low, app.tracks.tracks()[0].high),
            (400, 900)
        );
    }

    #[test]
    fn up_and_down_move_the_bands_selection_and_the_inputs_follow() {
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        app.handle_key(ch('a'));
        app.handle_key(ch('a'));
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.tracks.cursor(), 1);
        assert_eq!(app.track_text, ["0".to_string(), "15000".to_string()]);
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.tracks.cursor(), 0, "Up stops at the first row");
    }

    #[test]
    fn enter_on_sample_length_resolves_slash_and_star_in_place() {
        let mut app = App::new();
        app.handle_key(ctrl('2'));
        for _ in 0..3 {
            app.handle_key(press(KeyCode::Tab, KeyModifiers::NONE));
        }
        assert_eq!(app.params_cursor, 3);
        app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        for c in "500".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.params.sample_length_ms, 500);
        assert_eq!(app.params_text[3], "500");

        // /2 then /2 is /4: the field is reflected back as concrete ms, as the Python Enter handler does.
        for _ in 0..3 {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "/2".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.params.sample_length_ms, 250);
        assert_eq!(app.params_text[3], "250");

        for _ in 0..3 {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        for c in "/0".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.params.sample_length_ms, 250,
            "a refused entry keeps the old length"
        );
        assert_eq!(
            app.params_status.as_deref(),
            Some("Sample length: cannot */÷ by 0")
        );
    }

    #[test]
    fn run_applies_the_params_and_reports_refusals_per_field() {
        let mut app = App::new();
        app.params_text[0] = "2.5".to_string();
        app.handle_key(ctrl('r'));
        assert_eq!(app.params.speed, 2.5);
        assert_eq!(app.params_status.as_deref(), Some("applied"));

        app.params_text[0] = "11".to_string();
        app.params_text[2] = "3".to_string();
        app.handle_key(ctrl('r'));
        assert_eq!(app.params.speed, 2.5, "refused speed keeps the old value");
        assert_eq!(app.params.window_divider, 3, "valid divider still applies");
        assert_eq!(
            app.params_status.as_deref(),
            Some("Speed: 11.0 out of range 0.1-10.0")
        );
    }

    #[test]
    fn help_opens_on_f1_and_question_and_closes_on_esc() {
        let mut app = App::new();
        app.handle_key(press(KeyCode::F(1), KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.top(), Screen::Main);
        // Python's `_Modal` also binds `q` to close, so `q` closes help and does not quit.
        app.handle_key(press(KeyCode::F(1), KeyModifiers::NONE));
        app.handle_key(ch('q'));
        assert_eq!(app.top(), Screen::Main);
        // `?` is a bare-letter binding: it opens help only where no text input has focus (panels 1, 2 and 3 are).
        app.handle_key(ctrl('4'));
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Help);
        app.handle_key(press(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert_eq!(app.top(), Screen::Main);
        app.handle_key(ctrl('1'));
        app.handle_key(ch('?'));
        assert_eq!(
            app.top(),
            Screen::Main,
            "? in the source input types, it does not open help"
        );
        assert_eq!(app.source_text, "?");
    }

    #[test]
    fn numbered_panel_chords_set_focus() {
        let mut app = App::new();
        app.handle_key(ctrl('4'));
        assert_eq!(app.focus, Focus::Panel('4'));
        app.handle_key(ctrl('o'));
        assert_eq!(app.focus, Focus::Panel('o'));
    }

    fn accept_only_amc(line: &str) -> Result<String, String> {
        if line.starts_with("amc") {
            Ok(format!("{} tokens", line.split_whitespace().count()))
        } else {
            Err(format!("{line:?} does not start with amc"))
        }
    }

    #[test]
    fn enter_on_the_amc_bar_sends_the_line_to_the_parser() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for c in "amc m q".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.amc_status.as_deref(), Some("ok: 3 tokens"));

        for _ in 0.."amc m q".len() {
            app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
        }
        app.handle_key(ch('x'));
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.amc_status.as_deref(),
            Some("error: \"x\" does not start with amc")
        );
        assert!(!app.quit);
    }

    #[test]
    fn up_and_down_walk_the_amc_history_as_python_does() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for line in ["amc m q", "amc l 200"] {
            for c in line.chars() {
                app.handle_key(ch(c));
            }
            app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        }
        assert_eq!(app.amc_line, "", "Enter clears the bar");
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "amc l 200", "the newest line first");
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "amc m q");
        app.handle_key(press(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "amc m q", "stops at the oldest");
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "amc l 200");
        app.handle_key(press(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.amc_line, "", "past the newest, the bar clears");
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.amc_history.len(), 2, "a blank line is not history");
    }

    #[test]
    fn a_bracketed_amc_line_arms_a_series_instead_of_erroring() {
        // Python `test_bracketed_line_arms_a_series_instead_of_erroring`.
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for c in "amc l [/2,/3,/4]".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.series_text, "l [/2,/3,/4]");
        assert_eq!(
            app.amc_status, None,
            "a series is not applied, so no verdict"
        );
        assert_eq!(app.amc_line, "", "the bar is cleared");
    }

    #[test]
    fn a_typed_recipe_moves_the_widgets_not_just_the_state() {
        // Python `test_typed_recipe_moves_the_widgets`: every value is read back from the panel's text, not the state.
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for c in "amc m q l 250 w 4 s 0.8 ek 5 en 16 sw 66 seed 99".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mixer.mode, "q");
        let param = |name: &str| {
            let i = PARAMS_FIELDS
                .iter()
                .position(|f| *f == name)
                .expect("param field");
            app.params_text[i].clone()
        };
        let mixer_field = |name: &str| {
            let i = MIXER_FIELDS
                .iter()
                .position(|f| *f == name)
                .expect("mixer field");
            app.mixer_text[i].clone()
        };
        assert_eq!(param("sample_length"), "250");
        assert_eq!(param("window_divider"), "4");
        assert_eq!(param("speed"), "0.8");
        assert_eq!(param("seed"), "99");
        assert_eq!(mixer_field("euclid_k"), "5");
        assert_eq!(mixer_field("euclid_n"), "16");
        assert_eq!(mixer_field("swing"), "66");
    }

    #[test]
    fn a_recipe_from_one_session_reproduces_in_another() {
        // Python `test_recipe_from_one_session_reproduces_in_another`: copy the recipe line out of one session,
        // paste it into a fresh one, and the second session's recipe is the same line.
        let mut first = App::with_amc_parser(accept_only_amc);
        first.focus = Focus::Amc;
        for c in "amc m poly l 300 pr 4;3 c 200,3000 snap sw 66 env 12".chars() {
            first.handle_key(ch(c));
        }
        first.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        let recipe = crate::amc::format_amc(&first.full_session(), false);
        assert!(
            recipe.contains("pr 4;3") && recipe.contains("c 200,3000"),
            "{recipe}"
        );

        let mut second = App::with_amc_parser(accept_only_amc);
        second.focus = Focus::Amc;
        for c in recipe.chars() {
            second.handle_key(ch(c));
        }
        second.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            second.amc_status.as_deref().map(|s| s.starts_with("ok")),
            Some(true)
        );
        assert_eq!(
            crate::amc::format_amc(&second.full_session(), false),
            recipe,
            "the second session prints the first session's recipe"
        );
    }

    #[test]
    fn an_amc_line_lands_in_the_panels_and_a_bad_token_keeps_the_good_half() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for c in "amc l 200".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.params.sample_length_ms, 200,
            "the line's l value reaches the params"
        );
        assert_eq!(app.amc_status.as_deref(), Some("ok: 3 tokens"));

        for c in "amc l 300 zzz".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.params.sample_length_ms, 300,
            "the good half still lands"
        );
        assert!(
            app.amc_status
                .as_deref()
                .is_some_and(|s| s.starts_with("error:") && s.contains("zzz")),
            "the bad token is reported: {:?}",
            app.amc_status
        );
    }

    #[test]
    fn bands_typed_on_the_amc_bar_reach_the_tracks_table() {
        // Python tui/test_command_bar.py test_bands_reach_the_tracks_table: `c 0,250;2:900,7000` sets the two bands
        // (the second read from source 2), and `c raw` puts the first track back to bypass.
        let mut app = App::with_amc_parser(accept_only_amc);
        app.focus = Focus::Amc;
        for c in "amc c 0,250;2:900,7000".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        let bands: Vec<(i64, i64, bool)> = app
            .tracks
            .tracks()
            .iter()
            .map(|t| (t.low, t.high, t.source2))
            .collect();
        assert_eq!(bands, vec![(0, 250, false), (900, 7000, true)]);
        assert!(app.tracks.tracks().iter().all(|t| !t.bypass));

        for c in "amc c raw".chars() {
            app.handle_key(ch(c));
        }
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            app.tracks.tracks()[0].bypass,
            "c raw bypasses the first track"
        );
    }

    #[test]
    fn enter_outside_the_amc_bar_does_nothing() {
        let mut app = App::with_amc_parser(accept_only_amc);
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.amc_status, None);
    }

    /// Python `test_bands_reach_the_tracks_table`: a `c` line lands in the bands panel, `c raw` bypasses.
    #[test]
    fn bands_reach_the_tracks_table() {
        let mut app = App::new();
        app.apply_amc_line("c 0,250;2:900,7000");
        let got: Vec<(i64, i64, bool)> = app
            .tracks
            .tracks()
            .iter()
            .map(|t| (t.low, t.high, t.source2))
            .collect();
        assert_eq!(got, vec![(0, 250, false), (900, 7000, true)]);
        assert!(app.tracks.tracks().iter().all(|t| !t.bypass));
        app.apply_amc_line("c raw");
        assert!(
            app.tracks.tracks()[0].bypass,
            "c raw sends the first track to bypass"
        );
    }

    /// Python `test_flags_move_the_checkboxes`: `snap nofill` sets the snap and fill state.
    #[test]
    fn flags_move_the_checkboxes() {
        let mut app = App::new();
        app.apply_amc_line("snap nofill");
        let s = app.full_session();
        assert!(s.snap, "snap is on");
        assert!(!s.fill, "nofill turns fill off");
    }
}

#[cfg(test)]
mod run_panel_tests {
    use super::*;
    use crate::run_panel::Start;

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    fn ch(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn fake_loader(_: &str) -> Result<(String, i64), String> {
        Ok(("1 frames · 44100 Hz".to_string(), 0))
    }

    /// The engine stand-in: reports the amc words it was asked to render, as the path it "wrote".
    fn echo_renderer(
        _: &str,
        tokens: &[String],
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> Result<String, String> {
        Ok(tokens.join(" "))
    }

    fn failing_renderer(
        _: &str,
        _: &[String],
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> Result<String, String> {
        Err("the render failed: bad source".to_string())
    }

    /// The engine stand-in for a series: the path it "wrote" carries the label it was asked to name the file with.
    fn labelled_renderer(
        _: &str,
        tokens: &[String],
        _: &str,
        label: Option<&str>,
        _: bool,
    ) -> Result<String, String> {
        Ok(format!(
            "{} named {}",
            tokens.join(" "),
            label.unwrap_or("-")
        ))
    }

    /// A render that takes 300 ms, so a test can see the series still running after `run_grind` returns.
    fn slow_renderer(
        _: &str,
        tokens: &[String],
        _: &str,
        label: Option<&str>,
        _: bool,
    ) -> Result<String, String> {
        std::thread::sleep(std::time::Duration::from_millis(300));
        Ok(format!(
            "{} named {}",
            tokens.join(" "),
            label.unwrap_or("-")
        ))
    }

    /// Drains the series worker the way the event loop does, until it has finished (bounded, so a hang fails).
    fn finish_series(app: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.series.is_some() {
            assert!(
                std::time::Instant::now() < deadline,
                "series did not finish"
            );
            app.poll_series();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// A model with a loaded source and a sample length, as a user gets by typing a file and Run's params.
    fn loaded_app() -> App {
        let mut app = App::with_engine(no_parser, fake_loader, echo_renderer);
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.params_text[3] = "300".to_string();
        app
    }

    #[test]
    fn ctrl_r_without_a_source_logs_the_refusal_and_starts_nothing() {
        let mut app = App::new();
        app.handle_key(ctrl('r'));
        assert_eq!(
            app.run.log,
            vec!["Cannot run: No source loaded — enter a file/URL in Source and press Enter"]
        );
    }

    #[test]
    fn self_feed_reloads_the_finished_grind_as_the_source() {
        // Python test_self_feed_reloads_exported_mix_as_source: with Self-feed on, a finished grind is the next source.
        let mut app = App::with_engine(no_parser, fake_loader, |_, _, _, _, _| {
            Ok("out/grind.wav".to_string())
        });
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.params_text[3] = "300".to_string();
        app.run_options[2] = true;
        app.handle_key(ctrl('r'));
        app.wait_source();
        assert_eq!(app.source_path, "out/grind.wav");
        assert!(app
            .run
            .log
            .iter()
            .any(|l| l == "Self-feed → reloading grind.wav as source…"));
    }

    #[test]
    fn self_feed_reloads_the_last_series_render_as_the_source() {
        // Python _run_series returns its last path; _on_finished then self-feeds it when Self-feed is on.
        // Each render returns a distinct path, so the assertion tells the last render from the first.
        static RENDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        RENDERS.store(0, std::sync::atomic::Ordering::SeqCst);
        let mut app = App::with_engine(no_parser, fake_loader, |_, _, _, _, _| {
            let n = RENDERS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            Ok(format!("out/series-{n}.wav"))
        });
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.run_options[2] = true;
        app.series_text = "w [2,4]".to_string();
        app.handle_key(ctrl('r'));
        app.wait_source();
        for _ in 0..200 {
            app.poll_series();
            if app.series.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.series.is_none());
        app.wait_source();
        assert_eq!(RENDERS.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(app.source_path, "out/series-2.wav");
        assert!(app
            .run
            .log
            .iter()
            .any(|l| l == "Self-feed → reloading series-2.wav as source…"));
    }

    #[test]
    fn self_feed_off_keeps_the_source_after_a_grind() {
        let mut app = App::with_engine(no_parser, fake_loader, |_, _, _, _, _| {
            Ok("out/grind.wav".to_string())
        });
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.params_text[3] = "300".to_string();
        app.handle_key(ctrl('r'));
        assert_eq!(app.source_path, "clip.wav");
    }

    #[test]
    fn ctrl_r_with_a_loaded_source_renders_the_session_through_the_engine() {
        let mut app = loaded_app();
        app.handle_key(ctrl('r'));
        assert!(app.source_loaded);
        assert_eq!(app.source_path, "clip.wav");
        assert_eq!(
            app.run.log,
            vec![
                "Running...".to_string(),
                "Done: amc m rw l 300 w 2 env 8 rv 0".to_string()
            ]
        );
    }

    /// The Script route's engine stand-in: the script it got, and a note, as the path it "wrote".
    fn echo_script(script: &str, source: &str, dir: &str) -> Result<(String, Vec<String>), String> {
        Ok((
            format!("{dir}/script.wav from {source}"),
            vec![format!("ran {script}")],
        ))
    }

    fn failing_script(_: &str, _: &str, _: &str) -> Result<(String, Vec<String>), String> {
        Err("the script failed: bad line".to_string())
    }

    #[test]
    fn a_script_line_runs_through_the_script_engine_instead_of_the_amc_tokens() {
        let mut app = loaded_app().with_script_runner(echo_script);
        app.handle_key(ctrl('5'));
        // The cursor starts on the series input (4); one Tab reaches the Script line (5).
        app.handle_key(press(KeyCode::Tab));
        assert_eq!(app.run_cursor, 5);
        type_text(&mut app, "grid 2");
        app.handle_key(ctrl('r'));
        finish_series(&mut app);
        let log = &app.run.log;
        assert!(
            log.iter().any(|l| l.contains("note: ran grid 2")),
            "the script's notes are in the Run log: {log:?}"
        );
        assert!(
            log.iter()
                .any(|l| l.starts_with("Done: ") && l.ends_with("/script.wav from clip.wav")),
            "the script wrote its file: {log:?}"
        );
        assert!(
            !log.iter().any(|l| l.starts_with("Done: amc ")),
            "the amc route did not run: {log:?}"
        );
    }

    #[test]
    fn a_failed_script_is_logged_and_the_run_stays_available() {
        let mut app = loaded_app().with_script_runner(failing_script);
        app.script_text = "grid 2".to_string();
        app.handle_key(ctrl('r'));
        finish_series(&mut app);
        assert_eq!(
            app.run.log.last().map(String::as_str),
            Some("Run failed: the script failed: bad line")
        );
    }

    #[test]
    fn a_script_line_without_a_loaded_source_is_refused_by_the_start_gate() {
        // The start gate runs before the route: no source, no render, whatever the Script line says.
        let mut app = App::new().with_script_runner(echo_script);
        app.script_text = "grid 2".to_string();
        app.handle_key(ctrl('r'));
        assert!(
            app.run
                .log
                .last()
                .is_some_and(|l| l.starts_with("Cannot run: ")),
            "log: {:?}",
            app.run.log
        );
        assert!(app.series.is_none());
    }

    #[test]
    fn a_failed_render_is_logged_and_the_run_stays_available() {
        let mut app = App::with_engine(no_parser, fake_loader, failing_renderer);
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.handle_key(ctrl('r'));
        assert_eq!(
            app.run.log.last().map(String::as_str),
            Some("Run failed: the render failed: bad source")
        );
    }

    #[test]
    fn each_series_render_is_named_by_its_combination_label() {
        // Python `_run_series` passes `name_suffix=label`, so two renders never write the same file.
        let mut app = App::with_engine(no_parser, fake_loader, labelled_renderer);
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.params_text[3] = "300".to_string();
        app.handle_key(ctrl('5'));
        type_text(&mut app, "l [120,250]");
        app.handle_key(ctrl('r'));
        finish_series(&mut app);
        assert!(
            app.run.log.contains(
                &"[1/2] done → amc m rw l 300 w 2 env 8 rv 0 l 120 named l120".to_string()
            ),
            "log: {:?}",
            app.run.log
        );
        assert!(
            app.run.log.contains(
                &"[2/2] done → amc m rw l 300 w 2 env 8 rv 0 l 250 named l250".to_string()
            ),
            "log: {:?}",
            app.run.log
        );
    }

    #[test]
    fn run_options_toggle_on_space_and_reach_the_session_as_python_checkboxes_do() {
        // Python test_render_option_checkboxes_sync_to_state: each option is off by default, a toggle writes it
        // to the state, and a second toggle clears it. Order: WAV, Verbose, Self-feed, Low-mem (Tab cycles).
        let mut app = App::new();
        app.handle_key(ctrl('5'));
        // Starts on the series input (4): two Tabs reach the first option (WAV) in the six-stop cycle.
        app.handle_key(press(KeyCode::Tab));
        app.handle_key(press(KeyCode::Tab));
        for (i, field) in ["wav_export", "verbose", "self_feed", "low_memory"]
            .iter()
            .enumerate()
        {
            assert_eq!(app.run_cursor, i);
            app.handle_key(ch(' '));
            let s = app.session_view();
            let on = match *field {
                "wav_export" => s.wav_export,
                "verbose" => s.verbose,
                "self_feed" => s.self_feed,
                _ => s.low_memory,
            };
            assert!(on, "{field} is on after one Space");
            app.handle_key(press(KeyCode::Enter));
            let s = app.session_view();
            let off = match *field {
                "wav_export" => !s.wav_export,
                "verbose" => !s.verbose,
                "self_feed" => !s.self_feed,
                _ => !s.low_memory,
            };
            assert!(off, "{field} is off after Enter toggles it back");
            app.handle_key(press(KeyCode::Tab));
        }
        assert_eq!(app.run_cursor, 4, "the fifth Tab stop is the series input");
        app.handle_key(ch('w'));
        assert_eq!(app.series_text, "w");
        assert!(app.session_view().series_spec == "w");
        app.handle_key(press(KeyCode::Tab));
        assert_eq!(app.run_cursor, 5, "the sixth Tab stop is the Script line");
        app.handle_key(ch('g'));
        assert_eq!(app.script_text, "g");
        assert_eq!(
            app.series_text, "w",
            "the Script line does not edit the series"
        );
        app.handle_key(press(KeyCode::Backspace));
        assert!(app.script_text.is_empty());
        app.handle_key(press(KeyCode::Tab));
        assert_eq!(app.run_cursor, 0, "Tab wraps back to the first option");
    }

    #[test]
    fn a_session_with_run_options_restores_them_on_the_run_panel() {
        let mut app = App::new();
        let mut s = app.full_session();
        s.verbose = true;
        s.low_memory = true;
        app.restore_session(&s);
        assert_eq!(app.run_options, [false, true, false, true]);
        assert!(app.full_session().verbose && app.full_session().low_memory);
    }

    #[test]
    fn typed_series_on_the_run_panel_is_counted_by_ctrl_r() {
        let mut app = loaded_app();
        app.handle_key(ctrl('5'));
        type_text(&mut app, "l [120,250]");
        assert_eq!(app.series_text, "l [120,250]");
        app.handle_key(ctrl('r'));
        finish_series(&mut app);
        // Python `_run_series`: one render per combination, the combination's tokens after the session's base.
        assert_eq!(
            app.run.log,
            vec![
                "Series armed: 2 combinations queued.".to_string(),
                "Running...".to_string(),
                "[1/2] l120".to_string(),
                "[1/2] done → amc m rw l 300 w 2 env 8 rv 0 l 120".to_string(),
                "[2/2] l250".to_string(),
                "[2/2] done → amc m rw l 300 w 2 env 8 rv 0 l 250".to_string(),
            ]
        );
        assert_eq!(
            app.params.sample_length_ms, 300,
            "the live session is not changed by the sweep"
        );
    }

    #[test]
    fn a_series_returns_to_the_event_loop_before_its_renders_finish() {
        // The renders run on a worker: `run_grind` returns while the first one is still going, the log fills in as
        // `poll_series` drains it, and a second Ctrl+R during the series is refused rather than started alongside.
        let mut app = App::with_engine(no_parser, fake_loader, slow_renderer);
        app.focus = Focus::Panel('1');
        app.source_text = "clip.wav".to_string();
        app.submit_source();
        app.wait_source();
        app.params_text[3] = "300".to_string();
        app.handle_key(ctrl('5'));
        type_text(&mut app, "l [120,250]");
        let started = std::time::Instant::now();
        app.handle_key(ctrl('r'));
        assert!(
            started.elapsed() < std::time::Duration::from_millis(250),
            "run_grind waited for the renders"
        );
        assert!(app.series.is_some());
        assert!(
            !app.run.log.iter().any(|line| line.contains("done")),
            "log: {:?}",
            app.run.log
        );
        app.handle_key(ctrl('r'));
        assert!(
            app.run
                .log
                .contains(&"A series is already running: wait for it to finish.".to_string()),
            "log: {:?}",
            app.run.log
        );
        finish_series(&mut app);
        // The refusal lands before or after "[1/2] l120" depending on when the worker's first line is drained,
        // so the tail is read without it (the refusal itself is asserted above).
        let log: Vec<String> = app
            .run
            .log
            .iter()
            .filter(|line| !line.starts_with("A series is already running"))
            .cloned()
            .collect();
        assert_eq!(
            &log[log.len() - 4..],
            [
                "[1/2] l120".to_string(),
                "[1/2] done → amc m rw l 300 w 2 env 8 rv 0 l 120 named l120".to_string(),
                "[2/2] l250".to_string(),
                "[2/2] done → amc m rw l 300 w 2 env 8 rv 0 l 250 named l250".to_string(),
            ]
        );
    }

    #[test]
    fn a_malformed_series_is_refused_on_ctrl_r_and_backspace_edits_it() {
        let mut app = loaded_app();
        app.handle_key(ctrl('5'));
        type_text(&mut app, "l [100:200:0]x");
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.series_text, "l [100:200:0]");
        app.handle_key(ctrl('r'));
        assert_eq!(app.run.log.len(), 1);
        assert!(
            app.run.log[0].starts_with("Series error: "),
            "{:?}",
            app.run.log
        );
    }

    #[test]
    fn the_session_view_carries_the_gate_inputs() {
        let mut app = loaded_app();
        app.series_text = "s [0.8:1.2:0.2]".to_string();
        app.apply_params();
        let s = app.session_view();
        assert!(s.loaded);
        assert_eq!(s.sample_length_ms, 300);
        assert_eq!(s.series_spec, "s [0.8:1.2:0.2]");
        assert_eq!(s.mode, "rw");
        assert_eq!(app.run.start(&s, |_| false), Start::Go { combinations: 3 });
    }
}

#[cfg(test)]
mod uxn_panel_tests {
    use super::*;

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn tab_cycles_the_uxn_controls_and_space_flips_the_toggles() {
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        // Rust starts on the ROM path (0): Tab 0 -> 1 -> 4 -> 2 (Drive), as Python's DOM order.
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Char(' ')));
        assert!(app.uxn_enabled);
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Char(' ')));
        assert!(app.uxn_feedback);
    }

    #[test]
    fn uxn_tab_order_matches_the_python_panel_dom() {
        // Python: Drive -> Closed-loop -> ROM -> Ticks -> Preview -> Drive (cursor 2, 3, 0, 1, 4).
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        app.uxn_cursor = 2;
        let mut seen = Vec::new();
        for _ in 0..5 {
            app.handle_key(key(KeyCode::Tab));
            seen.push(app.uxn_cursor);
        }
        assert_eq!(seen, vec![3, 0, 1, 4, 2]);
    }

    #[test]
    fn typed_ticks_keep_the_last_valid_value_and_the_rom_path_is_live() {
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        for c in "a.rom".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.uxn_rom_text, "a.rom");
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Backspace));
        app.handle_key(key(KeyCode::Char('1')));
        app.handle_key(key(KeyCode::Char('2')));
        assert_eq!((app.uxn_ticks_text.as_str(), app.uxn_ticks), ("12", 12));
        app.handle_key(key(KeyCode::Char('x')));
        assert_eq!((app.uxn_ticks_text.as_str(), app.uxn_ticks), ("12x", 12));
    }

    #[test]
    fn closed_loop_preview_without_a_source_is_open_loop_and_says_so() {
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        app.uxn_rom_text =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../uxn_ctrl/paramgen.rom").to_string();
        app.uxn_ticks = 4;
        app.uxn_feedback = true;
        for _ in 0..2 {
            app.handle_key(key(KeyCode::Tab));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(
            app.uxn_plan.iter().any(|l| l.contains("open-loop preview")),
            "{:?}",
            app.uxn_plan
        );
        assert_eq!(
            app.uxn_plan.iter().filter(|l| l.starts_with('[')).count(),
            4
        );
    }

    #[test]
    fn closed_loop_preview_measures_the_loaded_source() {
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        app.uxn_rom_text =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../uxn_ctrl/paramgen.rom").to_string();
        app.uxn_ticks = 4;
        app.uxn_feedback = true;
        app.source_loaded = true;
        app.source_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_click_120bpm_22050.wav"
        )
        .to_string();
        for _ in 0..2 {
            app.handle_key(key(KeyCode::Tab));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(
            !app.uxn_plan.iter().any(|l| l.contains("open-loop")),
            "{:?}",
            app.uxn_plan
        );
        let ticks: Vec<i64> = (0..4).collect();
        let audio =
            gk_feedback::uxn_feedback::feedback_bytes_of_file(&app.source_path, &ticks).unwrap();
        let expect = gk_uxn::param_lines_with_feedback(
            &std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../uxn_ctrl/paramgen.rom"
            ))
            .unwrap(),
            &gk_uxn::tick_numbers(4, 1, 0),
            &audio,
        )
        .unwrap();
        for (i, line) in expect.iter().enumerate() {
            assert!(
                app.uxn_plan
                    .iter()
                    .any(|l| l.contains(line.as_str()) && l.starts_with(&format!("[{i:2}]"))),
                "tick {i}: {line} not in {:?}",
                app.uxn_plan
            );
        }
    }

    #[test]
    fn preview_plan_ticks_the_rom_and_logs_one_line_per_tick() {
        let mut app = App::new();
        app.handle_key(ctrl('6'));
        // The repo's ROM, by absolute path: the test runs from the crate directory.
        app.uxn_rom_text =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../uxn_ctrl/paramgen.rom").to_string();
        app.uxn_ticks = 8;
        // ROM (0) -> ticks (1) -> Preview (4) in the Python DOM order.
        for _ in 0..2 {
            app.handle_key(key(KeyCode::Tab));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(app.uxn_plan[0].starts_with("— preview: 8 tick(s) from paramgen.rom"));
        let ticks = app.uxn_plan.iter().filter(|l| l.starts_with('[')).count();
        assert_eq!(ticks, 8, "{:?}", app.uxn_plan);
        assert!(app
            .uxn_plan
            .last()
            .unwrap()
            .starts_with("— plan: 8 render(s), modes: "));
        // The eight param lines Python's `preview_uxn_sequence(8)` prints for this ROM (read from
        // automixer/uxn_stream.py on the same ROM).
        let want = [
            "l 120 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q",
            "l 450 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q",
            "l 1100 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q",
            "l 2000 w 2 s 0.55 c 0,0;1000,15000 ss 0.6 m q",
            "l 120 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly",
            "l 450 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly",
            "l 1100 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly",
            "l 2000 w 4 s 0.55 c 0,0;1000,15000 ss 0.6 m poly",
        ];
        for (i, line) in want.iter().enumerate() {
            let got = &app.uxn_plan[i + 1];
            assert!(got.contains(&format!("] {line}")), "{got:?}");
        }
        assert_eq!(
            mode_token("l 450 w 12 s 0.55 m poly ss 0.9"),
            Some("poly".to_string())
        );
        assert_eq!(mode_token("l 450 w 12"), None);
    }

    #[test]
    fn a_uxn_run_renders_one_grind_per_rom_tick_with_the_panel_seed_first() {
        let mut app = App::with_engine(no_parser, no_loader, |_, tokens, _, label, _| {
            Ok(format!("{}|{}", label.unwrap_or("-"), tokens.join(" ")))
        });
        app.source_loaded = true;
        app.source_path = "clip.wav".to_string();
        app.params_text[3] = "300".to_string();
        app.uxn_enabled = true;
        app.uxn_ticks = 3;
        app.run_grind();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.series.is_some() && std::time::Instant::now() < deadline {
            app.poll_series();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let lines = gk_uxn::param_lines(gk_uxn::DEFAULT_ROM, &[0, 1, 2]).unwrap();
        for (i, line) in lines.iter().enumerate() {
            let head = format!("[tick {}/3 · m ", i + 1);
            assert!(
                app.run
                    .log
                    .iter()
                    .any(|l| l.starts_with(&head) && l.ends_with(line.as_str())),
                "{:?}",
                app.run.log
            );
        }
        assert_eq!(
            app.run.log.last().map(String::as_str),
            Some("Uxn: 3 tick(s) complete")
        );
    }

    #[test]
    fn the_outputs_panel_lists_the_renders_and_g_rescans_the_directory() {
        let dir = std::env::temp_dir().join(format!("gk-app-outputs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new();
        app.output_dir = dir.clone();
        app.handle_key(ctrl('o'));
        assert_eq!(app.focus, Focus::Panel('o'));
        app.handle_key(key(KeyCode::Char('g')));
        assert!(app.outputs.shown().is_empty());

        std::fs::write(dir.join("render.wav"), b"RIFF").unwrap();
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.outputs.selected(), Some("render.wav"));
        app.player = None;
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.outputs.note, outputs::NO_PLAYER_NOTE);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
