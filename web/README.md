# web/: the gk instrument in a browser tab

The same instrument as `gk`, built as a wasm module (`crates/gk-web`) and driven by
this static page. It decodes one source, analyses it once, and renders gk scripts in
memory: no file I/O, no server-side processing. WAV reaches the worker unchanged; other audio formats
(MP3, OGG, FLAC, M4A, opus — where the browser can decode them) and a video file's audio track are decoded
in the page (`decodeAudioData`), re-encoded as WAV, and become the source. Output is WAV.

## What v1 does

- Drop or choose a WAV (16, 24, 32-bit float; mono or stereo), MP3, OGG, FLAC, M4A or opus,
  or a video file. Non-WAV audio and a video's audio track are decoded in the page and
  re-encoded as WAV for the worker; the picture is kept for the preview below. A file the
  browser cannot decode is refused with a note naming it.
- **Link input:** paste an `http://` or `https://` link. A direct media URL that allows browser
  CORS (for example an archive.org file) is fetched in-page and becomes the source (a `video/*`
  response keeps the picture preview, an `audio/*` response loads audio-only). YouTube and any
  host that refuses browser CORS go through an optional grabber endpoint configured as
  `?grabber=https://host/grab` (saved in `localStorage`): the page POSTs JSON `{"url": ...}` and
  receives the media bytes with `Content-Type` (plus optional `X-Gk-Filename`, URL-encoded;
  the grabber must send `Access-Control-Allow-Origin` and
  `Access-Control-Expose-Headers: X-Gk-Filename`). A non-2xx or JSON `{error}` reply is shown as
  a plain note. The grabber is deployed outside this repo (anything using yt-dlp or ffmpeg
  stays out of the CC0 repo); this repository carries only the page's client protocol. With no
  grabber configured, or when the grabber refuses, the page shows a plain note naming the
  link and reason and says to download and drop the file — no silent fallback.
- **Picture preview (video sources):** while the take plays, the video shows the grain
  being heard (from the edit list: `place_ms`/`source_ms`/`reversed`/`len_ms`), and a
  timeline strip shows one bar per grain — click a bar to hear from there. Forward grains
  play; reversed grains step backwards frame by frame (a video element cannot play in
  reverse). When the take is longer than the clip, the picture source time wraps and loops
  through the clip instead of freezing on the last frame. No muxed video is exported: downloads stay WAV + grain log + script, as in
  the CLI. A video whose audio track the browser cannot decode is refused with a note.
- Write a script in the language (`docs/language.md`), join statements with `|` or a
  new line. `seed N` makes a run repeatable. Ranges work here too: `@ A..B` (percent, `s` or
  `b`) and `from C..D` touch only part of the track, and the plain-language explainer says what
  each range covers. The operator cards and "An example" show and generate ranged scripts.
- **Run** (Ctrl+Enter) renders the whole track, byte-identical to the CLI take.
- **auto-preview** (after every source load, "An example", and 600 ms after the last script edit;
  pauses shorter than that coalesce into one preview) renders only the take's start — about 16 beats,
  clamped to 8–20 s — so a long source answers quickly. The script is still evaluated over the whole
  source (same grid, seed and draws); only the rendering stops at the window, and a grain crossing
  it is clipped. A preview is labelled "Preview · first Ns", plays in the player, but is **not**
  downloadable and not saved to Takes — press Run for the full take. Its level differs from the
  full take's (loudness levelling is global), so judge the shape, not the exact volume.
  Rendering happens in a worker (`worker.js`), so the editor never freezes.
- The player plays the take; notes from the evaluator (a dropped statement, a refusal)
  appear inline under the script.
- Download the WAV, the grain log (`place_ms source_ms reversed`), or the script.
  Takes are kept (script + the WAV's SHA-256 prefix) and can be reloaded; the script is saved in
  `localStorage`.
- **Use mix as source** takes the current full take's WAV (named `mix-<id>.wav`), decodes it and
  analyses it again as a fresh source: beat detection runs on the mix itself, as if it were a
  brand-new file. The mix source is audio-only (a video picture preview belongs to the original
  source). A preview is a snippet and cannot become the source; only a full Run can.
- **Share link** puts the script in the URL fragment (never sent to a server).

## What it does not do

- No mic; the script is the only surface here. The CLI remains the
  full interfaces.
- The GitHub Pages build has no grabber endpoint of its own: YouTube links need the page opened
  with `?grabber=<grabber URL>` (a self-hosted grabber) or a direct media URL. Without one the
  page refuses the link with a plain note instead of silently doing nothing.
- Long sources are held in memory: a 3-minute stereo source needs about 530 MB at
  peak in the wasm heap (measured in node, 2026-12-15). The page warns above 5
  minutes; a very long source may still exhaust a browser's memory.
- No muxed video export; the picture preview is playback-only (above).

## Building it

The wasm build is `cargo build --release --target wasm32-unknown-unknown -p gk-web`,
then `wasm-bindgen --target web --out-dir web/pkg --out-name gk_web` (0.2.130, the
version in `Cargo.lock`). `.github/workflows/pages.yml` does exactly this and
publishes `web/` to GitHub Pages on every push that touches it; serve the folder with
any static server to run it locally (`python3 -m http.server` in `web/`).

`web/test/state.test.mjs` checks the page's state helpers (including link classification and
fetched-media filenames) in node:
`node web/test/state.test.mjs`. `web/test/operators.test.mjs` checks that the
operator cards and the default script show only arguments gk accepts (e.g.
`backwards` takes a probability 0..1, not an Nth grain).

## Files

- `index.html`, `style.css`: the page.
- `app.js`: the DOM, the saved script and the take history; in-page decode of non-WAV audio/video,
  picture preview, grain timeline.
- `examples.js`: generates a fresh valid example script each click.
- `explain.js`: the per-segment "How this script works" panel (unknown operators called out as dropped).
- `operators.js`: the operator-card text and default script (checked in node, so a card example cannot teach a dropped form).
- `worker.js`: owns the wasm module and renders off the main thread.
- `state.js`: share link, take history and saved script (tested in node).
- `pkg/`: the generated wasm-bindgen glue (built, gitignored).
- `test/`: node checks (`state.test.mjs`, `examples-explain.test.mjs`, `operators.test.mjs`).
