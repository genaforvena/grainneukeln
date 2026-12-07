//! The session state the TUI persists between runs (Python `tui/state.py` `SessionState` and `TrackSpec`): the
//! defaults, the forward-compatible load (unknown keys dropped), the persisted dict, the run gate `is_runnable` and
//! the amc seed. The loaded audio is a flag here (`loaded`); the audio itself lives with the cutter.
//!
//! Checked against `tests/reference/session_state_golden.json` in `tests/session_state_golden.rs`, including the
//! sha256 of the saved bytes (Python `json.dump(indent=2, sort_keys=True)`, no trailing newline).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// The mixers the TUI accepts (`MODES` in `tui/state.py`).
/// Python `tui/state.py` `SESSION_PATH`: `$GRAINNEUKELN_SESSION` when set (even empty, as Python's `environ.get`
/// returns it), else `~/.mesh/grainneukeln-session.json`. `~` is `$HOME`, or `%USERPROFILE%` where HOME is unset.
pub fn default_session_path() -> PathBuf {
    if let Some(p) = std::env::var_os("GRAINNEUKELN_SESSION") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".mesh").join("grainneukeln-session.json")
}

pub const MODES: [&str; 4] = ["rw", "q", "poly", "lib"];

/// One track: a frequency band, or `raw` when `bypass` is set (Python `TrackSpec`).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackSpec {
    pub low: i64,
    pub high: i64,
    pub source2: bool,
    pub bypass: bool,
}

impl TrackSpec {
    pub fn new(low: i64, high: i64) -> Self {
        Self {
            low,
            high,
            source2: false,
            bypass: false,
        }
    }

    /// Python `valid()`: `0 <= low < high`.
    pub fn valid(&self) -> bool {
        0 <= self.low && self.low < self.high
    }

    /// Python `label()`: how the row reads in the tracks table and the recipe line.
    pub fn label(&self) -> String {
        if self.bypass {
            "raw".to_string()
        } else {
            format!("{}-{}", self.low, self.high)
        }
    }
}

/// The persisted session. Field names and defaults are Python's `SessionState` (`tui/state.py`).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionState {
    /// Whether a source is loaded (Python `cutter is not None`). Not persisted.
    pub loaded: bool,
    pub speed: f64,
    pub sample_speed: f64,
    pub window_divider: i64,
    pub sample_length_ms: i64,
    pub tracks: Vec<TrackSpec>,
    pub output_dir: String,
    pub mode: String,
    pub euclid_k: i64,
    pub euclid_n: i64,
    pub pattern_spec: String,
    /// `None` is the library default; `Some` is beats per cycle.
    pub cycle_beats: Option<f64>,
    pub pattern_rot: i64,
    pub accents_spec: String,
    pub streams_spec: String,
    pub lib_policy: String,
    pub lib_clusters: i64,
    pub snap: bool,
    pub swing: f64,
    pub fill: bool,
    pub fill_gain_db: f64,
    pub wav_export: bool,
    pub verbose: bool,
    pub self_feed: bool,
    pub series_spec: String,
    pub source_path: String,
    pub env_pct: f64,
    pub reverse_prob: f64,
    pub source2_path: String,
    pub uxn_enabled: bool,
    pub uxn_rom_path: String,
    pub uxn_ticks: i64,
    pub uxn_feedback: bool,
    /// Python keeps `seed` as an object: `null`, an int, or whatever was typed. `amc_seed` reads it.
    pub seed: Value,
    pub low_memory: bool,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            loaded: false,
            speed: 1.0,
            sample_speed: 1.0,
            window_divider: 2,
            sample_length_ms: 0,
            tracks: vec![TrackSpec {
                low: 0,
                high: 15000,
                source2: false,
                bypass: true,
            }],
            output_dir: "output".to_string(),
            mode: "rw".to_string(),
            euclid_k: 3,
            euclid_n: 8,
            pattern_spec: String::new(),
            cycle_beats: None,
            pattern_rot: 0,
            accents_spec: String::new(),
            streams_spec: String::new(),
            lib_policy: "similarity".to_string(),
            lib_clusters: 6,
            snap: false,
            swing: 0.0,
            fill: true,
            fill_gain_db: -6.0,
            wav_export: false,
            verbose: false,
            self_feed: false,
            series_spec: String::new(),
            source_path: String::new(),
            env_pct: 8.0,
            reverse_prob: 0.0,
            source2_path: String::new(),
            uxn_enabled: false,
            uxn_rom_path: String::new(),
            uxn_ticks: 8,
            uxn_feedback: false,
            seed: Value::Null,
            low_memory: false,
        }
    }
}

