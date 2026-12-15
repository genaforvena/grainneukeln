//! The LAN pult of the Rust port (Python `pult/server.py`).
//!
//! Split as in Python: `Pult` holds the state and the read models and no HTTP; `route` is the pure request
//! dispatch (token gate, routes, refusals) and is testable without a socket; `serve` speaks HTTP/1.1 over
//! `std::net`. No crate beyond `serde_json` and the workspace's own crates.
//!
//! Wired: `POST /api/amc` (the amc grammar in `gk_tui::amc`, saved to the shared checkpoint); `POST /api/source`
//! for a local file or a URL (resolved as Python's `resolve_source`; a URL is fetched by the native YouTube
//! download, no external program, then decoded and beat-tracked on a background thread by `gk_cutter::load`,
//! busy while it runs); record start/stop/cancel through `record.rs`; and the refusals the Python pult gives with
//! no recorder and no source: `record/stop` and `record/cancel` while idle (409 "not recording") and `run` with no
//! source (409 "No source loaded"). Not wired yet, answered 501 with the route named: Uxn grinds (and the amc
//! lines the TUI does not map). A 501 is never a silent no-op.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::UNIX_EPOCH;

pub mod record;
use gk_tui::app::RenderRunner;
use gk_tui::run_panel;
use gk_tui::session::SessionState;
use serde_json::{json, Value};

pub const DEFAULT_PORT: u16 = 8731;
/// The phone page, the same file the Python pult serves. Compiled in, so the binary carries it.
pub const PAGE: &[u8] = include_bytes!("../page.html");
/// Largest request body the pult reads. The POST bodies are a few words; anything bigger is refused.
pub const MAX_BODY: usize = 64 * 1024;
/// The POST routes the Python pult has. Rust answers each with 501 until it is wired.
pub const POST_ROUTES: [&str; 6] = [
    "/api/record/start",
    "/api/record/stop",
    "/api/record/cancel",
    "/api/source",
    "/api/amc",
    "/api/run",
];

/// Python `safe_join`: resolve `rel` under `root` by REALPATH, never by prefix. `None` when the target does not
/// exist, is the root itself, or resolves outside the root (through `..` or a symlink).
pub fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let root_real = fs::canonicalize(root).ok()?;
    let target = fs::canonicalize(root.join(rel)).ok()?;
    if target == root_real || !target.starts_with(&root_real) {
        return None;
    }
    Some(target)
}

