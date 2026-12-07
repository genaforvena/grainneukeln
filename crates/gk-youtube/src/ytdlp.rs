//! The external `yt-dlp` process of Python `youtube/search.py` `search()` and
//! `youtube/downloader.py` `download_video()`. yt-dlp is an optional external program, not a
//! crate: it is run by name (`GK_YTDLP` overrides the name, default `yt-dlp` on PATH). Its output
//! is read as plain text fields (no JSON parser), so this module adds no dependency.
//!
//! The ranking of the search results is `crate::rank_entries`; this module only runs the process
//! and turns its lines into `Entry` values. The `*_with` functions take the program path so tests
//! can run a fake yt-dlp.

use crate::score::{rank_entries, Entry, Ranked};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Field separator in the `--print` template. U+001F never occurs in a yt-dlp field in practice.
const FIELD_SEP: char = '\u{1f}';

/// Progress line prefix; `--progress-template` makes yt-dlp print downloaded and total bytes,
/// so the percentage is computed the way Python `progress_hook` computes it (from bytes).
const PROGRESS_TAG: &str = "GKPROG";

/// The yt-dlp program name: `GK_YTDLP` if set, else `yt-dlp`.
pub fn program() -> String {
    std::env::var("GK_YTDLP").unwrap_or_else(|_| "yt-dlp".to_string())
}

/// Python `search()`: `ytsearch{n}:{query}` through yt-dlp, then `rank_entries`.
/// Errors are the Python `RuntimeError` text ("YouTube search failed: ...").
pub fn search(query: &str, n: usize) -> Result<Vec<Ranked>, String> {
    search_with(&program(), query, n)
}

/// `search` with an explicit program path.
pub fn search_with(program: &str, query: &str, n: usize) -> Result<Vec<Ranked>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let template = [
        "%(id)s",
        "%(title)s",
        "%(channel)s",
        "%(uploader)s",
        "%(duration)s",
        "%(view_count)s",
    ]
    .join(&FIELD_SEP.to_string());
    let search_arg = format!("ytsearch{n}:{query}");
    let args = [
        "--quiet",
        "--no-warnings",
        "--flat-playlist",
        "--skip-download",
        "--print",
        template.as_str(),
        search_arg.as_str(),
    ];
    let out = run_capture(program, &args).map_err(|e| format!("YouTube search failed: {e}"))?;
    let entries = parse_search_output(&out);
    Ok(rank_entries(&entries, query))
}

/// One `Entry` per non-empty output line. Empty fields and yt-dlp's `NA` become `None`.
pub fn parse_search_output(text: &str) -> Vec<Option<Entry>> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let f: Vec<&str> = line.split(FIELD_SEP).collect();
            let field = |i: usize| -> Option<String> {
                f.get(i)
                    .filter(|s| !s.is_empty() && **s != "NA")
                    .map(|s| s.to_string())
            };
            Some(Entry {
                url: None,
                id: field(0),
                title: field(1),
                channel: field(2),
                uploader: field(3),
                duration: field(4).and_then(|s| s.parse::<f64>().ok()),
                view_count: field(5).and_then(|s| s.parse::<u64>().ok()),
            })
        })
        .collect()
}

/// Python `download_video()`: fetch `url` as an mp3 into `<output_dir>/downloads/`, and return
/// that file's path. `progress` gets an integer 0..=100 as bytes arrive. Any host yt-dlp
/// supports is accepted (no allowlist). Errors name the host, as the Python does.
pub fn download(
    url: &str,
    output_dir: &Path,
    progress: &mut dyn FnMut(u32),
) -> Result<PathBuf, String> {
    download_with(&program(), url, output_dir, progress)
}

/// `download` with an explicit program path.
pub fn download_with(
    program: &str,
    url: &str,
    output_dir: &Path,
    progress: &mut dyn FnMut(u32),
) -> Result<PathBuf, String> {
    let host = host_of(url).unwrap_or_else(|| "the source".to_string());
    let fail = |why: String| format!("download from {host} failed: {why}");
    let dl_dir = output_dir.join("downloads");
    std::fs::create_dir_all(&dl_dir)
        .map_err(|e| fail(format!("cannot create {}: {e}", dl_dir.display())))?;
    let template = dl_dir.join("%(title)s.%(ext)s");
    let template = template.to_string_lossy().into_owned();
    let progress_template = format!(
        "download:{PROGRESS_TAG} %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s"
    );
    let args = [
        "--no-playlist",
        "--no-warnings",
        "--newline",
        "--progress",
        "--progress-template",
        progress_template.as_str(),
        "-f",
        "bestaudio/best",
        "-x",
        "--audio-format",
        "mp3",
        "--audio-quality",
        "192K",
        "-o",
        template.as_str(),
        "--no-simulate",
        "--print",
        "after_move:filepath",
        url,
    ];

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            fail(format!(
                "cannot run {program}: {e} (yt-dlp must be on PATH)"
            ))
        })?;
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let stderr_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let stdout = child.stdout.take().expect("stdout is piped");
    let mut last_path: Option<String> = None;
    for line in BufReader::new(stdout).lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if let Some(rest) = line.strip_prefix(PROGRESS_TAG) {
            if let Some(pct) = progress_percent(rest) {
                progress(pct);
            }
        } else if !line.trim().is_empty() {
            last_path = Some(line.trim_end().to_string());
        }
    }
    let status = child
        .wait()
        .map_err(|e| fail(format!("wait failed: {e}")))?;
    let err_text = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        return Err(fail(err_text.trim().to_string()));
    }
    let path = last_path
        .map(PathBuf::from)
        .ok_or_else(|| fail("yt-dlp printed no output path".to_string()))?;
    if !path.exists() {
        return Err(fail(format!(
            "download finished but no file at {}",
            path.display()
        )));
    }
    Ok(path)
}

/// Parse the `" <downloaded> <total> <estimate>"` tail of a progress line into 0..=100.
/// Python uses `total_bytes` or `total_bytes_estimate`; `NA` or a missing total gives no value.
fn progress_percent(rest: &str) -> Option<u32> {
    let mut it = rest.split_whitespace();
    let done: f64 = it.next()?.parse().ok()?;
    let total: f64 = it
        .clone()
        .find_map(|s| s.parse::<f64>().ok())
        .filter(|t| *t > 0.0)?;
    let pct = (done * 100.0 / total).trunc();
    Some(pct.clamp(0.0, 100.0) as u32)
}

fn host_of(url: &str) -> Option<String> {
    let (netloc, _, _) = crate::split_url(url)?;
    if netloc.is_empty() {
        None
    } else {
        Some(netloc.to_string())
    }
}

/// Run the program, capture stdout; non-zero exit gives its stderr as the error.
fn run_capture(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run {program}: {e} (yt-dlp must be on PATH)"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
