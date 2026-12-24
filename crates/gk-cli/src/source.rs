//! SOURCE resolution for the script commands: a local audio file is used as it is; a URL is downloaded
//! into `<dest dir>/downloads/` by gk-youtube (no external program); anything else is `artist - track`
//! search text, searched on YouTube and the hit at `pick` (1-based, default 1) downloaded.
//!
//! The rules and their printed lines are the reference CLI's (`main.py` source handling): a failure that
//! the reference prints to stdout (no results, a pick out of range) prints the same line and comes back as
//! an empty `Err` message, so the caller only sets the exit status.

use std::path::{Path, PathBuf};

/// How many results a free-text search asks for (the reference's `DEFAULT_N`).
const SEARCH_N: usize = 12;

/// A YouTube search: the query and the number of hits, as ranked results (native HTTPS).
type SearchFn<'a> = dyn Fn(&str, usize) -> Result<Vec<gk_youtube::score::Ranked>, String> + 'a;
/// Downloads a URL into `<dest>/downloads/` (gk_youtube::download_native appends the subfolder) and
/// returns the file.
type DownloadFn<'a> = dyn Fn(&str, &Path) -> Result<PathBuf, String> + 'a;

/// Resolve SOURCE into a local audio file, downloading beside `dest` when it is a URL or search text.
pub fn resolve(source: &str, dest: &Path, pick: Option<usize>) -> Result<PathBuf, String> {
    resolve_with(
        &|q: &str, n: usize| gk_youtube::native::search(q, n),
        &|url: &str, dest: &Path| gk_youtube::download_native(url, dest),
        source,
        dest,
        pick,
    )
}

/// `resolve` with the search and download injected (tests run fakes).
fn resolve_with(
    search: &SearchFn<'_>,
    download: &DownloadFn<'_>,
    source: &str,
    dest: &Path,
    pick: Option<usize>,
) -> Result<PathBuf, String> {
    // An existing local path is SOURCE literally, never trimmed or treated as URL/search text:
    // `" song.wav"` and `"song.wav "` are valid file names. `symlink_metadata` also sees a broken
    // symlink, so it reaches read_source's `cannot read source` instead of being searched.
    let raw = Path::new(source);
    if raw.is_dir() {
        return Err(format!(
            "cannot read source {source}: it is a directory, not an audio file; give a file, a YouTube URL or search words"
        ));
    }
    if std::fs::symlink_metadata(raw).is_ok() {
        return Ok(PathBuf::from(source));
    }
    let text = source.trim();
    // The downloader itself creates `<dest dir>/downloads/`; passing the already-joined subfolder
    // would double it (`downloads/downloads/`).
    let dest_dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if gk_youtube::is_url(text) {
        crate::outln!("Downloading {text}…");
        return download(text, dest_dir);
    }
    // An existing directory (e.g. a padded `" . "`) is never an audio file or search text: refuse
    // it before the path and search rules.
    if Path::new(text).is_dir() {
        return Err(format!(
            "cannot read source {text}: it is a directory, not an audio file; give a file, a YouTube URL or search words"
        ));
    }
    if source_is_path(text) {
        return Ok(PathBuf::from(text));
    }
    crate::outln!("Searching YouTube for “{text}”…");
    let results = search(text, SEARCH_N)?;
    if results.is_empty() {
        crate::outln!("No results for “{text}”.");
        return Err(String::new());
    }
    // The reference: `pick = args.pick - 1 if args.pick and args.pick > 0 else 0`.
    let pick = match pick {
        Some(n) if n > 0 => n - 1,
        _ => 0,
    };
    if pick >= results.len() {
        crate::outln!(
            "--pick {} is out of range (only {} results).",
            pick + 1,
            results.len()
        );
        return Err(String::new());
    }
    for (i, r) in results.iter().enumerate() {
        let marker = if i == pick { "▶" } else { " " };
        crate::outln!("  {marker} {}. {}", i + 1, r.title);
        crate::outln!(
            "       {} · {}",
            r.channel,
            gk_youtube::format_duration(r.duration)
        );
    }
    let chosen = &results[pick];
    crate::outln!("Loading #{}: {}", pick + 1, chosen.title);
    download(&chosen.url, dest_dir)
}