/// Constant-time token comparison (Python `secrets.compare_digest`): no early exit on the first differing byte.
pub fn token_matches(supplied: &str, expected: &str) -> bool {
    let (a, b) = (supplied.as_bytes(), expected.as_bytes());
    if a.len() != b.len() {
        // Length is not secret here (Python compare_digest also returns False early on a length mismatch).
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Python `_address_rank`: lower sorts first. RFC1918 is what a phone on the Wi-Fi reaches; CGNAT (100.64/10,
/// Tailscale) is real but offered last; link-local means DHCP failed.
pub fn address_rank(ip: &str) -> u8 {
    if ip.starts_with("192.168.") {
        return 0;
    }
    if ip.starts_with("10.") {
        return 1;
    }
    let second: Option<u8> = ip.split('.').nth(1).and_then(|s| s.parse().ok());
    if ip.starts_with("172.") && matches!(second, Some(16..=31)) {
        return 1;
    }
    if ip.starts_with("100.") && matches!(second, Some(64..=127)) {
        return 4;
    }
    if ip.starts_with("169.254.") {
        return 6;
    }
    if second.is_none() {
        return 5;
    }
    3
}

/// The addresses ordered best-for-a-phone first (a stable sort, so equal ranks keep the host's order).
pub fn sort_for_phone(mut addrs: Vec<String>) -> Vec<String> {
    addrs.sort_by_key(|a| address_rank(a));
    addrs
}

/// Python `_connect_trick`: the source address the routing table picks for the outside world. No packet is sent.
/// A fallback only: on a node with a VPN or overlay it answers with the overlay's address.
pub fn connect_trick() -> Vec<String> {
    let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    if sock.connect("10.255.255.255:1").is_err() {
        return Vec::new();
    }
    match sock.local_addr().map(|a| a.ip()) {
        Ok(std::net::IpAddr::V4(v4)) => vec![v4.to_string()],
        _ => Vec::new(),
    }
}

/// Python `lan_addresses` parsing, from the kernel's routing trie (`/proc/net/fib_trie`), so no `ip` process is
/// started. A host address is a `/32 host LOCAL` entry under its `|-- a.b.c.d` line; loopback (127/8) and
/// link-local (169.254/16) are left out, as `ip addr show scope global` leaves them out. Each address once, in
/// file order (`sort_for_phone` orders the result).
pub fn parse_fib_trie(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(addr) = line.strip_prefix("|-- ") {
            pending = Some(addr.trim().to_string());
            continue;
        }
        if line == "/32 host LOCAL" {
            if let Some(addr) = pending.take() {
                let global = !addr.starts_with("127.") && !addr.starts_with("169.254.");
                if global && !found.contains(&addr) {
                    found.push(addr);
                }
            }
        } else {
            pending = None;
        }
    }
    found
}

/// Python `lan_addresses()`: every IPv4 address this host answers on, best-for-a-phone first. Empty rather than a
/// guess: the caller then prints the bind address, never a URL that cannot work. Off Linux there is no fib_trie, which
/// is not an error here: the routing answer still counts.
pub fn lan_addresses() -> Vec<String> {
    let mut found = std::fs::read_to_string("/proc/net/fib_trie")
        .map(|text| parse_fib_trie(&text))
        .unwrap_or_default();
    for addr in connect_trick() {
        if !found.contains(&addr) {
            found.push(addr);
        }
    }
    sort_for_phone(found)
}

/// Python `serve()`'s banner: where a phone opens the pult. `addrs` is the host's addresses (or the bind host when
/// it is a fixed address); empty means the URL uses the bind address and says so.
pub fn banner(
    output_dir: &str,
    host: &str,
    port: u16,
    token: &str,
    addrs: &[String],
) -> Vec<String> {
    let mut lines = vec![
        "grainneukeln pult".to_string(),
        format!("  output   {output_dir}"),
    ];
    match addrs.first() {
        Some(first) => {
            lines.push(format!("  open     http://{first}:{port}/?t={token}"));
            for extra in &addrs[1..] {
                lines.push(format!("  or       http://{extra}:{port}/?t={token}"));
            }
        }
        None => {
            lines.push(format!("  open     http://{host}:{port}/?t={token}"));
            lines.push(
                "  (could not read this host's addresses — the URL above uses the bind address)"
                    .to_string(),
            );
        }
    }
    lines.push(
        "  LAN only. The token is in the URL; anyone who can reach this port and has it can \
         record and grind on this machine."
            .to_string(),
    );
    lines
}

/// The pult's own state and read models. Holds no HTTP.
pub struct Pult {
    pub output_dir: PathBuf,
    pub session_path: PathBuf,
    pub state: SessionState,
    pub message: String,
    pub error: Option<String>,
    /// Python `self.busy`: `"loading"` while a source decodes, else `None`. A second load or a grind is refused while set.
    pub busy: Option<String>,
    /// Renders one WAV for `POST /api/run` (the gk binary beside this one, as the TUI's Ctrl+R uses).
    /// `None` leaves the route at 501 (or the 409 refusals), so a pult without an engine says so.
    pub runner: Option<RenderRunner>,
    /// The take in progress (Python `self.recorder`); `None` when idle.
    pub take: Option<gk_capture::Take>,
    /// When the take started, for `elapsed` in the state.
    pub record_started: Option<std::time::Instant>,
    /// The device the take was asked for (`None` is the default source), echoed in its measurement as Python does.
    pub take_device: Option<String>,
    /// Python `self.last_take`: the measurement of the last stopped take. Kept across cancel and a later start.
    pub last_take: Option<Value>,
    /// Finds a binary on PATH for the capture ladder. Injected so a test can say "no recorder installed".
    pub which: fn(&str) -> Option<String>,
    /// Fetches a URL source into `output_dir` and returns the file (the CLI's `resolve_source`: native
    /// YouTube download, no external program). Injected so a test never reaches the network.
    pub fetch_url: Option<Arc<DownloadFn>>,
}

/// Fetches a URL source into a directory and returns the downloaded file (the CLI's `DownloadFn`).
pub type DownloadFn = dyn Fn(&str, &Path) -> Result<PathBuf, String> + Send + Sync;

/// One render of a grind: its amc tokens and, for a series combination, the label the file is named by.
#[derive(Debug, Clone, PartialEq)]
pub struct GrindStep {
    pub tokens: Vec<String>,
    pub label: Option<String>,
}

/// The renders a series spec (`l [120,250]`) expands to, as the TUI's `run_series` builds them: each combination is
/// the base amc line with the combination's own tokens after it, labelled by `describe_combination`.
pub fn series_steps(base: &[String], spec: &str) -> Result<Vec<GrindStep>, String> {
    let mut tokens = vec!["amc".to_string()];
    tokens.extend(spec.split_whitespace().map(str::to_string));
    let combos = gk_series::expand_amc_series(&tokens).map_err(|e| e.to_string())?;
    Ok(combos
        .iter()
        .map(|combo| {
            let mut full = base.to_vec();
            full.extend(combo[1..].iter().cloned());
            GrindStep {
                tokens: full,
                label: Some(gk_series::describe_combination(&combo[1..])),
            }
        })
        .collect())
}

/// What `POST /api/run` hands the worker thread: the render's inputs, taken from the state under the lock.
pub struct GrindJob {
    pub source: String,
    /// One render per step, in order: a single grind is one step; a series is one step per combination, labelled
    /// as the TUI labels its files (`gk_series::describe_combination`).
    pub steps: Vec<GrindStep>,
    pub dest: String,
    /// Python `wav_export`: write the WAV beside the MP3 (off writes the MP3 only).
    pub wav_export: bool,
}

impl Pult {
    /// Python `Pult.__init__`: load the shared TUI checkpoint (or the defaults), point it at this output dir, and
    /// never carry a loaded cutter over (`loaded` is false until a source loads).
    pub fn new(output_dir: &Path, session_path: &Path) -> Self {
        let mut state = SessionState::load(session_path).unwrap_or_default();
        let output_dir = output_dir.to_path_buf();
        state.output_dir = output_dir.to_string_lossy().into_owned();
        state.loaded = false;
        Self {
            output_dir,
            session_path: session_path.to_path_buf(),
            state,
            message: "ready".into(),
            error: None,
            busy: None,
            runner: None,
            take: None,
            record_started: None,
            take_device: None,
            last_take: None,
            which: record::which_on_path,
            fetch_url: Some(Arc::new(|url: &str, dir: &Path| {
                gk_youtube::download_native(url, dir)
            })),
        }
    }

    /// Python `_listing`: regular files with the extension, newest first, capped at `limit`.
    pub fn listing(root: &Path, exts: &[&str], limit: usize) -> Vec<Value> {
        let Ok(entries) = fs::read_dir(root) else {
            return Vec::new();
        };
        let mut rows: Vec<(i64, Value)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if !exts.iter().any(|e| lower.ends_with(e)) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            rows.push((
                mtime,
                json!({"name": name, "size": meta.len(), "mtime": mtime}),
            ));
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        rows.into_iter().take(limit).map(|(_, v)| v).collect()
    }

    pub fn outputs(&self) -> Vec<Value> {
        Self::listing(&self.output_dir, &[".mp3", ".wav"], 30)
    }

    pub fn takes(&self) -> Vec<Value> {
        Self::listing(&self.output_dir.join("recordings"), &[".wav"], 15)
    }

    /// Python `Pult.resolve_source`: an absolute path or a URL passes through; a relative path that exists under the
    /// output dir (realpath jail) resolves there; anything else passes through unchanged for the loader to refuse.
    pub fn resolve_source(&self, value: &str) -> Result<String, String> {
        let value = value.trim();
        if value.is_empty() {
            return Err("nothing to load".into());
        }
        if value.starts_with("http://")
            || value.starts_with("https://")
            || Path::new(value).is_absolute()
        {
            return Ok(value.to_string());
        }
        match safe_join(&self.output_dir, value) {
            Some(candidate) if candidate.is_file() => Ok(candidate.to_string_lossy().into_owned()),
            _ => Ok(value.to_string()),
        }
    }

    /// Python `Pult.load_source`, the synchronous half: refuse while busy, mark `loading`, and return the path the
    /// background load must open. The decode itself runs off the lock (see `source_route`).
    pub fn begin_load(&mut self, value: &str) -> Result<String, String> {
        let path = self.resolve_source(value)?;
        if let Some(busy) = &self.busy {
            return Err(format!("busy: {busy}"));
        }
        self.busy = Some("loading".into());
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        self.message = format!("loading {name}…");
        self.error = None;
        Ok(path)
    }

    /// Python `Pult._load_worker`, the state half: on success the source is loaded with its beat-derived sample
    /// length (kept if one is set); on failure the error is the status line. Either way busy clears and the
    /// checkpoint is saved.
    pub fn finish_load(
        &mut self,
        path: &str,
        result: Result<gk_cutter::load::LoadedCutter, String>,
    ) {
        match result {
            Ok(cutter) => {
                self.state.loaded = true;
                self.state.source_path = path.to_string();
                let base = if cutter.beat > 0 {
                    cutter.beat
                } else {
                    cutter.step
                };
                if base > 0 && self.state.sample_length_ms == 0 {
                    self.state.sample_length_ms = base;
                }
                let name = Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.message = format!("✓ loaded {name} · {} beats", cutter.beats.len());
                self.error = None;
            }
            Err(e) => {
                let error = format!("load failed: {e}");
                self.message = error.clone();
                self.error = Some(error);
            }
        }
        self.busy = None;
        self.state.save(&self.session_path);
    }

    /// Python `Pult.apply_amc`: parse the line onto the state, save the shared checkpoint, and report the errors in
    /// the status line the phone polls, so a typo cannot look like an applied setting. Partial apply is the amc
    /// grammar's own (`gk_tui::amc::apply_amc`).
    pub fn apply_amc(&mut self, line: &str) -> Value {
        let errors = gk_tui::amc::apply_amc(&mut self.state, line);
        self.state.save(&self.session_path);
        if errors.is_empty() {
            self.error = None;
            self.message = format!("amc {}", gk_tui::amc::format_amc(&self.state, false));
        } else {
            let joined = errors.join("; ");
            self.message = format!("amc: {joined}");
            self.error = Some(joined);
        }
        json!({"amc": gk_tui::amc::format_amc(&self.state, false), "errors": errors})
    }

    /// Python `Pult.run()`, the state half: refuse while busy or when the Run gate refuses (`is_runnable`), else mark the
    /// grind busy and return the render's inputs. Series spec, Uxn and the amc lines the TUI does not map are refused
    /// with their reason, so the caller answers 501 for them rather than rendering something else.
    pub fn begin_grind(&mut self) -> Result<GrindJob, (u16, String)> {
        if let Some(busy) = &self.busy {
            return Err((409, format!("busy: {busy}")));
        }
        let rom_exists = |p: &str| Path::new(p).is_file();
        if let Err(reason) = self.state.is_runnable(rom_exists) {
            return Err((409, reason));
        }
        if self.state.uxn_enabled {
            return Err((
                501,
                "Uxn grinds are not wired in the Rust pult yet; use the Python pult until they are"
                    .into(),
            ));
        }
        let tokens = run_panel::amc_tokens(&self.state)
            .map_err(|e| (501, format!("{e}; the Rust pult cannot grind it yet")))?;
        let spec = self.state.series_spec.trim();
        let steps = if spec.is_empty() {
            vec![GrindStep {
                tokens,
                label: None,
            }]
        } else {
            series_steps(&tokens, spec).map_err(|e| (501, format!("series: {e}")))?
        };
        self.busy = Some("grinding".into());
        self.error = None;
        self.message = "grinding…".into();
        Ok(GrindJob {
            source: self.state.source_path.clone(),
            steps,
            dest: self.output_dir.to_string_lossy().into_owned(),
            wav_export: self.state.wav_export,
        })
    }

    /// Python `Pult._run_worker`, the state half: the rendered path, or the error the phone shows; busy clears.
    pub fn finish_grind(&mut self, result: Result<String, String>) {
        match result {
            Ok(path) => {
                let name = Path::new(&path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                self.message = format!("✓ {name}");
                self.error = None;
            }
            Err(e) => {
                let error = format!("grind failed: {e}");
                self.message = error.clone();
                self.error = Some(error);
            }
        }
        self.busy = None;
    }

    /// Python `Pult.snapshot()`, key for key. `recording`, `elapsed` and `backend` follow the take in progress.
    /// Python `Pult.devices`: the capture sources the audio server offers (`[{id, name, monitor}]`).
    pub fn devices(&self) -> Vec<Value> {
        gk_capture::list_devices(self.which, gk_capture::run_stdout)
            .into_iter()
            .map(|s| json!({"id": s.id, "name": s.id, "monitor": s.monitor}))
            .collect()
    }

    pub fn snapshot(&self) -> Value {
        let source = Path::new(&self.state.source_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        json!({
            "recording": self.take.is_some(),
            "elapsed": self.record_started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0),
            "backend": self.take.as_ref().map(|t| t.backend),
            "busy": self.busy,
            "progress": 0.0,
            "message": self.message,
            "error": self.error,
            "source": source,
            "source_loaded": self.state.loaded,
            "sample_length_ms": self.state.sample_length_ms,
            "mode": self.state.mode,
            "last_output": null,
            "last_take": self.last_take.clone().unwrap_or(Value::Null),
            "amc": gk_tui::amc::format_amc(&self.state, false),
            "outputs": self.outputs(),
            "takes": self.takes(),
            "devices": self.devices(),
        })
    }
}

/// One parsed request. `query_token` is the `t=` parameter, `header_token` the `X-Pult-Token` header.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query_token: Option<String>,
    pub header_token: Option<String>,
    pub body: Vec<u8>,
}

/// A response body: bytes, or a file the server streams (audio).
#[derive(Debug)]
pub enum Body {
    Bytes(Vec<u8>),
    File(PathBuf),
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Body,
}

impl Response {
    fn json(status: u16, value: &Value) -> Self {
        Response {
            status,
            content_type: "application/json",
            body: Body::Bytes(value.to_string().into_bytes()),
        }
    }
}

fn authed(req: &Request, expected: &str) -> bool {
    let supplied = req
        .header_token
        .clone()
        .or_else(|| req.query_token.clone())
        .unwrap_or_default();
    token_matches(&supplied, expected)
}

/// The pure dispatch: the same order as Python's `do_GET` / `do_POST`. The page is open; everything else needs the
/// token first, so an unauthenticated probe learns nothing about routes.
pub fn route(pult: &mut Pult, token: &str, req: &Request) -> Response {
    let path = req.path.as_str();
    if req.method == "GET" && (path == "/" || path == "/index.html") {
        return Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: Body::Bytes(PAGE.to_vec()),
        };
    }
    let deny = || Response::json(403, &json!({"error": "bad or missing token"}));
    if !authed(req, token) {
        return deny();
    }
    match req.method.as_str() {
        "GET" => {
            if path == "/api/state" {
                return Response::json(200, &pult.snapshot());
            }
            if let Some(name) = path.strip_prefix("/audio/") {
                return audio(pult, name);
            }
            Response::json(404, &json!({"error": "no such route"}))
        }
        "POST" => {
            if !POST_ROUTES.contains(&path) {
                return Response::json(404, &json!({"error": "no such route"}));
            }
            let payload: Value = match serde_json::from_slice(if req.body.is_empty() {
                b"{}"
            } else {
                &req.body
            }) {
                Ok(v) => v,
                Err(_) => return Response::json(400, &json!({"error": "bad json"})),
            };
            if let Some((status, body)) = record::record_post(pult, path, &payload) {
                return Response::json(status, &body);
            }
            if path == "/api/run" && !pult.state.loaded {
                return Response::json(
                    409,
                    &json!({
                        "ok": false,
                        "error": "No source loaded — enter a file/URL in Source and press Enter",
                        "state": pult.snapshot(),
                    }),
                );
            }
            if path == "/api/amc" {
                let line = payload
                    .get("line")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let result = pult.apply_amc(&line);
                return Response::json(
                    200,
                    &json!({"ok": true, "result": result, "state": pult.snapshot()}),
                );
            }
            Response::json(
                501,
                &json!({
                    "ok": false,
                    "error": format!("{path} is not wired in the Rust pult yet; use the Python pult until it is"),
                    "state": pult.snapshot(),
                }),
            )
        }
        _ => Response::json(405, &json!({"error": "method not allowed"})),
    }
}

fn audio(pult: &Pult, name: &str) -> Response {
    let Some(target) = safe_join(&pult.output_dir, name).filter(|t| t.is_file()) else {
        return Response::json(404, &json!({"error": "not found"}));
    };
    let lower = target.to_string_lossy().to_ascii_lowercase();
    let content_type = if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else {
        "audio/wav"
    };
    Response {
        status: 200,
        content_type,
        body: Body::File(target),
    }
}

/// Read one HTTP/1.1 request. Headers are case-insensitive; only `Content-Length` and the two token carriers matter.
pub fn read_request(stream: &TcpStream) -> std::io::Result<Option<Request>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (target.to_string(), ""),
    };
    let query_token = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("t=").map(|v| v.to_string()));
    let mut header_token = None;
    let mut length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "x-pult-token" => header_token = Some(v.to_string()),
                "content-length" => length = v.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    if length > MAX_BODY {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "body too large",
        ));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(Request {
        method: method.to_string(),
        path,
        query_token,
        header_token,
        body,
    }))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        413 => "Payload Too Large",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        501 => "Not Implemented",
        _ => "Status",
    }
}

