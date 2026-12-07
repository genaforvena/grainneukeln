//! The yt-dlp process path (`gk_youtube::ytdlp`) against a fake `yt-dlp` shell script, so no network
//! is needed. The fake checks the call shape (search: `ytsearchN:query` last; download: a URL last, the
//! `-o` template under `<dir>/downloads/`) and writes the file the real yt-dlp would name.
#![cfg(unix)]

use gk_youtube::ytdlp::{download_with, parse_search_output, search_with};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Fake scripts are written and exec'd here. A parallel test that forks while another test still
/// holds a write fd to its script makes exec fail with ETXTBSY (os error 26; seen on CI run
/// 47754862146), so the tests that write and run a fake take this lock for their whole body.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-ytdlp-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fake(dir: &Path, body: &str) -> String {
    let path = dir.join("yt-dlp");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

const SEARCH_BODY: &str = r#"
case "$*" in *" ytsearch5:Radiohead - Karma Police") ;; *) echo "bad args: $*" >&2; exit 9;; esac
printf 'cov1\037Karma Police (cover) by fan\037Fan Channel\037Fan\03720\03750\n'
printf 'top1\037Radiohead - Karma Police\037Radiohead - Topic\037Radiohead - Topic\037264\0371000000\n'
printf 'top1\037Radiohead - Karma Police\037Radiohead - Topic\037Radiohead - Topic\037264\0371000000\n'
printf 'x9\037Untitled\037NA\037\037NA\037NA\n'
"#;

#[test]
fn search_ranks_the_official_upload_first_and_dedupes() {
    let _serial = serial();
    let dir = scratch("search");
    // The fake prints top1 twice: rank_entries must dedupe it.
    let prog = fake(&dir, SEARCH_BODY);
    let out = search_with(&prog, "Radiohead - Karma Police", 5).expect("search ok");
    assert_eq!(
        out.first().map(|r| r.url.as_str()),
        Some("https://www.youtube.com/watch?v=top1")
    );
    let top_count = out.iter().filter(|r| r.url.ends_with("top1")).count();
    assert_eq!(top_count, 1, "duplicate video id dropped");
}

#[test]
fn search_reports_a_failing_process_like_python() {
    let _serial = serial();
    let dir = scratch("search-fail");
    let prog = fake(&dir, "echo 'ERROR: network down' >&2; exit 1");
    let err = search_with(&prog, "anything", 5).unwrap_err();
    assert!(err.starts_with("YouTube search failed:"), "{err}");
    assert!(err.contains("network down"), "{err}");
}

#[test]
fn search_missing_program_is_an_error_not_an_empty_list() {
    let _serial = serial();
    let err = search_with("/nonexistent/gk-yt-dlp", "x", 5).unwrap_err();
    assert!(err.contains("cannot run"), "{err}");
}

#[test]
fn empty_query_returns_nothing_without_running_the_program() {
    let _serial = serial();
    let out = search_with("/nonexistent/gk-yt-dlp", "   ", 5).expect("no call");
    assert!(out.is_empty());
}

#[test]
fn parse_search_output_maps_na_and_empty_to_none() {
    let _serial = serial();
    let line = "id1\u{1f}Title\u{1f}NA\u{1f}\u{1f}213.0\u{1f}NA\n";
    let e = parse_search_output(line)[0].clone().unwrap();
    assert_eq!(e.id.as_deref(), Some("id1"));
    assert_eq!(e.title.as_deref(), Some("Title"));
    assert_eq!(e.channel, None);
    assert_eq!(e.uploader, None);
    assert_eq!(e.duration, Some(213.0));
    assert_eq!(e.view_count, None);
}

const DOWNLOAD_BODY: &str = r#"
tmpl=""; prev=""; last=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then tmpl="$a"; fi
  prev="$a"; last="$a"
done
case "$last" in https://example.com/*) ;; *) echo "no url: $last" >&2; exit 9;; esac
dir=$(dirname "$tmpl")
mkdir -p "$dir"
printf 'GKPROG 0 200 NA\n'
printf 'GKPROG 50 200 NA\n'
printf 'GKPROG 200 NA 200\n'
out="$dir/Fake Title.mp3"
: > "$out"
printf '%s\n' "$out"
"#;

#[test]
fn download_writes_into_downloads_and_reports_progress_from_bytes() {
    let _serial = serial();
    let dir = scratch("download");
    let prog = fake(&dir, DOWNLOAD_BODY);
    let mut seen = Vec::new();
    let path = download_with(&prog, "https://example.com/track/1", &dir, &mut |p| {
        seen.push(p)
    })
    .expect("download ok");
    assert_eq!(path, dir.join("downloads").join("Fake Title.mp3"));
    assert!(path.exists());
    assert_eq!(
        seen,
        vec![0, 25, 100],
        "percent from downloaded/total bytes, total falls back to estimate"
    );
}

#[test]
fn download_failure_names_the_host() {
    let _serial = serial();
    let dir = scratch("download-fail");
    let prog = fake(&dir, "echo 'ERROR: 404' >&2; exit 1");
    let err = download_with(&prog, "https://example.com/gone", &dir, &mut |_| {}).unwrap_err();
    assert!(
        err.starts_with("download from example.com failed:"),
        "{err}"
    );
    assert!(err.contains("404"), "{err}");
}

#[test]
fn download_with_no_file_on_disk_is_an_error() {
    let _serial = serial();
    let dir = scratch("download-nofile");
    let prog = fake(&dir, "echo '/nowhere/x.mp3'");
    let err = download_with(&prog, "https://example.com/a", &dir, &mut |_| {}).unwrap_err();
    assert!(err.contains("download finished but no file at"), "{err}");
}
