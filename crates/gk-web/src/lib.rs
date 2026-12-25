//! The gk instrument in a browser tab: the wasm side of `web/`.
//!
//! One [`Session`] holds one source: its bytes are decoded (gk-audio) and analysed (gk-eval) once,
//! and every later `eval(script)` reuses that analysis, the way the CLI's REPL does. A script is
//! evaluated and rendered in memory by gk-eval; the result is a JSON document with the WAV bytes
//! (base64), the notes, the grain count and the edit list. No file I/O, no MP3: the browser page
//! reads the JSON and plays or downloads the WAV.
//!
//! The WAV is the CLI's: samples are clamped and quantised to 16-bit, levelled with
//! `normalize_loudness`, then written as 16-bit PCM by `encode_wav_i16`, so the same source and
//! script give the same bytes as `gk -e 'SCRIPT' SOURCE OUT.wav` (checked by the pin test below).

use wasm_bindgen::prelude::*;

use gk_audio::Audio;
use gk_eval::Analysis;

pub struct Session {
    source: Audio,
    analysis: Analysis,
}

impl Session {
    /// Decode `bytes` (a file with `name`'s extension, as `gk` accepts them) and analyse it.
    pub fn load(bytes: Vec<u8>, name: &str) -> Result<Session, String> {
        let extension = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        let source = gk_audio::read_audio_bytes(bytes, extension)
            .map_err(|e| format!("cannot read source {name}: {}", e.plain()))?;
        let analysis = gk_eval::analyse(&source);
        Ok(Session { source, analysis })
    }

    pub fn source(&self) -> &Audio {
        &self.source
    }

    pub fn analysis(&self) -> &Analysis {
        &self.analysis
    }

    /// Evaluate and render one script; JSON: `{ok, wav (base64), grains, notes, edits}` or
    /// `{ok: false, error, notes}`.
    pub fn eval(&self, script: &str) -> String {
        self.eval_window(script, None)
    }

    /// Render only the start of the take for the page's auto-preview (the owner's 2026-12-16
    /// request: a full-track render per keystroke pause is slow on a long source). The script
    /// is still evaluated over the whole source; only the rendering is windowed (see
    /// `gk_eval::render_window`), so the preview is the full take's first beats, not a take
    /// of a truncated source. When the whole take fits the window this is the full render.
    /// JSON as [`Session::eval`], plus `"preview": true` and `"preview_ms"`.
    pub fn eval_preview(&self, script: &str) -> String {
        self.eval_window(script, Some(preview_window_ms(&self.analysis)))
    }