fn write_response(stream: &mut TcpStream, resp: Response) -> std::io::Result<()> {
    let len = match &resp.body {
        Body::Bytes(b) => b.len() as u64,
        Body::File(p) => fs::metadata(p)?.len(),
    };
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        resp.status,
        reason(resp.status),
        resp.content_type,
        len
    )?;
    match resp.body {
        Body::Bytes(b) => stream.write_all(&b)?,
        Body::File(p) => {
            // A phone that navigates away mid-stream is not an error (Python swallows BrokenPipe the same way).
            let mut fh = fs::File::open(p)?;
            let _ = std::io::copy(&mut fh, stream);
        }
    }
    stream.flush()
}

/// `POST /api/source` needs the shared state again from a background thread, so it is started here, where the
/// `Arc` is available. `None` means "not this route, or not authed": the ordinary `route` answers it.
fn source_route(pult: &Arc<Mutex<Pult>>, token: &str, req: &Request) -> Option<Response> {
    if req.method != "POST" || req.path != "/api/source" || !authed(req, token) {
        return None;
    }
    let payload: Value = serde_json::from_slice(if req.body.is_empty() {
        b"{}"
    } else {
        &req.body
    })
    .ok()?;
    let value = payload
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let Ok(mut guard) = pult.lock() else {
        return Some(Response::json(
            500,
            &json!({"error": "pult state is poisoned"}),
        ));
    };
    let fetch = if value.starts_with("http://") || value.starts_with("https://") {
        // The Python loader downloads a URL before decoding it. A pult with no fetcher says so instead of
        // failing as a bad file.
        match guard.fetch_url.clone() {
            Some(fetch) => Some((fetch, value.clone())),
            None => {
                let state = guard.snapshot();
                return Some(Response::json(
                    501,
                    &json!({"ok": false, "error": "URL sources are not wired in this pult; load a file", "state": state}),
                ));
            }
        }
    } else {
        None
    };
    match guard.begin_load(&value) {
        Err(e) => {
            let status = if e.starts_with("busy") || e == "nothing to load" {
                409
            } else {
                400
            };
            Some(Response::json(
                status,
                &json!({"ok": false, "error": e, "state": guard.snapshot()}),
            ))
        }
        Ok(path) => {
            let shared = Arc::clone(pult);
            let worker_path = path.clone();
            let dir = guard.output_dir.clone();
            thread::spawn(move || {
                let worker_path = match fetch {
                    Some((fetch, url)) => match fetch(&url, &dir) {
                        Ok(file) => file.to_string_lossy().into_owned(),
                        Err(e) => {
                            if let Ok(mut p) = shared.lock() {
                                p.finish_load(&url, Err(format!("download failed: {e}")));
                            }
                            return;
                        }
                    },
                    None => worker_path,
                };
                let result = gk_cutter::load::load_cutter(&worker_path);
                if let Ok(mut p) = shared.lock() {
                    p.finish_load(&worker_path, result);
                }
            });
            Some(Response::json(
                200,
                &json!({"ok": true, "result": {"loading": path}, "state": guard.snapshot()}),
            ))
        }
    }
}

