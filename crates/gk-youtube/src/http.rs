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

/// GET `url` over HTTPS and return the body as text. A non-2xx status is an error that carries the
/// status line, so a YouTube consent or block page is visible to the caller.
pub fn get_text(url: &str) -> Result<String, String> {
    ensure_provider();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent("grainneukeln")
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("reading {url} failed: {e}"))?;
    if !status.is_success() {
        return Err(format!("GET {url} answered {status}"));
    }
    Ok(body)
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