    fn eval_window(&self, script: &str, window_ms: Option<i64>) -> String {
        match gk_eval::run_script_window(script, &self.source, &self.analysis, false, window_ms) {
            Ok(outcome) => {
                let wav = wav_bytes(outcome.audio);
                let preview = window_ms.is_some();
                // A preview lists only the grains it heard, so the page's timeline and grain
                // log never claim grains the snippet did not render.
                let edits: Vec<serde_json::Value> = outcome
                    .edits
                    .iter()
                    .filter(|e| window_ms.is_none_or(|w| e.place_ms < w))
                    .map(|e| {
                        serde_json::json!({
                            "place_ms": e.place_ms,
                            "source_ms": e.source_ms,
                            "reversed": e.reversed,
                            "len_ms": e.len_ms,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "ok": true,
                    "wav": base64(&wav),
                    "grains": outcome.grains,
                    "notes": outcome.notes,
                    "edits": edits,
                    "preview": preview,
                    "preview_ms": window_ms,
                })
                .to_string()
            }
            Err((code, message)) => {
                let notes: Vec<&str> = message
                    .lines()
                    .filter_map(|l| l.strip_prefix("note: "))
                    .collect();
                let error = message
                    .lines()
                    .filter(|l| !l.starts_with("note: "))
                    .collect::<Vec<_>>()
                    .join("\n");
                serde_json::json!({
                    "ok": false,
                    "code": code,
                    "error": error,
                    "notes": notes,
                })
                .to_string()
            }
        }
    }
}

/// The auto-preview window: about 16 beats so a pattern cycle completes, clamped to 8–20 s
/// (a very fast beat still gives a listenable snippet; a slow one does not render half a
/// minute per keystroke). No beat (`beat_ms` 0) falls back to a fixed 12 s.
pub fn preview_window_ms(an: &Analysis) -> i64 {
    if an.beat_ms > 0.0 && an.beat_ms.is_finite() {
        ((an.beat_ms * 16.0).round() as i64).clamp(8_000, 20_000)
    } else {
        12_000
    }
}

/// The CLI's output bytes for one rendered take: clamp and quantise to 16-bit steps, level, encode.
fn wav_bytes(mut audio: Audio) -> Vec<u8> {
    for s in audio.samples.iter_mut() {
        *s = (s.clamp(-1.0, 1.0) * 32768.0).floor() / 32768.0;
    }
    gk_audio::loudness::normalize_loudness(&mut audio.samples);
    let mut out = std::io::Cursor::new(Vec::new());
    // A WAV encode into memory cannot fail on I/O; the header write is the only possible error.
    gk_audio::encode_wav_i16(&mut out, &audio).expect("in-memory WAV encode");
    out.into_inner()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 (padded), so the page can `atob` it into a Uint8Array.
fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The wasm-bindgen surface the page calls: `load(name, bytes)` once per source, then
/// `eval(script)` for each run. Both return JSON (see [`Session::eval`]).
#[wasm_bindgen]
pub struct WebGk {
    session: Option<Session>,
}

#[wasm_bindgen]
impl WebGk {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WebGk {
        WebGk { session: None }
    }

    /// Decode and analyse a source; JSON `{ok, seconds, beat_ms}` or `{ok: false, error}`.
    pub fn load(&mut self, name: &str, bytes: &[u8]) -> String {
        match Session::load(bytes.to_vec(), name) {
            Ok(session) => {
                let seconds = session.analysis().total_ms / 1000.0;
                let beat_ms = session.analysis().beat_ms;
                self.session = Some(session);
                serde_json::json!({"ok": true, "seconds": seconds, "beat_ms": beat_ms}).to_string()
            }
            Err(error) => serde_json::json!({"ok": false, "error": error}).to_string(),
        }
    }

    /// Render one script over the loaded source; JSON as [`Session::eval`], plus
    /// `{ok: false, error: "no source loaded"}` before a `load`.
    pub fn eval(&self, script: &str) -> String {
        match &self.session {
            Some(session) => session.eval(script),
            None => serde_json::json!({"ok": false, "error": "no source loaded"}).to_string(),
        }
    }

    /// Render only the take's start (the page's auto-preview); JSON as [`Session::eval_preview`].
    pub fn eval_preview(&self, script: &str) -> String {
        match &self.session {
            Some(session) => session.eval_preview(script),
            None => serde_json::json!({"ok": false, "error": "no source loaded"}).to_string(),
        }
    }

    /// The language's operator names, for the page's operator panel: JSON array of strings.
    pub fn operators() -> String {
        serde_json::to_string(gk_lang::OPERATORS).expect("a string array serialises")
    }
}

impl Default for WebGk {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &[u8] =
        include_bytes!("../../../tests/reference/hallucination/real_rhythm_100bpm.wav");

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn same_source_and_script_give_the_cli_bytes() {
        // `gk -e 'seed 7 | grid 1 | pat tresillo' tests/reference/hallucination/real_rhythm_100bpm.wav OUT`
        // (release gk, 2026-12-15) wrote this WAV; the page must render the same bytes.
        let session = Session::load(SOURCE.to_vec(), "real_rhythm_100bpm.wav").unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&session.eval("seed 7 | grid 1 | pat tresillo")).unwrap();
        assert_eq!(json["ok"], true, "{json}");
        let wav = json["wav"].as_str().unwrap();
        let mut decoded = Vec::new();
        decode_base64(wav, &mut decoded);
        assert_eq!(
            hex_sha256(&decoded),
            "84bc9653ead9bf35b0910346667439d4eb844c9ff9c984f0e3b79e660da9c3b2"
        );
    }

    #[test]
    fn a_ranged_script_changes_only_its_part_of_the_take() {
        // Ranges (docs/language.md Ranges) ride through gk-eval unchanged in the browser session:
        // a ranged placement and a ranged transform render, with no dropped statement, and the
        // take differs from the un-ranged one.
        let session = Session::load(SOURCE.to_vec(), "real_rhythm_100bpm.wav").unwrap();
        let plain = session.eval("seed 7 | grid 1 | pat tresillo");
        let ranged = session
            .eval("seed 7 | grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50");
        let plain: serde_json::Value = serde_json::from_str(&plain).unwrap();
        let ranged: serde_json::Value = serde_json::from_str(&ranged).unwrap();
        assert_eq!(plain["ok"], true, "{plain}");
        assert_eq!(ranged["ok"], true, "{ranged}");
        assert_eq!(
            ranged["notes"].as_array().map(Vec::len),
            Some(0),
            "ranged script drops nothing: {ranged}"
        );
        assert_ne!(plain["wav"], ranged["wav"], "the range changed the take");
        let plain_grains = plain["grains"].as_u64().unwrap();
        let ranged_grains = ranged["grains"].as_u64().unwrap();
        assert!(ranged_grains > 0 && ranged_grains != plain_grains);
        // A ranged transform with no grains in its range prints the note instead of failing.
        let empty: serde_json::Value =
            serde_json::from_str(&session.eval("seed 7 | grid 4 @ 0..50 | backwards 0.5 @ 60..90"))
                .unwrap();
        assert_eq!(empty["ok"], true, "{empty}");
        assert!(
            empty["notes"].as_array().is_some_and(|n| n.iter().any(|x| x
                .as_str()
                .is_some_and(|t| t.contains("no grains start in that range")))),
            "{empty}"
        );
    }

    #[test]
    fn a_bad_script_reports_its_notes_and_error() {
        let session = Session::load(SOURCE.to_vec(), "real_rhythm_100bpm.wav").unwrap();
        // A bad statement is dropped with a note and the rest runs; with no placement left, nothing renders.
        let json: serde_json::Value = serde_json::from_str(&session.eval("wobble 3")).unwrap();
        assert_eq!(json["ok"], false);
        assert!(
            json["notes"].as_array().is_some_and(|n| !n.is_empty()),
            "{json}"
        );
        assert!(
            json["error"].as_str().is_some_and(|e| !e.is_empty()),
            "{json}"
        );
    }

    #[test]
    fn preview_window_is_16_beats_clamped_with_a_fallback() {
        let an = |beat_ms| Analysis {
            total_ms: 60_000.0,
            beat_ms,
        };
        assert_eq!(
            preview_window_ms(&an(500.0)),
            8_000,
            "16 x 500 ms = 8 s, the floor"
        );
        assert_eq!(
            preview_window_ms(&an(750.0)),
            12_000,
            "16 beats in the band"
        );
        assert_eq!(
            preview_window_ms(&an(200.0)),
            8_000,
            "fast beats clamp up to 8 s"
        );
        assert_eq!(
            preview_window_ms(&an(3000.0)),
            20_000,
            "slow beats clamp down to 20 s"
        );
        assert_eq!(
            preview_window_ms(&an(0.0)),
            12_000,
            "no beat: fixed fallback"
        );
        assert_eq!(
            preview_window_ms(&an(f64::NAN)),
            12_000,
            "non-finite beat: fallback"
        );
    }

    #[test]
    fn preview_edits_are_the_full_edits_inside_the_window_and_bytes_differ() {
        let session = Session::load(SOURCE.to_vec(), "real_rhythm_100bpm.wav").unwrap();
        let script = "seed 7 | grid 1 | pat tresillo";
        let full: serde_json::Value = serde_json::from_str(&session.eval(script)).unwrap();
        let prev: serde_json::Value = serde_json::from_str(&session.eval_preview(script)).unwrap();
        assert_eq!(prev["ok"], true, "{prev}");
        assert_eq!(prev["preview"], true);
        let window = prev["preview_ms"].as_i64().expect("preview_ms reported");
        let full_edits = full["edits"].as_array().unwrap();
        let want: Vec<i64> = full_edits
            .iter()
            .map(|e| e["place_ms"].as_i64().unwrap())
            .filter(|p| *p < window)
            .collect();
        let got: Vec<i64> = prev["edits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["place_ms"].as_i64().unwrap())
            .collect();
        assert_eq!(
            got, want,
            "preview lists exactly the full grains in the window"
        );
        assert_eq!(
            prev["grains"].as_u64().unwrap() as usize,
            want.len(),
            "grains counts the window only"
        );
        // The short test source may fit the window whole (8 s here is 16 x 500 ms) or not;
        // when it does not fit, the snippet is a different (shorter) take than the full one.
        if (want.len() as u64) < full_edits.len() as u64 {
            assert_ne!(prev["wav"], full["wav"], "a snippet is not the full take");
        }
        // Full eval never carries the preview flag, and keeps the CLI bytes (pin test above).
        assert_eq!(full["preview"], false);
    }

    #[test]
    fn an_unknown_extension_is_refused_with_its_name() {
        match Session::load(vec![1, 2, 3], "x.zzz") {
            Err(err) => assert!(err.contains("x.zzz") && err.contains("zzz"), "{err}"),
            Ok(_) => panic!("an unknown extension must be refused"),
        }
    }

    fn decode_base64(text: &str, out: &mut Vec<u8>) {
        let mut acc = 0u32;
        let mut bits = 0;
        for c in text.bytes() {
            if c == b'=' {
                break;
            }
            let v = B64.iter().position(|&b| b == c).unwrap() as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
    }

    fn hex_sha256(data: &[u8]) -> String {
        // The pin uses the CLI's hash; compare with a small SHA-256 here so the test needs no crate.
        sha256(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// SHA-256 (FIPS 180-4), so the test checks the exact bytes against the CLI's recorded hash.
    fn sha256(data: &[u8]) -> [u8; 32] {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut h: [u32; 8] = [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ];
        let mut msg = data.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
        for block in msg.chunks(64) {
            let mut w = [0u32; 64];
            for (i, word) in block.chunks(4).enumerate() {
                w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let mut v = h;
            for i in 0..64 {
                let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
                let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
                let t1 = v[7]
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
                let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
                let t2 = s0.wrapping_add(maj);
                v[7] = v[6];
                v[6] = v[5];
                v[5] = v[4];
                v[4] = v[3].wrapping_add(t1);
                v[3] = v[2];
                v[2] = v[1];
                v[1] = v[0];
                v[0] = t1.wrapping_add(t2);
            }
            for (a, b) in h.iter_mut().zip(v) {
                *a = a.wrapping_add(b);
            }
        }
        let mut out = [0u8; 32];
        for (i, word) in h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}
