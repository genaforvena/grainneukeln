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
/// Downloads a URL into a folder and returns the file.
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
    let text = source.trim();
    let downloads = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("downloads");
    if gk_youtube::is_url(text) {
        println!("Downloading {text}…");
        return download(text, &downloads);
    }
    // An existing directory is never an audio file or search text: refuse it before the path and search rules.
    if Path::new(text).is_dir() {
        return Err(format!(
            "UNKNOWN: {text} is a directory, not an audio file; give a file, a YouTube URL or search words"
        ));
    }
    if gk_youtube::is_local_path(text) {
        return Ok(PathBuf::from(text));
    }
    println!("Searching YouTube for “{text}”…");
    let results = search(text, SEARCH_N)?;
    if results.is_empty() {
        println!("No results for “{text}”.");
        return Err(String::new());
    }
    // The reference: `pick = args.pick - 1 if args.pick and args.pick > 0 else 0`.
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
            gk_youtube::format_duration(r.duration)
        );
    }
    let chosen = &results[pick];
    println!("Loading #{}: {}", pick + 1, chosen.title);
    download(&chosen.url, &downloads)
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
    fn a_search_downloads_the_picked_hit_into_downloads_beside_the_output() {
        let download = |url: &str, dir: &Path| {
            Ok(dir.join(format!("{}.wav", url.rsplit('=').next().unwrap())))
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
        assert!(got.unwrap_err().contains("is a directory"));
    }
}
