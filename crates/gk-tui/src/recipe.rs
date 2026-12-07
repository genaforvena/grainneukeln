//! The one-line recipe written to the crash log (Python `tui/engine.py` `_config_to_recipe`): the amc-string
//! equivalent of the config, mode-aware, so the operator reads which setting bombed. Only the attributes the recipe
//! reads are here; the crash record itself (stamp, source, traceback) is a later slice.

/// One band channel. A bypass channel is the absent-`c` default and is never named in the recipe.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    pub low_pass: i64,
    pub high_pass: i64,
    pub bypass: bool,
}

/// The attributes of an automixer config that the recipe reads (Python `AutoMixerConfig`).
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeConfig {
    pub mode: String,
    pub sample_length: f64,
    pub window_divider: i64,
    pub sample_speed: f64,
    pub speed: f64,
    pub channels: Vec<Channel>,
    pub fill: bool,
    pub fill_gain_db: f64,
    pub euclid_k: i64,
    pub euclid_n: i64,
    /// `Some` when an explicit pattern replaced the euclidean generator (`pat`).
    pub pattern: Option<Vec<bool>>,
    pub pattern_label: Option<String>,
    pub cycle_beats: Option<f64>,
    /// Non-empty when an accent map is set (`acc`).
    pub accents: Vec<f64>,
    pub streams: Option<String>,
    pub lib_policy: String,
    pub lib_clusters: i64,
    pub snap: bool,
    pub swing: f64,
    pub seed: Option<i64>,
}

impl Default for RecipeConfig {
    /// The defaults the oracle's golden generator uses (`make_crash_record_reference.py` `cfg()`).
    fn default() -> Self {
        Self {
            mode: "rw".into(),
            sample_length: 250.0,
            window_divider: 2,
            sample_speed: 1.0,
            speed: 1.0,
            channels: vec![Channel {
                low_pass: 0,
                high_pass: 15000,
                bypass: true,
            }],
            fill: true,
            fill_gain_db: -6.0,
            euclid_k: 3,
            euclid_n: 8,
            pattern: None,
            pattern_label: None,
            cycle_beats: Some(1.0),
            accents: Vec::new(),
            streams: None,
            lib_policy: "similarity".into(),
            lib_clusters: 6,
            snap: false,
            swing: 0.0,
            seed: None,
        }
    }
}

/// Python `_config_to_recipe`.
pub fn config_to_recipe(cfg: &RecipeConfig) -> String {
    let mut parts = vec![
        format!("m-{}", cfg.mode),
        format!("l{}", cfg.sample_length.trunc() as i64),
    ];
    if cfg.window_divider != 1 {
        parts.push(format!("w{}", cfg.window_divider));
    }
    if cfg.sample_speed != 1.0 {
        parts.push(format!("ss{}", py_float(cfg.sample_speed)));
    }
    if cfg.speed != 1.0 {
        parts.push(format!("s{}", py_float(cfg.speed)));
    }
    let named: Vec<String> = cfg
        .channels
        .iter()
        .filter(|c| !c.bypass)
        .map(|c| format!("{}-{}", c.low_pass, c.high_pass))
        .collect();
    if !named.is_empty() {
        parts.push(format!("c{}", named.join("_")));
    }
    if cfg.mode == "q" {
        if let Some(pattern) = &cfg.pattern {
            let label = cfg
                .pattern_label
                .clone()
                .unwrap_or_else(|| pattern.iter().map(|&v| if v { 'x' } else { '.' }).collect());
            parts.push(format!("pat-{label}"));
            // An explicit cycle replaced the euclidean generator, so k and n are not written.
            if let Some(c) = cfg.cycle_beats.filter(|c| *c != 0.0 && *c != 1.0) {
                parts.push(format!("cyc{}", py_g(c)));
            }
            if !cfg.accents.is_empty() {
                parts.push("acc".into());
            }
        } else {
            if cfg.euclid_k != 0 {
                parts.push(format!("k{}", cfg.euclid_k));
            }
            if cfg.euclid_n != 0 {
                parts.push(format!("n{}", cfg.euclid_n));
            }
        }
        if !cfg.fill {
            parts.push("no-fill".into());
        }
        if cfg.fill_gain_db != -6.0 {
            parts.push(format!("filldb{}", py_float(cfg.fill_gain_db)));
        }
    }
    if cfg.mode == "poly" {
        if let Some(streams) = cfg.streams.as_deref().filter(|s| !s.is_empty()) {
            parts.push(format!("st{streams}"));
        }
    }
    if cfg.mode == "lib" {
        parts.push(format!("pol-{}", cfg.lib_policy));
        parts.push(format!("clu{}", cfg.lib_clusters));
    }
    if cfg.snap {
        parts.push("snap".into());
    }
    if cfg.swing != 0.0 {
        parts.push(format!("sw{}", py_float(cfg.swing)));
    }
    if let Some(seed) = cfg.seed {
        parts.push(format!("seed{seed}"));
    }
    parts.join(" ")
}

/// Python `str(float)` for the values a recipe shows: `0.5`, `2.0`, `-3.0`.
fn py_float(v: f64) -> String {
    format!("{v:?}")
}

/// Python `format(v, "g")` for whole and simple fractional values: `2.0` is `2`, `0.5` stays `0.5`.
fn py_g(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}