/// True when SOURCE names a local file rather than `artist - track` search text. Beyond the reference's
/// audio-extension rule, a path-like argument is always a file: an existing path, an absolute or explicit
/// relative path, a trailing separator, or a last component with any extension (`notes.txt`, `nosuch.txt`).
/// A dotted free-text query such as "Mr. Brightside" has whitespace after the dot, so it stays a search.
fn source_is_path(text: &str) -> bool {
    if gk_youtube::is_local_path(text) {
        return true;
    }
    let path = Path::new(text);
    if path.is_absolute() || path.exists() {
        return true;
    }
    if text.starts_with('\\') || text.ends_with(['/', '\\']) {
        return true;
    }
    let last = text.rsplit(['/', '\\']).next().unwrap_or(text);
    if last.rfind('.').is_some_and(|dot| {
        dot > 0 && !last[dot + 1..].is_empty() && !last[dot + 1..].contains(char::is_whitespace)
    }) {
        return true;
    }
    // `dir/name` without an extension is a path when its parent directory exists.
    text.contains(['/', '\\'])
        && path
            .parent()
            .is_some_and(|p| !p.as_os_str().is_empty() && p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gk_youtube::score::Ranked;

    fn hit(title: &str) -> Ranked {
        Ranked {
            url: format!("https://www.youtube.com/watch?v={title}"),
            title: title.to_string(),
            channel: "channel".to_string(),
            duration: Some(60.0),
            view_count: None,
            score: 1.0,
            rank: 1,
        }
    }

    fn no_download(_: &str, _: &Path) -> Result<PathBuf, String> {
        panic!("a local file or a search must not download through the URL path here")
    }

    #[test]
    fn a_local_file_is_returned_unchanged() {
        let got = resolve_with(
            &|_, _| panic!("no search for a path"),
            &no_download,
            "song.mp3",
            Path::new("out.wav"),
            None,
        );
        assert_eq!(got, Ok(PathBuf::from("song.mp3")));
    }

    #[test]
    fn a_path_like_source_is_a_file_even_with_another_extension_or_missing() {
        for src in [
            "notes.txt",
            "nosuch.txt",
            "my notes.txt",
            "./notes",
            "take/",
        ] {
            let got = resolve_with(
                &|_, _| panic!("no search for path-like {src}"),
                &no_download,
                src,
                Path::new("out.wav"),
                None,
            );
            assert_eq!(got, Ok(PathBuf::from(src)), "{src}");
        }
    }

    #[test]
    fn dotted_or_slashed_search_text_still_searches() {
        for q in ["Mr. Brightside", "AC/DC Thunderstruck"] {
            let got = resolve_with(
                &|got, _| {
                    assert_eq!(got, q);
                    Ok(Vec::new())
                },
                &no_download,
                q,
                Path::new("out.wav"),
                None,
            );
            assert_eq!(got, Err(String::new()), "{q}");
        }
    }

    #[test]
    fn a_search_downloads_the_picked_hit_into_downloads_beside_the_output() {
        let download = |url: &str, dir: &Path| {
            Ok(dir
                .join("downloads")
                .join(format!("{}.wav", url.rsplit('=').next().unwrap())))
        };
        let got = resolve_with(
            &|q, n| {
                assert_eq!((q, n), ("aphex rhubarb", SEARCH_N));
                Ok(vec![hit("a"), hit("b")])
            },
            &download,
            "aphex rhubarb",
            Path::new("takes/out.wav"),
            Some(2),
        );
        assert_eq!(got, Ok(PathBuf::from("takes/downloads/b.wav")));
    }

    #[test]
    fn a_url_downloads_into_downloads_beside_the_output() {
        // Mirrors gk_youtube::download_native, which appends `downloads/` itself: passing it the
        // already-joined folder used to write `takes/downloads/downloads/<title>`.
        let download = |url: &str, dir: &Path| {
            assert_eq!(url, "https://www.youtube.com/watch?v=abc");
            Ok(dir.join("downloads").join("title.m4a"))
        };
        for (out, want) in [
            ("takes/out.wav", "takes/downloads/title.m4a"),
            ("out.wav", "./downloads/title.m4a"),
        ] {
            let got = resolve_with(
                &|_, _| panic!("a URL must not search"),
                &download,
                "https://www.youtube.com/watch?v=abc",
                Path::new(out),
                None,
            );
            assert_eq!(got, Ok(PathBuf::from(want)), "{out}");
        }
    }

    #[test]
    fn a_pick_past_the_results_is_refused_without_downloading() {
        let got = resolve_with(
            &|_, _| Ok(vec![hit("only")]),
            &no_download,
            "query",
            Path::new("out.wav"),
            Some(4),
        );
        assert_eq!(got, Err(String::new()));
    }

    #[test]
    fn a_directory_source_is_refused() {
        let got = resolve_with(
            &|_, _| panic!("no search for a directory"),
            &no_download,
            "/",
            Path::new("out.wav"),
            None,
        );
        let msg = got.unwrap_err();
        assert!(
            msg.starts_with("cannot read source "),
            "read error style, got: {msg}"
        );
        assert!(msg.contains("is a directory"), "got: {msg}");
        assert!(
            !msg.contains("UNKNOWN:"),
            "UNKNOWN is for write errors (exit 3), got: {msg}"
        );
    }
}
