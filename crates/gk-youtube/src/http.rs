//! The HTTPS GET of the native YouTube path. TLS is rustls on the pure-Rust `ring` provider with
//! the Mozilla roots of `webpki-roots` (owner approved `ring`, 2026-12-08). No OpenSSL, no system
//! certificate store, no external program.

use std::sync::OnceLock;
use std::time::Duration;

/// Install the ring provider as rustls' process default, once. A provider installed earlier by
/// another crate wins and is kept; the result is ignored for that reason.
fn ensure_provider() {
    static ONCE: OnceLock<()> = OnceLock::new();
    // rustls deprecates this provider for its post-quantum note only; the ring provider is the chosen one.
    #[allow(deprecated)]
    ONCE.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn agent() -> ureq::Agent {
    ensure_provider();
    // Per-phase limits instead of one 60 s global cap: the ANDROID stream of a 3.4 MB video needs
    // about 108 s to arrive, and ureq's recv_body budget is total for the body (not idle per read).
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .user_agent("grainneukeln")
        .build()
        .into()
}

/// Longest silence tolerated between two body chunks. ureq's recv_body limit is a total for the
/// body, so a stalled transfer would otherwise hold the caller for the full 600 s cap.
const BODY_IDLE: Duration = Duration::from_secs(30);

/// Largest response body accepted, in bytes (512 MiB). A public bot passes user-supplied URLs
/// to the native downloader; without a cap a huge or endless body is buffered into memory until
/// the process is killed. Large enough for a 25-minute stereo WAV at 44.1 kHz.
const MAX_BODY_BYTES: usize = 512 * 1024 * 1024;

/// A readable limit for error messages: `512 MiB`, or exact bytes when not a whole number of MiB.
fn limit_text(max_bytes: usize) -> String {
    if max_bytes.is_multiple_of(1024 * 1024) {
        format!("{} MiB", max_bytes / (1024 * 1024))
    } else {
        format!("{max_bytes} bytes")
    }
}

/// Reads the response; a non-2xx status is an error that carries the status line, so a YouTube
/// consent or block page is visible to the caller.
fn finish(url: &str, response: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, String> {
    let status = response.status();
    if let Some(len) = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        if len > MAX_BODY_BYTES as u64 {
            return Err(format!(
                "GET {url} response is too large: Content-Length {len} bytes is above the {} limit",
                limit_text(MAX_BODY_BYTES)
            ));
        }
    }
    let body = read_idle_guarded(
        url,
        response.into_body().into_reader(),
        BODY_IDLE,
        MAX_BODY_BYTES,
    )?;
    if !status.is_success() {
        return Err(format!("GET {url} answered {status}"));
    }
    Ok(body)
}

/// Reads `reader` to its end on a worker thread and fails when no chunk arrives for `idle`. The
/// stalled worker is left to end on its own (ureq's total body cap, or the next write to the
/// dropped channel); the caller gets its error at once.
fn read_idle_guarded(
    url: &str,
    mut reader: impl std::io::Read + Send + 'static,
    idle: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    use std::sync::mpsc::{sync_channel, RecvTimeoutError};
    let (tx, rx) = sync_channel::<std::io::Result<Vec<u8>>>(4);
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => {
                    if tx.send(Ok(buf[..n].to_vec())).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            }
        }
    });
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(idle) {
            Ok(Ok(chunk)) => {
                if out.len().saturating_add(chunk.len()) > max_bytes {
                    return Err(format!(
                        "reading {url} failed: the response is larger than the {} limit",
                        limit_text(max_bytes)
                    ));
                }
                out.extend_from_slice(&chunk);
            }
            Ok(Err(e)) => return Err(format!("reading {url} failed: {e}")),
            Err(RecvTimeoutError::Disconnected) => return Ok(out),
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "reading {url} stalled: no bytes for {} s",
                    idle.as_secs()
                ))
            }
        }
    }
}

/// GET `url` over HTTPS and return the body as text.
pub fn get_text(url: &str) -> Result<String, String> {
    let response = agent()
        .get(url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    let body = finish(url, response)?;
    String::from_utf8(body).map_err(|e| format!("{url} is not UTF-8: {e}"))
}

/// POST a JSON `body` to `url` with the given extra headers and return the response text.
pub fn post_json(url: &str, headers: &[(&str, &str)], body: &str) -> Result<String, String> {
    let mut request = agent().post(url).header("Content-Type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = request
        .send(body)
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    let bytes = finish(url, response)?;
    String::from_utf8(bytes).map_err(|e| format!("{url} is not UTF-8: {e}"))
}

/// GET `url` as raw bytes with the given User-Agent. Stream URLs from the player API are only
/// served to the client that asked for them, so the caller passes that client's User-Agent.
pub fn get_bytes(url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
    let response = agent()
        .get(url)
        .header("User-Agent", user_agent)
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    finish(url, response)
}

#[cfg(test)]
mod tests {
    use super::read_idle_guarded;
    use std::io::{self, Read};
    use std::time::{Duration, Instant};

    /// Yields `head`, then blocks until the test ends (a stalled transfer).
    struct Stalled {
        head: Option<Vec<u8>>,
        gate: std::sync::mpsc::Receiver<()>,
    }
    impl Read for Stalled {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if let Some(head) = self.head.take() {
                buf[..head.len()].copy_from_slice(&head);
                return Ok(head.len());
            }
            let _ = self.gate.recv();
            Ok(0)
        }
    }

    #[test]
    fn complete_body_is_returned() {
        let body = vec![7u8; 200_000];
        let got = read_idle_guarded(
            "u",
            io::Cursor::new(body.clone()),
            Duration::from_secs(5),
            1_000_000,
        );
        assert_eq!(got.unwrap(), body);
    }

    #[test]
    fn oversized_body_is_refused_instead_of_buffered() {
        // 4 MiB stream with a 1 MiB-shaped limit: must fail cleanly and not collect the rest.
        let body = vec![1u8; 4 * 1024 * 1024];
        let err = read_idle_guarded(
            "u",
            io::Cursor::new(body),
            Duration::from_secs(5),
            1024 * 1024,
        )
        .unwrap_err();
        assert!(err.contains("larger than the 1 MiB limit"), "{err}");
    }

    #[test]
    fn stalled_body_fails_after_idle_limit_not_total_cap() {
        let (_keep, gate) = std::sync::mpsc::channel::<()>();
        let reader = Stalled {
            head: Some(b"abc".to_vec()),
            gate,
        };
        let started = Instant::now();
        let err =
            read_idle_guarded("u", reader, Duration::from_millis(200), 1_000_000).unwrap_err();
        assert!(err.contains("stalled"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// Live check, not in CI: needs network. Run with `cargo test -p gk-youtube -- --ignored`.
    #[test]
    #[ignore]
    fn live_search_returns_ranked_hits_over_rustls() {
        let ranked =
            crate::native::search("me at the zoo", 5).unwrap_or_else(|e| panic!("ERR {e}"));
        assert!(!ranked.is_empty(), "no hits");
        assert!(ranked[0]
            .url
            .starts_with("https://www.youtube.com/watch?v="));
    }
}
