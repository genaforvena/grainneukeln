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

/// Reads the response; a non-2xx status is an error that carries the status line, so a YouTube
/// consent or block page is visible to the caller.
fn finish(url: &str, mut response: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, String> {
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("reading {url} failed: {e}"))?;
    if !status.is_success() {
        return Err(format!("GET {url} answered {status}"));
    }
    Ok(body)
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