/// The worker's body: each step in order, through the same runner the TUI uses. The answer is the last path that
/// rendered; a failed step stops the series and its reason is the answer, as the TUI's series does.
fn render_steps(runner: RenderRunner, job: &GrindJob) -> Result<String, String> {
    let mut last = Err("no renders to run".to_string());
    for step in &job.steps {
        let path = runner(
            &job.source,
            &step.tokens,
            &job.dest,
            step.label.as_deref(),
            job.wav_export,
        )?;
        last = Ok(path);
    }
    last
}

/// `POST /api/run` with an engine wired: the render runs on a background thread, as the Python worker does, and the
/// answer is the state at start. `None` when there is no engine or the request is not this route or not authed.
fn run_route(pult: &Arc<Mutex<Pult>>, token: &str, req: &Request) -> Option<Response> {
    if req.method != "POST" || req.path != "/api/run" || !authed(req, token) {
        return None;
    }
    let mut guard = pult.lock().ok()?;
    let runner = guard.runner?;
    Some(match guard.begin_grind() {
        Err((status, error)) => Response::json(
            status,
            &json!({"ok": false, "error": error, "state": guard.snapshot()}),
        ),
        Ok(job) => {
            let shared = Arc::clone(pult);
            thread::spawn(move || {
                let result = render_steps(runner, &job);
                if let Ok(mut p) = shared.lock() {
                    p.finish_grind(result);
                }
            });
            Response::json(
                200,
                &json!({"ok": true, "result": {"running": true}, "state": guard.snapshot()}),
            )
        }
    })
}

