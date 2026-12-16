# web/: the gk instrument in a browser tab

The same instrument as `gk`, built as a wasm module (`crates/gk-web`) and driven by
this static page. It decodes one source, analyses it once, and renders gk scripts in
memory: no file I/O, no MP3, WAV only.

## What v1 does

- Drop or choose a WAV (16, 24, 32-bit float; mono or stereo).
- Write a script in the language (`docs/language.md`), join statements with `|` or a
  new line. `seed N` makes a run repeatable.
- **Run** (Ctrl+Enter) renders; **auto-preview** renders after every source load, "An example", and
  600 ms after the last script edit (pauses shorter than that coalesce into one render).
  Rendering happens in a worker (`worker.js`), so the editor never freezes.
- The player plays the take; notes from the evaluator (a dropped statement, a refusal)
  appear inline under the script.
- Download the WAV, the grain log (`place_ms source_ms reversed`), or the script.
  Takes are kept (script + the WAV's SHA-256 prefix) and can be reloaded; the script is saved in
  `localStorage`.
- **Share link** puts the script in the URL fragment (never sent to a server).

## What it does not do

- No MP3 input or output, no mic, no URL fetching, no `amc`-style modes (the script
  is the only surface). The CLI and TUI remain the full interfaces.
- Long sources are held in memory: a 3-minute stereo source needs about 530 MB at
  peak in the wasm heap (measured in node, 2026-12-15). The page warns above 5
  minutes; a very long source may still exhaust a browser's memory.

## Building it

The wasm build is `cargo build --release --target wasm32-unknown-unknown -p gk-web`,
then `wasm-bindgen --target web --out-dir web/pkg --out-name gk_web` (0.2.130, the
version in `Cargo.lock`). `.github/workflows/pages.yml` does exactly this and
publishes `web/` to GitHub Pages on every push that touches it; serve the folder with
any static server to run it locally (`python3 -m http.server` in `web/`).

`web/test/state.test.mjs` checks the page's state helpers in node:
`node web/test/state.test.mjs`.

## Files

- `index.html`, `style.css`: the page.
- `app.js`: the DOM, the saved script and the take history.
- `worker.js`: owns the wasm module and renders off the main thread.
- `state.js`: share link, take history and saved script (tested in node).
- `pkg/`: the generated wasm-bindgen glue (built, gitignored).