impl SessionState {
    /// Python `amc_seed()`: the seed as an int, or `None` for blank, unseeded or unreadable. Floats truncate as `int()` does.
    pub fn amc_seed(&self) -> Option<i64> {
        match &self.seed {
            Value::Null => None,
            Value::String(s) if s.is_empty() => None,
            Value::String(s) => s.trim().parse::<i64>().ok(),
            Value::Number(n) => n.as_i64().or_else(|| {
                n.as_f64()
                    .filter(|f| f.is_finite())
                    .map(|f| f.trunc() as i64)
            }),
            _ => None,
        }
    }

    /// Python `is_runnable()`: the first refusal in the order the TUI checks them, or `Ok`.
    /// `uxn_rom_exists` answers whether a non-blank ROM path is a file; the caller owns the filesystem.
    pub fn is_runnable(&self, uxn_rom_exists: impl Fn(&str) -> bool) -> Result<(), String> {
        if !self.loaded {
            return Err(
                "No source loaded — enter a file/URL in Source and press Enter".to_string(),
            );
        }
        if self.sample_length_ms <= 0 {
            return Err("Sample length must be > 0".to_string());
        }
        if !MODES.contains(&self.mode.as_str()) {
            return Err(format!("Mode must be one of {}", MODES.join(", ")));
        }
        if self.tracks.is_empty() {
            return Err("Add at least one track".to_string());
        }
        for (i, t) in self.tracks.iter().enumerate() {
            if !t.valid() {
                return Err(format!(
                    "Track {} range invalid (need 0 <= low < high)",
                    i + 1
                ));
            }
        }
        if self.uxn_enabled {
            if self.uxn_ticks < 1 {
                return Err("Uxn ticks must be >= 1".to_string());
            }
            let rom = self.uxn_rom_path.trim();
            if !rom.is_empty() && !uxn_rom_exists(rom) {
                return Err(format!("Uxn ROM not found: {rom}"));
            }
        }
        Ok(())
    }

    /// Python `to_dict()`: every persisted field, keys sorted, tracks as plain dicts. `loaded` is not persisted.
    pub fn to_dict(&self) -> Value {
        let tracks: Vec<Value> = self
            .tracks
            .iter()
            .map(
                |t| json!({"low": t.low, "high": t.high, "source2": t.source2, "bypass": t.bypass}),
            )
            .collect();
        let mut d = Map::new();
        d.insert("speed".into(), json!(self.speed));
        d.insert("sample_speed".into(), json!(self.sample_speed));
        d.insert("window_divider".into(), json!(self.window_divider));
        d.insert("sample_length_ms".into(), json!(self.sample_length_ms));
        d.insert("tracks".into(), Value::Array(tracks));
        d.insert("output_dir".into(), json!(self.output_dir));
        d.insert("mode".into(), json!(self.mode));
        d.insert("euclid_k".into(), json!(self.euclid_k));
        d.insert("euclid_n".into(), json!(self.euclid_n));
        d.insert("pattern_spec".into(), json!(self.pattern_spec));
        d.insert("cycle_beats".into(), json!(self.cycle_beats));
        d.insert("pattern_rot".into(), json!(self.pattern_rot));
        d.insert("accents_spec".into(), json!(self.accents_spec));
        d.insert("streams_spec".into(), json!(self.streams_spec));
        d.insert("lib_policy".into(), json!(self.lib_policy));
        d.insert("lib_clusters".into(), json!(self.lib_clusters));
        d.insert("snap".into(), json!(self.snap));
        d.insert("swing".into(), json!(self.swing));
        d.insert("fill".into(), json!(self.fill));
        d.insert("fill_gain_db".into(), json!(self.fill_gain_db));
        d.insert("wav_export".into(), json!(self.wav_export));
        d.insert("verbose".into(), json!(self.verbose));
        d.insert("self_feed".into(), json!(self.self_feed));
        d.insert("source_path".into(), json!(self.source_path));
        d.insert("series_spec".into(), json!(self.series_spec));
        d.insert("env_pct".into(), json!(self.env_pct));
        d.insert("reverse_prob".into(), json!(self.reverse_prob));
        d.insert("source2_path".into(), json!(self.source2_path));
        d.insert("uxn_enabled".into(), json!(self.uxn_enabled));
        d.insert("uxn_rom_path".into(), json!(self.uxn_rom_path));
        d.insert("uxn_ticks".into(), json!(self.uxn_ticks));
        d.insert("uxn_feedback".into(), json!(self.uxn_feedback));
        d.insert("seed".into(), self.seed.clone());
        d.insert("low_memory".into(), json!(self.low_memory));
        Value::Object(d)
    }