fn handle(pult: &Arc<Mutex<Pult>>, token: &str, mut stream: TcpStream) {
    let resp = match read_request(&stream) {
        Ok(Some(req)) => {
            // The log names the path, never the token (Python strips the query for the same reason).
            let resp =
                match source_route(pult, token, &req).or_else(|| run_route(pult, token, &req)) {
                    Some(resp) => resp,
                    None => match pult.lock() {
                        Ok(mut pult) => route(&mut pult, token, &req),
                        Err(_) => Response::json(500, &json!({"error": "pult state is poisoned"})),
                    },
                };
            eprintln!("[pult] {} {} {}", req.method, req.path, resp.status);
            resp
        }
        Ok(None) => return,
        Err(_) => Response::json(413, &json!({"error": "request too large or unreadable"})),
    };
    let _ = write_response(&mut stream, resp);
}

/// Serve on a bound listener, one thread per connection. The state sits behind a mutex: each request takes it for
/// its own route, so writes (amc now; the others as they are wired) are serialised.
pub fn serve_listener(listener: TcpListener, pult: Pult, token: String) {
    let pult = Arc::new(Mutex::new(pult));
    let token = Arc::new(token);
    for stream in listener.incoming().flatten() {
        let (pult, token) = (Arc::clone(&pult), Arc::clone(&token));
        thread::spawn(move || handle(&pult, &token, stream));
    }
}

/// Python `secrets.token_urlsafe(9)`: 9 bytes from the OS generator, base64url without padding (12 characters).
pub fn random_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 9];
    getrandom::fill(&mut bytes)?;
    Ok(base64url(&bytes))
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests;