    /// Python `save()`: checkpoint atomically (write `path.tmp`, then rename). Best-effort: `false` on any I/O or
    /// encoding failure, and it never panics, so a failed checkpoint cannot stop the TUI.
    pub fn save(&self, path: &Path) -> bool {
        let Some(bytes) = serde_json::to_string_pretty(&sorted_keys(&self.to_dict())).ok() else {
            return false;
        };
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            if fs::create_dir_all(dir).is_err() {
                return false;
            }
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = Path::new(&tmp);
        fs::write(tmp, bytes).is_ok() && fs::rename(tmp, path).is_ok()
    }

    /// Python `load()`: the last checkpoint, or `None` when the file is absent, unreadable or not JSON.
    pub fn load(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        value.is_object().then(|| Self::from_dict(&value))
    }

    /// Python `from_dict()`: every known key is read, unknown keys are dropped, and a missing key keeps its default.
    pub fn from_dict(d: &Value) -> Self {
        let mut s = Self::default();
        let Some(obj) = d.as_object() else {
            return s;
        };
        let f = |k: &str| obj.get(k).and_then(Value::as_f64);
        let i = |k: &str| obj.get(k).and_then(Value::as_i64);
        let b = |k: &str| obj.get(k).and_then(Value::as_bool);
        let t = |k: &str| obj.get(k).and_then(Value::as_str).map(str::to_string);
        if let Some(v) = f("speed") {
            s.speed = v;
        }
        if let Some(v) = f("sample_speed") {
            s.sample_speed = v;
        }
        if let Some(v) = i("window_divider") {
            s.window_divider = v;
        }
        if let Some(v) = i("sample_length_ms") {
            s.sample_length_ms = v;
        }
        if let Some(arr) = obj.get("tracks").and_then(Value::as_array) {
            s.tracks = arr
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|t| {
                    Some(TrackSpec {
                        low: t.get("low")?.as_i64()?,
                        high: t.get("high")?.as_i64()?,
                        source2: t.get("source2").and_then(Value::as_bool).unwrap_or(false),
                        bypass: t.get("bypass").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect();
        }
        if let Some(v) = t("output_dir") {
            s.output_dir = v;
        }
        if let Some(v) = t("mode") {
            s.mode = v;
        }
        if let Some(v) = i("euclid_k") {
            s.euclid_k = v;
        }
        if let Some(v) = i("euclid_n") {
            s.euclid_n = v;
        }
        if let Some(v) = t("pattern_spec") {
            s.pattern_spec = v;
        }
        if let Some(v) = obj.get("cycle_beats") {
            s.cycle_beats = v.as_f64();
        }
        if let Some(v) = i("pattern_rot") {
            s.pattern_rot = v;
        }
        if let Some(v) = t("accents_spec") {
            s.accents_spec = v;
        }
        if let Some(v) = t("streams_spec") {
            s.streams_spec = v;
        }
        if let Some(v) = t("lib_policy") {
            s.lib_policy = v;
        }
        if let Some(v) = i("lib_clusters") {
            s.lib_clusters = v;
        }
        if let Some(v) = b("snap") {
            s.snap = v;
        }
        if let Some(v) = f("swing") {
            s.swing = v;
        }
        if let Some(v) = b("fill") {
            s.fill = v;
        }
        if let Some(v) = f("fill_gain_db") {
            s.fill_gain_db = v;
        }
        if let Some(v) = b("wav_export") {
            s.wav_export = v;
        }
        if let Some(v) = b("verbose") {
            s.verbose = v;
        }
        if let Some(v) = b("self_feed") {
            s.self_feed = v;
        }
        if let Some(v) = t("source_path") {
            s.source_path = v;
        }
        if let Some(v) = t("series_spec") {
            s.series_spec = v;
        }
        if let Some(v) = f("env_pct") {
            s.env_pct = v;
        }
        if let Some(v) = f("reverse_prob") {
            s.reverse_prob = v;
        }
        if let Some(v) = t("source2_path") {
            s.source2_path = v;
        }
        if let Some(v) = b("uxn_enabled") {
            s.uxn_enabled = v;
        }
        if let Some(v) = t("uxn_rom_path") {
            s.uxn_rom_path = v;
        }
        if let Some(v) = i("uxn_ticks") {
            s.uxn_ticks = v;
        }
        if let Some(v) = b("uxn_feedback") {
            s.uxn_feedback = v;
        }
        if let Some(v) = obj.get("seed") {
            s.seed = v.clone();
        }
        if let Some(v) = b("low_memory") {
            s.low_memory = v;
        }
        s
    }
}

/// The value with every object's keys in sorted order (Python `sort_keys=True`), whatever the map type does.
fn sorted_keys(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut entries: Vec<(&String, &Value)> = m.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = Map::new();
            for (k, val) in entries {
                out.insert(k.clone(), sorted_keys(val));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted_keys).collect()),
        other => other.clone(),
    }
}
