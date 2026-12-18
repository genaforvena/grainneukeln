# Rust port

Goal: grainneukeln as one Rust codebase, with no Python left: beat detection, grain slicing,
mixing, the gk script language (`gk -e`, `gk run`, `gk repl`), mic capture and the browser build
(`web/`). It ships as **self-contained binaries** for Linux, Windows and old Macs, which is a main
reason for the port.

## Scope: scripts, CLI and browser

The program keeps the **gk script language, the separate library mixer `gk lib` and the source side
of the CLI** (`gk -e`, `gk run`, `gk repl`, `gk lib`, `--record`, `--list-inputs`, YouTube
search/download and local decode) and the browser build. On 2026-12-16 the owner directed the removal
of the legacy `amc` command line, terminal UI, cutter, phone remote (pult), Uxn ROM control and
series sweeps, with their crates, tests and docs (`gk-cutter`, `gk-feedback`, `gk-pult`, `gk-series`,
`gk-tui`, `gk-uxn`, `uxn_ctrl/`). The library mixer (`crates/gk-mix`) was restored on 2026-12-17 as
`gk lib` (`crates/gk-cli/src/lib_cmd.rs`), not as a script operator; its levelled output matches all
five m1/stereo goldens exactly (oracle commit 2c08bcb).
`docs/parity-matrix.md` is the oracle-owned historical checklist; rows for removed surfaces are
superseded by this owner decision.

`docs/parity-matrix.md` is the checklist, owned by `oracle`: one row per capability (entry
point in the Python code, the CLI flag or TUI screen, its Rust location, the oracle check that
covers it, status `todo | ported | verified | owner decision pending`). It is built first, from the
code, `README.md` and the scripts. A seam is done only when
its rows are `verified`; the Python is deleted only when every row is `verified` or owner-decided.

## Delivery targets (hard requirements)

- Linux x86_64 and aarch64 (static, musl), Windows x86_64 (MSVC), macOS x86_64 with a
  deployment target as old as the toolchain allows (`MACOSX_DEPLOYMENT_TARGET`, 10.12 or
  older if rustc still supports it) and macOS aarch64: five shipping targets, the five
  archives `.github/workflows/rust-release.yml` builds. Windows gnu (`x86_64-pc-windows-gnu`)
  is a CI cross-check target (`.github/workflows/rust.yml`), not a release artifact.
- **Pure Rust, no C or system library dependencies** (no ffmpeg, no libsndfile, no OpenSSL).
  **Single C exception: LAME** via `mp3lame-encoder` (owner decision 2026-12-07, through oracle DM
  #580: "MP3 must work; if there is a rust crate, nice, if not there should be a way"). LAME is C
  compiled into the binary by the `cc` crate and statically linked; no system library and no
  runtime dependency. It is chosen over `shine-rs` (pure Rust, LGPL-2.0) on measured quality. No
  other C dependency is added without a new owner decision.
  The C is behind the `mp3-encode` cargo feature of `gk-audio` (off by default, so a wasm
  build of the pure crates needs no C toolchain; `gk-cli` turns it on). mp3 decode is
  symphonia and stays available without it.
  Decode with `symphonia` at the source's native rate (no resampler: dropped by owner 2026-12-07, the product path never resampled; see `docs/parity-matrix.md`), FFT with `realfft`, WAV with `hound`, mic
  and playback through the platform player (not `cpal`: `cpal` 0.15 on Linux pulls `alsa-sys`,
  which links libasound; probe 2026-12-07 in scratch, `cargo tree -e normal`. Playback shells out
  to ffplay, afplay, paplay or aplay, as the owner decided; the REPL preview player lives in
  `crates/gk-cli/src/lang/player.rs`). On macOS and Windows the player also has `native` (order #705
  direction, 2026-12-08): gk-audio decodes the file and cpal plays it in-process, after ffplay and
  before the platform players. Not verified on a Mac or Windows machine yet; Linux never detects
  `native`. The CLI uses `clap`; the removed TUI used `ratatui` + `crossterm` and the removed pult
  used a small pure-Rust HTTP stack, both gone with those crates. A new dependency that needs a C
  toolchain or a system library needs a written reason and a cross-target check.
- The YouTube path is native Rust inside the binary (owner order #634, see "Deadline" below). Owner ruled
  against external programs for it, so `yt-dlp` is not a shipped dependency. Capture and playback keep the
  shell-out decisions recorded in "Capture" below. No Python anywhere in the shipped program.
- URL download works for many videos (native, no external program; the download is wired in the CLI and TUI).
  Owner ruling 2026-12-08 (#705): some videos are refused by YouTube (403, a proof-of-origin token is needed).
  Known limit for this release, open follow-up. Probed 12-08: dQw4w9WgXcQ and jNQXAC9IVRw download; 9bZkp7q19f0 and
  aqz-KE-bpKQ are refused by every client tried (MWEB, ANDROID_MUSIC, WEB_CREATOR, TVHTML5, WEB, ANDROID). Probing
  stopped at 17:00Z 12-08. Re-test 17:19Z 12-08, one `gk <url> <dir> amc` run each: 9bZkp7q19f0 still
  403 on every client (ANDROID, IOS, ANDROID_VR and the rest); dQw4w9WgXcQ downloaded a 3.4 MB webm into
  `downloads/`, and the run was then cut by a 150 s timeout in the render step (not the download). Free-text search stays native.
  Timed 17:32Z 12-08 (porter): dQw4w9WgXcQ with a release build (`cargo build --release -p gk-cli`, 8.8 s, incremental),
  `time gk <url> <dir> amc` = 2 m 08 s real, 17.7 s user. The download (~105 s, network-bound) is most of the wall time;
  the render is ~20 s CPU. A debug build was killed at 4+ minutes in the render, so do not time with debug.
  Output: `/mnt/mishe-scratch/porter-yt/timing-rel2-1729/`.
- The PySide6 GUI (`main_window.py`, `ui/`) is **dropped** (owner decision, 2026-12-06). The TUI and the CLI are the
  interfaces; the GUI rows stay in the parity matrix as `dropped (owner)` with the date, so the decision is visible.

## What "same" means (the oracle)

Python runs differ only through their random picks. The rw plan now draws CPython MT19937 in
default_mixer order (`gk-grains::pyrandom`), so rw grain starts and cuts match the reference sample
for sample; the other mixers are still judged by distributions until their draw order is ported. The Python code stays in the repo as the reference until parity and is then deleted
(tag `python-final` before deletion).

One Python side effect is part of the draw order. The first `change_audioseg_tempo` in a process loads
`librosa.effects` lazily, and that import draws exactly one `getrandbits(32)` from Python's global `random`
(numpy is untouched). A seeded fresh process therefore draws it at its first tempo change (a snapped grain or
any grain with `ss` other than 1). `m q` models it in `plan_q` (`PyRandom::consume_effects_import`); the
snapped m1_F1 render matches the in-process Python output (max 1 LSB), and `SRC2_SNAP` matches its golden
(max 2 LSB). A second mix in the same process (TUI) would not draw it in Python; Rust does not model that yet.

1. **Feature oracle.** A script runs librosa on `tests/fixtures` and stores tempo, beat times
   and onset envelope as golden JSON. The Rust beat tracker must match within tolerance (tempo
   ratio, beat F-measure), tolerances fixed before the code is compared.
2. **Statistical oracle on output.** For a fixed seed set, Rust and Python outputs are
   compared on grain-length histogram, RMS envelope correlation, spectral-centroid spread and
   onset alignment to the source grid.
3. **Deterministic parts stay exact:** the beat grid, slice boundaries and config handling
   have bit-level tests ported from `tests/test_bit_identity.py` and friends.
4. **Cross-target check.** Every slice must build for the delivery targets above.

## The character to preserve: rhythm hallucination (non-negotiable)

grainneukeln is a *rhythm hallucinator* (README, `docs/HOW_IT_WORKS.md`). Beat detection never asks whether
the audio is rhythmic: it fits a pulse to whatever it finds and pulls toward a ~120 BPM prior, so white noise
"has" 23 beats at 112 BPM, and a real 400 ms click track reads 400.1 ms. Every grain then starts on that grid,
real or imagined. **The port must not fix this.** A tracker that answers "no beat here" on noise, errors
out, or snaps to the true tempo more cleverly than the original is a regression, not an improvement.

What the Python does, and so what the Rust must do, in order:

1. **Mono, source rate, no resampling.** Stereo is averaged to mono for beats and onsets only; samples are
   int16/32768 float32 at the file's own rate (`cutter/sample_cut_tool.py`, `beat_track(y=y, sr=sr, units="frames")`).
   The `m q` mixer keeps the source's channels: one plan on the mono mix, every channel cut from the same starts,
   a reversed grain swapping channels (pydub `reverse` is `audioop.reverse` on the interleaved bytes), and grains
   placed on the flat interleaved canvas at `floor(ms * channels * rate / 1000)`. Checked bit-exact against Python
   for stereo at env 0 and with `rv 0.5` (porter 2026-12-07, probe outside the repo). `ss` on stereo is ported for
   `m q`, `m poly` and `m lib` (porter 2026-12-08: the interleaved grain gets the tempo change, as `q` does). No
   Python golden checks stereo `ss` on `m poly` or `m lib` yet; the 3-tick gong closed loop renders (q, poly, lib).
2. **`librosa.beat.beat_track` with its defaults:** mel-spectrogram onset strength (hop 512), tempo estimate
   from the onset autocorrelation weighted by the **log-normal prior centred on 120 BPM (`start_bpm=120`)**,
   dynamic-programming beat tracking with `tightness=100`, then `trim=True`. Port this faithfully, including
   the prior and the DP; do not substitute another beat tracker or tune constants.
3. **`beat_grid_floor` (`automixer/utils.py`):** fewer than 4 beats (including 0) on a source of at least 1 s
   is replaced by an even **500 ms grid across the whole source**, so beatless material still grinds. 4 or
   more beats are returned untouched. This floor is deterministic: it is tested **exactly**.
4. **The grid is the skeleton:** every grain starts on a beat and windows are measured in beats; integer
   ratios (`l /2 /3 *2 *3`) subdivide the same grid (milestones M2+, but the M1 grid and grain code must be
   built so this stays true).

Both regimes must survive: *locking* to a real pulse, and *hallucinating* one where there is none, with the
same regime on the same input (a drone or digital silence gives 0 detected beats, then the floor grid).

**Oracle fixtures and checks (tolerances fixed before the Rust is compared):** seeded white noise; synthetic
beatless ambient (filtered noise, hum with flutter); a steady drone; digital silence; the 400 ms click track
(Rust's beat period equals librosa's reading of the same samples within the stated tolerance; the README's 400.1 ms was measured on a different clip and rate, and beat times are quantised to the 512-sample hop, so the oracle's click reads 394.7 ms in librosa and that is the reference); a real-rhythm clip. For each, the Rust beat count and tempo are compared with
`librosa` run on the *same samples*: regime (0 vs more than 0 detected beats) must match exactly, beat count
and tempo within the tolerance written in `tests/reference/TOLERANCES.md`; over a set of at least 20 seeded
noise clips the **median detected tempo must sit near the prior** like librosa's, and no clip may error or
report "no rhythm". `beat_grid_floor` has exact tests (0, 1, 3, 4 beats; source under 1 s). The end-to-end
check also requires that the Rust render of every hallucination fixture is non-empty and grid-aligned.

## Milestone M1: "single line" end to end (target: tonight, 2026-12-06)

The first thing that must work is one vertical slice, not a wide horizontal layer. **One source
file in, one rendered WAV out, through the default mixer, no filters:**

    gk SOURCE DEST_DIR amc [seed N]      # the one Rust program (gk, gk.exe); no args = TUI, `gk cut` = cutter

- **In scope:** decode one audio file (WAV/mp3/flac/ogg, seam 1, done), onset envelope, tempo and beat
  tracking (seam 2), beat grid and snapping (seam 3), grain slicing and shapes (seam 4), the
  **default mixer** (`rw`) with the **band-pass off** (`rw_nobpf`), `--seed`, and WAV output.
- **Out of scope until M2+:** band-pass, tempo change, groove and every other effect; `poly`,
  `quantized` and `library` mixers; patterns and series; `--low-memory`; TUI, capture, pult, YouTube.
  None of these is dropped: they stay `todo` in `docs/parity-matrix.md`.
- **Reference:** the Python `rw_nobpf` mode, which `tests/test_bit_identity.py` already pins on fixtures.
- **Acceptance (all by the oracle, tolerances fixed before the Rust is compared):** the rhythm-hallucination
  fixtures above pass, and on at least three
  fixtures and a fixed seed set, the Rust output matches the Python one on tempo ratio and beat
  F-measure, output frame count (`fc`), grain-length histogram and RMS-envelope correlation;
  `cargo build --release` produces one self-contained binary that `tools/gate.sh full` accepts for all
  five shipping targets (plus the CI-only windows gnu check); the Rust CI is green on the commit that lands it.
- M1 is an **expansion base**: every later seam extends this binary, nothing is rewritten.

After M1 the order is: M2 effects (band-pass, tempo, groove, grain shape), M3 the other mixers,
patterns and series, M4 the full CLI surface (every flag), M5 the TUI, M6 capture, pult, YouTube,
M7 release CI and retiring the Python. The GUI is dropped (owner, 2026-12-06).

## Seams, in port order

1. audio I/O (decode, write) 2. onset envelope and tempo/beat tracking 3. beat grid
and snapping 4. grains and shapes 5. mixers (default, poly, quantized, library, patterns)
6. config and CLI 7. TUI 8. mic capture 9. `pult` server and `cutter` 10. release CI and
retiring the Python.

Each seam is a crate (or module) with its golden test, landed as its own commit.

## TUI: decisions (porter, 2026-12-07)

- Crate `crates/gk-tui`: `app` (model: screen stack, focus, amc line, key dispatch, no terminal state), `keys`
  (the `BINDINGS` table of `tui/app.py`), `help` (`HELP_TEXT` of `tui/screens.py` with Rich markup stripped),
  `render` (ratatui draw). Scripted-key tests run on ratatui's `TestBackend`.
- Ctrl+E from the source input: Python's focused Input takes the key (cursor to end), so it never reaches the amc
  bar there. Rust matches (owner decision, oracle golden focus_amc, 2026-12-07). From any other panel Ctrl+E focuses
  the amc bar.
- Plain letters (`q`, `i`, `?`) type into the amc bar while it has focus; control chords always run.
- Enter on the amc bar checks the line with the CLI's `parse_amc_line`, passed into `gk_tui::run` as a function
  (gk-tui cannot depend on gk-cli). The bar shows `ok: …` or `error: …`. Applying the line to panels comes with
  the panels seam.
- Source panel (panel 1): typed text lands in its input, as in Python, and Enter classifies it as URL, file or YouTube
  search with `gk-youtube`'s helpers (the CLI's own). Loading (download, beat detection, Run gating) is not ported yet.
- `?`, `q` and `i` type into the source input and the amc bar while they have focus, as Textual's Input takes them.
- Tab order: Python is Textual's default, which is DOM order: source, params (left column), mode, tracks (middle),
  run, uxn, outputs (right), then the amc bar. Rust keeps that order when the panels land; no reordering.
- Bare `--tui` parses with no positionals (`source`, `dest_dir` and `commands` are optional to clap; the amc run
  refuses a missing one with a usage line, exit 2). A terminal that cannot start exits 1 with the error, not a panic.

## Current state

- Seam 1 (audio I/O) started: `crates/gk-audio` (workspace `Cargo.toml`). WAV decode and encode
  via `hound`, f32 scaling as `soundfile` (value / 2^(bits-1)). WAV PCM16/24 is bit-identical to
  the oracle's soundfile golden (`tests/reference/rust-oracle`, GREEN). mp3 decode via `symphonia`
  (pure Rust) is in, with a deterministic error-path test. Decode of mp3, ogg, flac, m4a (AAC) and webm
  (Opus) runs on symphonia 0.6.1 with `symphonia-opus` 0.1.3 (pure Rust, MPL-2.0; the only pure-Rust Opus
  decoder that plugs into symphonia that I found). Gapless trims: mp3/ogg/flac by symphonia, m4a by the MP4
  `elst` media_time, webm by the OpusHead pre-skip and the Matroska DiscardPadding (both read in gk-audio,
  since the decoder and mkv reader do not apply them). All five match `tests/reference/decode_golden.json`
  (frames exact, head max diff at most 1 LSB, tolerance 4); verdict stays with oracle.
  A WAV cut short (data shorter than the header claims: a cut download, a crash mid-write) decodes the frames
  present, as Python's readers do (`truncated_wav` corrects the header; porter 2026-12-13: `half.wav`, a 88244-byte
  file whose header claims 176400 bytes of data, decodes to 44100 frames, the same count soundfile reads).
  WAV layouts match `tests/reference/audio_io_layouts_golden.tsv` (float32 mono 44.1k, u8 mono 8k,
  pcm16 3-channel 48k, pcm16 mono 37.8k; oracle 2026-12-06, 4/4 exact). The script CLI renders every
  supported source format end to end and an 8-bit WAV (`crates/gk-cli/tests/source_formats.rs`).
  Resampling is dropped (owner 2026-12-07): no rubato usage anywhere.
- Seam 2 (onset, tempo, beats): `crates/gk-onset`, librosa 0.11 defaults (median onset envelope,
  120 BPM prior, DP tightness 100, trim). Golden tests on the seam-2 click clip and the 25
  hallucination fixtures (`tests/reference/hallucination/`).
- Seam 3 (beat grid): `crates/gk-grid`, pure Rust with no dependencies. `beat_grid_floor`
  (500 ms floor grid below 4 beats) with exact unit tests. Matches `beat_grid_floor_ms` in the
  hallucination golden on all 25 fixtures (H6, checked through the dump harness). Still to port:
  integer subdivisions of the grid (M2+).
- Seam 4 (grain placement, M1 `rw`): `crates/gk-grains`, pure Rust with no runtime dependencies.
  Ports `rolling_window` (windows of grid entries), `calculate_step` / `beat_interval` and the
  per-window grain count of the `rw` chunk loop; grains start on a seeded random entry of each
  window (splitmix64, so distributions match Python, not its exact picks). Gates: every grain start
  is a `beat_grid_floor_ms` entry on all 25 hallucination fixtures for dividers 1, 2, 4, 8 and seeds
  0 to 2 (`tests/hallucination_grid.rs`); window and grain counts equal the Python structure on the
  same 100 cases (checked with a throwaway script, not committed). `snap` (M1 `amc m rw snap`): each grain
  cuts `int(L * U(0.6, 1.4))` ms, then `snap_to_length` stretches it to exactly L (`plan_rw_snap`, `render_rw_snap`).
  Structure only: grain count and frame count match the plain `rw` (CLI: 28 grains, 74088 frames at seed 0 on
  m1_F1_canonical). `tests/reference/rw_snap_golden.json` is not a pick check (picks differ by design) and was
  made with window divider 2; the CLI uses 4, so the golden is open until oracle regenerates it. `snap` with `ss`
  is UNSUPPORTED. Grain shape: `env <0-50>` and `rv <0-1>` are ported for unity speed (`crates/gk-mix/src/shape.rs`,
  `plan_rw_shaped`). The reverse draw follows `_create_chunk`'s order (choice, then uniform when snapping, then
  `random()` when `rv > 0`). The envelope is pydub's fade_in/fade_out, which drops the last frame of a sub-100 ms
  fade-out, so a 120 ms grain is 2645 frames. `rw_env8_rv50_d4` head is exact (max 0 LSB, 74060 frames) on the
  CLI. The same shape runs on `m q` and `m poly` (mono, int16; `cut_grain_i16` in `shape.rs`, reverse draw
  in `q_plan::pick_grain`): default env 8 is the default there too. Checked bit-identical to the Python render
  (env 8 rv 0.5, env 8 rv 0, env 0 rv 0.5 on F1: 72720 frames for `m q` ek 3 en 8, 70560 for `m poly` 4;3). pydub
  cuts `[floor(start), floor(start + len))`, one frame longer than the slot sometimes; a reversed grain reverses
  that whole chunk and keeps the slot's first frames. Still to port: `ss` with env or rv (speed).
- Seam 5 (output mix, M1 `rw_nobpf`): `crates/gk-mix`, depends on gk-audio and gk-grains only.
  `render_rw_nobpf` lays each grain as a `length_ms` slot (source slice truncated at the source end,
  rest silent), concatenates in plan order and cuts to `output_ms`. Unit tests: output length, bit-exact
  slices, truncation and silence, target cut, stereo interleaving. Still open: ms-to-frame rounding
  (floor chosen; the M1 golden confirms it: frame counts match exactly).
- Time stretch (M2, `librosa.effects.time_stretch`): `crates/gk-stretch`, depends on gk-audio only, own
  radix-2 FFT. Matches the four oracle golden cases (sine and grain, rates 0.5 and 2.0) within the fixed
  1e-4 tolerance; the worst case is about 6.7e-5 (librosa 0.11.0, the version the goldens were made with).
  Two details were needed to match librosa's complex64 and
  float32 arithmetic: the STFT spectrum is rounded to f32, and the phase accumulator is kept in f32.
  The reference is version-sensitive: 1.0.1 rewrote `phase_vocoder` (cumulative phase from angle
  differences at `floor(t)`, scipy magnitude interpolation, no phase-advance accumulator), so a
  Python venv with 1.0.1 disagrees with gk by O(0.1-0.5) on every non-power-of-two rate even though gk
  is exact against 0.11 (oracle 2026-12-12: `tests/reference/timestretch/manifest.json` records
  `librosa_version` 0.11.0; the repo `.venv` has 0.11.0, scratch venvs had 1.0.1). Pin 0.11.0 for any
  fresh Python reference or re-baseline every stretch golden together with an owner tolerance decision;
  do not loosen the 1e-4 bound.
  `change_tempo` ports `change_audioseg_tempo` (stretch, then int16 quantisation at scale 2**15-1 with clip
  and round-half-even) and `snap_to_length` ports `snap_to_length` (stretch to the target, then trim or
  zero-pad). `snap_to_length(audio, target_ms)` takes milliseconds like the Python: the stretch rate is
  `len_ms / target_ms` (not a frame ratio, which differs on 22.05k stereo), and the target length is
  `round_half_even(target_ms * sr / 1000)`. Seam 6 golden (`tests/reference/tempo_snap/`, compared in
  `crates/gk-stretch/tests/seam6_golden.rs`): all six cases pass, max abs diff 1 LSB against the fixed 4 LSB
  tolerance. Unit tests cover the grid, full-scale no-wrap, exact length and identity cases.
  Wired into `gk-cli` for whole-track `s` only: `apply_whole_track_speed` runs `change_tempo` on the
  finished mix (Python `AutoMixerRunner.run`), unity is untouched. The Python mix is a pydub
  `AudioSegment`, so the stretch sees int16 samples; the Rust mix is f32 and the phase vocoder is not
  scale-invariant to that rounding (`m lib s 1.3 env 8`: 4103 LSB against the unquantised input,
  4 LSB after quantising to the int16 grid first, against the seeded Python render `seed 7`).
  Quantise before stretching, exactly as the WAV export does: `floor(v * 32768)` clamped to int16.
  Rounding was tried and reverted (2026-12-12): the stretch read-back is `round(v * 32767)` (gk-stretch
  `quantise_pcm`), so a round here double-rounds and moved l2-pin `rw_l_w_s_ss` from the pinned,
  Python-matching bytes (max 30 vs Python) to max 5050; floor keeps them. Per-grain `ss` (Python `_create_chunk`)
  stretches each grain slot with `change_tempo`, and `gk-grains::plan_rw_speed` fills each window while its
  stretched output is below the step, as Python `while chunk_total < int(step)` does. F1 `amc l 250 ss 2`
  gives 77168 frames at seeds 1 and 2, the Python count at the same seeds. No sample-level oracle row for
  the CLI speed path yet; parity row stays `todo`.
- Band-pass (M2, `crates/gk-filter`): `high_pass`, `low_pass` and `band_pass` port pydub 0.25's
  `high_pass_filter`, `low_pass_filter` and `band_pass_filer` on the int16 grid (state from frame 0,
  `int()` truncation toward zero, high-pass clamp before truncation). Self-check against pydub output on
  both committed fixtures at (200, 3000) and (50, 8000): 0 LSB, bit-identical. That check is a scratch run,
  not a golden. Single-channel rw with one band channel (`amc c 200 3000`, F1 seed 0) is wired in
  `gk-mix::render_rw_nobpf(.., band)` (filter per grain slice before the overlay, as Python does) and
  `gk-cli` parses `c <low> <high>`. Against `tests/reference/band_pass_rw_golden.json`: 74088 frames
  (exact) and the first 4096 int16 samples bit-identical (0 LSB, same head sha256). Verdict stays
  with oracle (parity row "Band filter string" is still `todo`). Stretched (`ss`) with a band and
  the two-channel start_cut order are not wired yet.
- Seam 6 slice (M1 CLI, `amc`): `crates/gk-cli` runs decode -> beat_onset_envelope/beat_track
  (tightness 100, trim) -> grid_ms -> plan_rw (sample length 120 ms, divider 4, no target) ->
  render_rw_nobpf -> 16-bit WAV into `DEST_DIR/<stem>_rw.wav`. `--seed` defaults to the clock when
  absent. Frame counts match `tests/reference/m1_golden.json` for F1, F2 and F3 (seed 0): 74088,
  251370, 222264. The M1 reference is speed 1.0 and sample_speed 1.0 (oracle rebase, f73d794), so
  no tempo change is ported for M1. Open at M1 gate: tempo and beat F for F2 and F3 against Python's
  own seed spread (oracle's #35); the tolerance is not changed here.

## Schedule: full port in 24 hours (owner request, 2026-12-06 18:45Z → 2026-12-07 18:45Z)

M1 passed on 2026-12-06 (40-seed KS gate). The rest, in waves. Each wave ends at its checkpoint with the listed
matrix rows `verified` by the oracle, not `ported`. A wave that slips is cut down, not stretched: rows move to the
next wave only by a written line in the porter's wall, and the cut list below is applied in order.

| Wave | Checkpoint (UTC) | Scope | Done when |
|---|---|---|---|
| W1 engine | 12-06 23:30 | Section C complete: mixer choice (`rw`, `poly`, `quantized`, `library`), window divider, euclid, gap-fill, polyrhythm, snap, grain envelope, reverse, source B, series brackets, ranges, cartesian product, seed pack, filename labels; `c raw` and multi-band | every C row verified; one binary renders any `amc` line the Python accepts |
| W2 CLI + tools | 12-07 06:00 | Section A flags (all), G audio I/O, `--low-memory`, destination rules, D cutter, F YouTube via the optional external `yt-dlp` process, H grind scripts as series presets | every A, D, F, G row verified except capture and uxn rows; `--help` lists every Python flag |
| W3 TUI + pult | 12-07 12:30 | B: the full TUI on pure-Rust `ratatui` + `crossterm` (same screens, keys, HELP_TEXT); E: the pult server on std::net (no HTTP crate: `crates/gk-pult`, token gate, realpath jail, state read model; POST routes 501 until wired); A: capture (`--record`, devices) | B and E rows verified (TUI by scripted-keys test against the Python screen model); capture decision recorded (see below) |
| W4 release | 12-07 17:00 | M7: release workflow building and smoke-testing the five shipping targets (plus the CI-only windows gnu check) as one self-contained binary each, README and install notes rewritten, GUI decision applied, tag `python-final`, Python tree deleted | parity matrix has only verified or owner-decision-pending rows; Rust CI green on the tag |

Rules that hold for every wave: one seam per commit; the oracle verifies against Python on the statistical gate
(same grooves, different random picks) with tolerances fixed before the comparison; the hallucination gates H1-H8
stay hard; pure Rust only, no C or system library dependency in the shipped binary.

### W4 acceptance: end state (owner requirement, 2026-12-07 15:00Z)

After the migration the repository holds no old code or leftovers and looks presentable. Executed after the cut gate,
one deletion group per commit, gate after each, history kept (no force-push):

0. Tag `python-final` on the last commit that still has Python.
1. Delete every Python and legacy file (all `.py`, the Python packages, requirements and constraints, the PyInstaller
   spec and workflow, the Python CI, `run*.sh`, the Dockerfile unless replaced by a Rust one) and tracked junk
   (`downloads/*.mp3`, `.superpowers`, `bench/ f/ g/ output/ captures/ staging_obscura/ test_samples/` unless a Rust
   test uses them; what is used moves to `tests/fixtures`). `scripts/grinds/*.sh` become named presets in the Rust CLI
   and the shell files go.
2. Goldens stay as data in `tests/reference` or `tests/fixtures`; their Python generators go. Oracle probes and the
   release smoke become cargo tests or small sh. The plant's `checks/` and `duties.json` move under one directory only
   if the duty paths change in the same commit and the signals stay GREEN; otherwise README documents them.
3. Top level: `README.md LICENSE AGENTS.md Cargo.toml Cargo.lock rust-toolchain.toml .gitignore .gitattributes
   .github/ crates/ docs/ tests/ assets/` (if used), `presets/` or `tools/`, and the plant files.
4. README describes the Rust program: what it is, install from release binaries (Linux, Windows, old macOS), build,
   CLI and TUI use with the `amc` grammar, optional tools (`yt-dlp`, platform recorder and player), testing, layout,
   status. Python is mentioned only as the `python-final` tag.
5. `docs/` keeps architecture, the parity matrix as a record and this file condensed to what is true.

### Python still in gate, CI, workflows and release (oracle inventory, 2026-12-08 08:20Z)

Checked by reading the tracked tree (`git ls-files '*.py'`: 223 files; 106 outside `tests/reference/` and `checks/`).
Each row names the Python that a gate, workflow, duty or release step still runs, and its replacement. Nothing here is
deleted yet; the `python-final` tag is not created.

| Where | What runs Python | Replacement | Cost |
|---|---|---|---|
| `.github/workflows/ci.yml` (whole file) | pytest over `tests/`, `automixer/`, `cutter/`, `capture/`, `pult/`, plus `.github/test_verify_macos_min.py`; uses the Python toolchain and the uxn build | Delete with the Python tree. `rust.yml` already runs fmt, clippy and `cargo test --workspace`. Any pytest case still wanted must be a cargo test first | medium: list each pytest module, port or record as gap |
| `.github/workflows/rust-release.yml:122` | `python3 .github/verify_macos_min.py` checks the macOS minimum version of each binary | Shell with `otool -l` (LC_BUILD_VERSION minos) run on the macOS runner | cheap |
| `.github/workflows/rust-release.yml:131` | `python3 -I tests/reference/release_smoke.py BIN OUTDIR` (exit 0 GREEN, 3 UNKNOWN, 2 RED) | Shell with the same exit contract, or a cargo integration test that runs the built binary | medium |
| `tools/gate.sh:32-37` | `GK_ORACLE_PY` venv runs `tests/reference/compare_m1_dist40.py` for F1, F2, F3; UNKNOWN when the venv is missing | Rust comparator in `tests/reference/rust-oracle` reading the same golden data | medium |
| `tools/release-sync.sh:9` | copies `checks/*.py` into the release `checks/` directory | Copy `checks/*.sh` once they exist | cheap after the duties are ported |
| `duties.json` (9 duties) | producers `checks/disk-floor.py`, `push-lag.py`, `parity.py`, `pult-routes.py`, `signal-coverage.py`, `repo-tidy.py`, `cross-target.py`, `series-counts.py`, `rust-ci.py` | `.sh` producers with the same exit contract (0 GREEN, 2 RED, other UNKNOWN); change the paths in `duties.json` in the same commit | cheap each; `parity.sh` and `cross-target.sh` need the matrix and the cargo check |
| `tools/post-commit-push.sh:6` | comment naming `checks/push-lag.py` | Update the comment when the duty is ported | trivial |
| `tests/reference/*.py` (about 120 files: `make_*`, `compare_*`, `pilot_*`, `*_probe.py`) | golden generators and comparators | Goldens stay as data. Generators become Rust tests or shell (`make_world_plan_reference.sh` is already shell). Generators that only ever ran against the Python program are deleted with it | large; each generator is one row of the parity matrix |
| `scripts/grinds/*.sh` (13 files) | run `main.py` through `$PY` for the grind presets | Named presets in the Rust CLI (W4 step 1) | medium |
| Python program: `main.py`, `automixer/`, `cutter/`, `capture/`, `pult/`, `tui/`, `youtube/`, `utils.py`, `rthook_ffmpeg.py` | the Python program itself, the reference for every golden | Deleted in W4 step 1, after the tag. Parity matrix rows must be `verified` or owner-decision-pending first | blocked by the parity matrix |

Outside the project, not counted here: `tools/release-sync.sh:11` runs the Mishe plant tool
(`mishe_tauftauf` in the Mishe venv). That is Mishe's own tooling, not project code.

Cheapest replacements, in the order to do them: `verify_macos_min` shell, the `post-commit-push` comment, then the
`checks/*.py` to `.sh` ports one duty at a time (each keeps the duty id and exit contract, so signals stay GREEN).
The `release_smoke` and `compare_m1_dist40` replacements and the pytest audit come after.

## Plan of record: owner goals and schedule (owner, 2026-12-07 evening)

Deadline 2026-12-08 12:00Z: gk fully migrated and fully working. Two goals were added to the W1-W4 plan above:

1. **No Python at all** in the project, including `checks/*.py`, test probes and golden generators. Goldens stay
   as data; their generators become Rust or shell.
2. **YouTube search and download in Rust, inside the binary.** This supersedes "`yt-dlp` stays the downloader".
   Design rules: pure Rust, statically linked, no system library, no bundled C JavaScript engine (a pure-Rust one
   such as `boa` is fine). TLS is rustls with no OpenSSL; if no pure-Rust TLS provider works, the owner is asked
   before `ring` is added. Before depending on a YouTube crate (`rusty_ytdl` is the first candidate), its
   maintenance state is recorded here. `yt-dlp` stays an optional fallback when present, with a clear message when
   the native path fails, because YouTube changes often. Status 12-08 04:3xZ (porter): `rusty_ytdl` 0.7.4 is not
   usable as is: its reqwest dependency enables default features, so native-tls and OpenSSL come in. No HTTP or TLS
   crate is in Cargo.lock. The pure parsers are in `crates/gk-youtube/src/native.rs` (watch-page player JSON, the
   plain-url audio pick). Owner approved `ring` for rustls on 12-08 09:00Z (order #667). TLS is now in:
   `crates/gk-youtube/src/http.rs` (ureq 3 with `rustls-no-provider` + `rustls-webpki-roots`; rustls on the ring provider).
   `native::search(query, n)` fetches the results page over HTTPS and ranks it with `rank_entries`.
   Live test `live_search_returns_ranked_hits_over_rustls` (ignored, network) failed intermittently: 3 failures in about
   25 runs, none captured with its error text (the test now prints it). 12-08 09:36Z loop: 2 failures in 20 runs
   (runs 14, 17), error text lost to a `head` cut; a further 25 runs passed. Cause open; the next failing run must save
   its full output. The CLI free-text search is native (`gk-cli` `resolve_source_with` takes the search as a parameter;
   production passes `native::search`, the tests pass the fake yt-dlp). The TUI searcher is native too (`gk-tui/src/run.rs`
   passes `native::search`). Still on yt-dlp: the download step only.
   Live check 12-08 04:40Z (curl, dev only): the search page parses to 15 hits (`native::search_hits`), but the watch
   page's audio formats carry neither `url` nor `signatureCipher`; the stream is `serverAbrStreamingUrl` (SABR). So the
   plain-url pick finds nothing on a watch page today. The download needs an innertube `/player` call with a client
   context that returns direct urls, or SABR. That is the next research step, after TLS.
   Research 12-08 04:49Z (curl, dev only, test video jNQXAC9IVRw): innertube `POST /youtubei/v1/player` with the
   public key, ANDROID 19.09.37 and IOS 19.09.3 contexts (with and without `visitorData` taken from the watch page)
   answers `400 Precondition check failed` (`failedPrecondition`). The WEB and TVHTML5 contexts answer
   `playabilityStatus: UNPLAYABLE, "The page needs to be reloaded"`. No direct url came back from any client. So
   the direct-url path needs a proof-of-origin token (PO token) or a SABR client. That is not a pure-Rust
   one-request fetch; the decision on the download path moves to the owner.
   Research 12-08 14:2xZ (porter, curl, dev only, jNQXAC9IVRw): innertube `/player` with the `ANDROID_VR` client
   (clientVersion 1.65.10, deviceMake Oculus, deviceModel Quest 3, androidSdkVersion 32, osVersion 12L) answers
   `LOGIN_REQUIRED "Sign in to confirm you're not a bot"` without visitor data. WITH `visitorData` taken from the watch
   page (`"visitorData":"..."` in the page HTML, sent in the context and as `X-Goog-Visitor-Id`) it answers OK with 4
   audio formats carrying plain `url` (itags 139, 140, 249, 251; no signatureCipher). A ranged GET of itag 139 returned
   206 with the whole 117526-byte file (`ftyp` box, equal to contentLength). So the direct-url path works WITHOUT a PO
   token. DONE in code: `native::download_audio(video_id)` in `crates/gk-youtube/src/native.rs` (watch page ->
   visitorData; ANDROID_VR player POST via `http::post_json`; `pick_audio` (highest bitrate, plain url); whole-file GET
   via `http::get_bytes` with the same User-Agent). Live test `live_audio_download_fetches_a_whole_stream` passes
   (`cargo test -p gk-youtube --lib -- --ignored live_audio_download`, 13.5 s). CLI WIRED 12-08 14:24Z:
   `gk_youtube::download_native(url, dest)` writes `<dest>/downloads/<title>.m4a|.webm` (the stream's own container,
   not Python's mp3: no encoder needed to fetch; the decoder reads both). Live: `gk https://www.youtube.com/watch?v=jNQXAC9IVRw
   /tmp/porter-yt/out amc m rw` downloaded `Me at the zoo.m4a` (309288 bytes) and wrote the WAV and MP3. Not yet: the TUI
   (`gk-tui` app.rs still answers `DOWNLOAD_UNSUPPORTED` and runs yt-dlp for search/download on its worker), the
   free-text search still uses yt-dlp in the TUI, and the `gk-youtube` yt-dlp download path is still compiled in.
   TUI WIRED 12-08 14:35Z: `App.downloader` (default `no_downloader`, set to `gk_youtube::download_native` in run.rs)
   runs on a worker thread into `output_dir`, then the file loads as the source (`download_source`, `load_source`).
   The yt-dlp module (`gk-youtube/src/ytdlp.rs`, its fake-binary test) and `DOWNLOAD_UNSUPPORTED` are deleted; no
   external program is called anywhere in the workspace. Still open: a second live video and a search hit (only
   jNQXAC9IVRw has been downloaded live); parity rows 153, 158, 159 still cite yt-dlp (oracle asked to re-verify).
   SECOND VIDEO FAILS 14:37Z (porter, dQw4w9WgXcQ): the ANDROID_VR player answers OK, and all four audio streams (itags
   139, 140, 249, 251) answer `403 Forbidden` on their GET, with and without `Range: bytes=0-` (the Range header was
   tried and reverted: no change). So the failure is per video, not per itag. `download_audio` now tries every plain
   audio url, highest bitrate first (`native::audio_candidates`), and reports all failures. Cause open: candidate
   hypotheses are the `n` throttling parameter (not decoded here), a video-specific session check, or the watch-page
   visitorData. Next experiment: fetch the same video's watch page with the `n` parameter inspected in the stream url
   (is `n=` present and does the player js need decoding?), or compare a third video. Owner-level decision if the 403
   is video-wide: a PO token or the SABR path, both out of scope for this release.
   FINDINGS 12-08 15:00Z (porter, curl and gk): the `n` parameter is absent from the failing urls, so throttle decoding
   is ruled out. Three videos tested: jNQXAC9IVRw works, dQw4w9WgXcQ and aqz-KE-bpKQ answer 403 to a ranged GET of
   every ANDROID_VR url (curl, 1 s). The ANDROID (20.10.38) and IOS (20.10.4) player clients answer OK on both failing
   videos. `download_audio` tries ANDROID, IOS, then ANDROID_VR (`native::PLAYER_CLIENTS`).
   STALL CAUSE FOUND AND FIXED 12-08 15:36Z (porter): the stall was the 60 s `timeout_global` in `http.rs`. The
   ANDROID stream of dQw4w9WgXcQ (3.4 MB) arrives in about 108 s, so the cap cut it. Commit 57a579c replaces it with
   per-phase limits (connect 15 s, response 30 s, body 600 s; ureq 3.6 `timeout_recv_body` is a total budget, not
   idle). Live: `gk https://www.youtube.com/watch?v=dQw4w9WgXcQ` writes the webm (EBML magic, 3433755 bytes) about
   2 min after start. IDLE LIMIT 12-08 16:05Z (porter): `http.rs` `read_idle_guarded` reads the body on a worker
   thread and fails after 30 s without a chunk, so a silent stall no longer waits the 600 s total cap. Unit tests
   `complete_body_is_returned` and `stalled_body_fails_after_idle_limit_not_total_cap` pass. Live again 16:05Z:
   `gk <dQw4w9WgXcQ> <dest> amc` wrote `downloads/...webm` of 3433755 bytes (about 1 min).
   aqz-KE-bpKQ (live 15:37Z, same build): NOT a stall. All 3 clients, 43 candidate urls, each answers
   `403 Forbidden` in well under a minute; exit 1. So that video is blocked for these clients, per video.
   FOURTH CLIENT 12-08 15:41Z (porter, live, not kept): WEB_EMBEDDED_PLAYER answers `ERROR: This video is
   unavailable` for aqz-KE-bpKQ; ANDROID, IOS and ANDROID_VR still 403 (42 s, 32 url answers, log
   /tmp/porter-trace/yt3/run.log). Reverted, so the client list is unchanged. Next experiment for aqz: TVHTML5 with
   the watch-page cookies, or accept it as a per-video 403 and test a different public video.
   THIRD AND CONTROL VIDEOS 12-08 16:23Z (porter, live, 59daece build): dQw4w9WgXcQ downloads (3433755 bytes), jNQXAC9IVRw
   downloads (`Me at the zoo.m4a`), and 9bZkp7q19f0 fails for all four clients (every candidate url 403; exit 1; log
   /mnt/mishe-scratch/grainneukeln/live-porter-1620/run.log). So the 403 is per video, not host-wide: the same build and
   network succeed on two other videos in the same minute. Cause still open (not a stall, not throttling `n`, not a
   missing `pot` in the urls seen). Next experiment: TVHTML5 with the watch-page cookies on aqz-KE-bpKQ and 9bZkp7q19f0.
   TVHTML5 AND WEB PROBE 12-08 16:37Z (porter, curl, not kept): with the watch-page cookies and visitorData of
   9bZkp7q19f0, the TVHTML5 and WEB player requests both answer `playabilityStatus` UNPLAYABLE, reason "The page needs
   to be reloaded." (no streaming data). The ANDROID request answers OK, with a `serverAbrStreamingUrl` and plain urls
   that carry no `pot=` parameter, and those urls still answer 403. So the block is most likely a missing PO token
   (BotGuard attestation) for this video, not a client choice. Not added to `PLAYER_CLIENTS`. Probe files: scratch
   /mnt/mishe-scratch/grainneukeln/tv-exp. Owner decision if confirmed: a PO token is out of pure-Rust scope for this
   release; 9bZkp7q19f0 stays a known per-video failure and the gate is the two working videos.
   aqz-KE-bpKQ with TVHTML5 (same probe, 16:38Z): UNPLAYABLE, "The page needs to be reloaded." Both per-video
   experiments listed as next steps are now run and negative.
   MWEB, ANDROID_MUSIC and WEB_CREATOR probe 12-08 16:55Z (porter, curl, scratch `tv-exp2/probe.sh`, not kept): MWEB
   answers UNPLAYABLE for 9bZkp7q19f0 and also for dQw4w9WgXcQ, which ANDROID serves, so it is not a usable fallback;
   ANDROID_MUSIC and WEB_CREATOR answer LOGIN_REQUIRED for both. No untested client remains in the cheap set. Next
   real option is a PO token (BotGuard), which needs the owner decision above.
   RE-TEST 12-09 05:40Z (porter, release gk at master 4025644 build, live, two videos in parallel): `gk <url> <dest> amc m rw`
   exits 0 for jNQXAC9IVRw (`Me at the zoo_rw.wav`, 584740 frames at 44100 Hz) and for dQw4w9WgXcQ (webm downloaded,
   `beats 400 ... grains 301`). Logs /mnt/mishe-scratch/yt-NZ3E/log.txt and /mnt/mishe-scratch/yt-NMEV/log.txt. The
   per-video 403 for 9bZkp7q19f0 and aqz-KE-bpKQ was not re-run this wake. Work is still open: the two-video result is
   a sample, not a clean-machine proof.
   Proof is a live download of one short public video in a
   manual test, not in CI. Release and tag `v*` are not published by the porter; the owner is told when rc3 is ready.
   RE-TEST 12-17 22:15Z (porter, debug gk at master 912b1ad, live): `gk -e 'grid 1 | pick 1' <jNQXAC9IVRw> out.wav`
   exits 0 in 23 s, downloading and writing `out.wav` (75 grains, 843412 frames at 44.1 kHz, 3373692 bytes) and
   `out.mp3` (767999 bytes); the invalid `pick 1` was dropped with its note and the render still ran. The per-video
   403s were not re-run; still a sample, not a clean-machine proof.
   RE-TEST 12-18 07:38Z (release gk at master 71ec8e7, live): the two per-video 403s were re-run and both still
   answer `403 Forbidden` on every candidate url: `aqz-KE-bpKQ` exits 2 in 37 s and `9bZkp7q19f0` exits 2 in 20 s
   (logs `/mnt/mishe-scratch/grainneukeln/yt403-20261218/log_{aqz,9b}.txt`). The block is still per video, not host-wide; work stays
   open as a sample, not a clean-machine proof.

| By (UTC) | Work | One row per commit |
|---|---|---|
| 12-08 00:00 | the 7 TUI rows (B), C pattern grammar, E Run grind, A and J rows | yes |
| 12-08 03:00 | the 11 grind presets (H) | yes |
| 12-08 06:00 | native YouTube (F) | yes |
| 12-08 09:00 | `python-final` tag, then deletion of the Python tree (W4 end state, steps 0-2) | one deletion group per commit |
| 12-08 09:00-12:00 | README, docs, release candidate rc3 (smoke only, no tag) | yes |

Every row is `verified` by the oracle, or `owner decision pending`, before the tag.
6. `cargo fmt`, `clippy -D warnings`, no dead code, TODO, "not ported yet" strings or stray debug prints; crate docs,
   a good `--help`, LICENSE intact, CI badge green, release assets attached to a tag.

Capture (owner decision 2026-12-06: shell-out is fine): a pure-Rust audio-input path does not exist on every platform
without linking the system audio library (ALSA on Linux). Decided: capture is an
optional feature that shells out to the platform recorder (`arecord`, `ffmpeg`, `sox`), like `yt-dlp`, so the
shipped binary stays dependency-free.
Process work that is not the recorder itself goes native (owner decision 2026-12-07): the holders list reads
`/proc/<pid>/fd` instead of running `fuser`, and the SIGINT that stops a recorder is `libc::kill` (Unix; the
libc crate is bindings only), and the LAN addresses come from `/proc/net/fib_trie` instead of `ip addr`.
`yt-dlp` and, on Linux, the platform recorder and player stay external tools.
Owner order #705 (12-08): macOS (CoreAudio) and Windows (WASAPI) record natively through cpal, target-gated so Linux
never builds it (`crates/gk-capture/src/native.rs`, commit d1e9dc6). The native rung is wired: `plan_take` picks it on
macOS/Windows when no source is named and the backend is not pinned, `--record-backend native` selects it, and
`record_take` records in-process without an external recorder. Playback native through cpal is not started.

Cut list, applied in order if a checkpoint is at risk: (1) Uxn ROM control rows, (2) per-platform capture,
(3) the grind shell scripts as presets (keep the series grammar), (4) TUI polish beyond the Python screens.
Never cut: the CLI amc grammar, the TUI's core screens, the hallucination character, the five shipping binaries.

## L2: the renderers today (porter, 2026-12-10)

Four renderers play edit lists, and each mode has its own plan type. Nothing here changes behaviour; this is the map
the L2 unification starts from. Checked by reading `crates/gk-cli/src/main.rs` and `crates/gk-mix/src/`.

| Renderer | Plan type (input) | Used by | Output for the log |
|---|---|---|---|
| `gk_mix::q_plan::render_q_edits_i16_src2` | `&[Edit]` from `q_grain_edit` over the `QGrain` list | `m q` / `pat` (`render_q_pattern`, main.rs) | `gk_grains::Edit` built from the same `QGrain` list |
| `gk_mix::poly_plan::render_poly_edits_i16` | `&[Edit]` from `poly_edits(plan_poly output)` | `m poly` (main.rs) | `gk_grains::Edit` from the poly plan |
| `gk_mix::lib_plan::render_lib` | `lib_edits` (library cluster sequence) | `m lib` (`render_lib`, main.rs:463) | `lib_edits` directly |
| `gk_mix::play_shaped`, `play_snap`, `play_unity`, `play_stretch` over `&plan.grains` (`&[gk_grains::Grain]`) | rw `plan` | `m rw` (main.rs render_m1_traced) | `gk_grains::edit_list` |
| `gk_cli::lang::render` (lang.rs, fn render) | `gk_lang::Edit` (place_ms, source_ms as Option, reversed, len_ms, env_pct, speed_milli) | `gk run` / `gk -e` script path | none |

Observations: the pattern path already has one canonical plan, `QGrain`, and projects it to the three log columns
(`gk_grains::Edit`: place_ms, source_ms, reversed). The script renderer uses a different Edit type.

Decision revised 2026-12-10 (porter, checked by reading the structs): `QGrain` cannot be the canonical plan as it
stands. It has no `speed_milli` (set by `ss`) and no `env_pct` (the taper set by `slice`), and the script path needs
both to produce the same bytes. Also `gk-lang` depends on `gk-mix` (gk-lang/Cargo.toml), so `gk_lang::Edit` cannot
become a projection of a `gk-mix` type without the dependency running the other way. Revised L2 step 1: define the
canonical edit-list type in the lowest shared crate (`gk-grains`, which both `gk-mix` and `gk-lang` can reach), with
the union of the fields the renderers read (place, source as Option, reversed, len, env, speed, and the `QGrain`
fields the mixer needs: cut, fill, shaped, slot). Then `gk_lang::Edit` becomes a re-export or a thin projection of it,
and `QGrain` maps onto it with the fields it lacks set to their defaults. No byte changes; each step must keep
`pattern_render_golden` (10 PCM hashes) and the other goldens byte-identical.

### L2 step 2 (porter, 2026-12-10): one renderer plays the canonical list for m q, m poly, m lib

Step 1 (cce149e, a49cf8b, 2c89d3b) gave `gk_grains::Edit` the fields `len_ms`, `env_pct` and `speed_milli`. Step 2
makes the three modes that already carry them play that list through one renderer:

- The renderer takes a `&[gk_grains::Edit]` and the render arguments (taper, speed, channel layout) and produces the
  PCM. The `m q`, `m poly` and `m lib` plans are converted into the list before rendering.
- The old per-mode renderers (`render_q_channels_i16_src2`, `render_poly_channels_i16`, `render_lib`) stay in place
  until the hash check passes. They are deleted in the step that follows, not in this one.
- Check before the old renderer is removed: `cargo test -j2 -p gk-cli --test pattern_render_golden` must report
  1 passed, and every PCM hash and log column must be byte-identical. The gong render pin
  (`tests/gong_render_pin_check.py`, oracle) runs when primaries exist.
- Stop rule: if a hash changes, revert the edit, not the golden. Do not loosen a tolerance.
- Not in this step: `m rw` (it has no edit list yet) and the script path (`gk_cli::lang::render`).

Status (porter, 2026-12-10 18:30Z), found while reading the renderers:

- `m lib` is already list-driven: `lib_plan::render_lib` takes `&[Edit]`. Its step needs only the hash check.
- `m q` and `m poly` are not yet. The `Edit` list lacks what their renderers read: `q` needs the fill flag (fill gain),
  the slot (accent per slot), the shaped flag (taper), `cut_ms` (snap stretch) and the src2 band choice; `poly` needs
  the stream index (which stream buffer), the shaped flag and the per-stream band. Renderer arguments cannot supply
  these per grain.
- Decision (porter): step 2a is `lib` alone (hash check). Step 2b extends `gk_grains::Edit` with the per-grain fields
  above, filled by the `q` and `poly` plans, and then routes `q` and `poly` through the same renderer. The constructors
  to update are in `gk-cli` (`main.rs`, the three `Edit {` sites), `gk-lang` (`lib.rs`) and the `gk-cli` lang tests.
  Oracle review is asked only if the list gains a field that changes what a script can express.

Progress (porter, 2026-12-10 19:22Z):

- Done, f559656: `gk_grains::Edit` gained `fill`, `slot`, `shaped`, `cut_ms` (defaults keep the other modes' bytes).
  `m q` plays its edit list through `render_q_edits_i16_src2`. `pattern_render_golden` 1 passed; the gk-mix,
  gk-grains and gk-cli tests pass. The old QGrain renderer remains and converts through `q_grain_edit`.
- Done, step 2b for `m poly` (porter, 2026-12-10 19:30Z): `gk_grains::Edit` gained `stream` and `band` (defaults 0 and
  None; `Edit` drops `Eq` because of the f64 band). `poly_edits` converts the poly plan to the list, and
  `render_poly_edits_i16` plays it; `render_poly_channels_i16` is now a thin wrapper over it. Checks: the
  `pattern_render_golden` test passes, and the gk-mix, gk-grains and gk-cli test runs (40 result lines, all ok, including
  `poly_ss_stereo_golden` and `grain_log`) pass.
- Open: the old `m poly` plan-based renderer stays as the wrapper's body until the hash check on the existing recipes is
  signed off by the oracle; then the per-mode renderers can be deleted in one commit.
  Deleted 2026-12-11 (porter): the plan-based wrappers `render_q_mono_i16`, `render_q_mono_i16_speed`,
  `render_q_channels_i16_speed`, `render_q_channels_i16_src2`, `render_poly_mono_i16` and
  `render_poly_channels_i16` are gone from production code (`#[cfg(test)]` shims remain for the unit tests).
  `l2_pin_check.py` on the rebuilt release binary is byte-identical to the pre-deletion baseline (12/12 SAME).
  Deleted 2026-12-11 (porter): the `m rw` plan wrappers `render_rw_shaped` (gone) and `render_rw_snap`/`render_rw_nobpf` (`#[cfg(test)]` shims) are replaced in production by `play_*` over the plan's grains (`rw_edits` later removed, see step 3); `l2_pin_check.py` 12/12 SAME before and after.
  Done 2026-12-11 (porter): the multi-channel `rw` path (`c` band list) no longer has a plan-based renderer:
  `gk_mix::channels::layer_slots` turns the start rows into the slot list and `play_layers` plays it
  (`render_rw_channels` removed; `src2_head_matches_oracle_golden` and the gk-cli and gk-mix suites pass).

### L2 step 3 (porter, 2026-12-11): the `m rw` edit list is `gk_grains::Grain`

Done in this wake, one commit. `m rw` had its own player input, `gk_mix::SnapEdit`, built by `rw_edits(plan)` as a
field-for-field copy of `Grain`. The four players (`play_shaped`, `play_snap`, `play_unity`, `play_stretch`) read
exactly `start_ms`, `cut_exact_ms`, `length_ms` and `reversed`, all of which `Grain` already has. So they now take
`&[Grain]` (`&plan.grains`) directly; `SnapEdit`, `from_grain` and `rw_edits` are deleted. No byte changes.

- The log is unchanged: `gk_grains::edit_list(&plan)` still builds the trace from the same plan.
- `gk_grains::Edit` has no `cut_exact_ms` (the float cut end pydub floors, e.g. 56.43 ms for `l /7`). It is not
  dropped: the players still read it from `Grain`. Add it to the shared edit type only if a second renderer needs it.
- Checks: `cargo test -j2 -p gk-mix` 78 unit + integration ok; `cargo test -j2 -p gk-cli` all result lines ok;
  `python3 -I tests/l2_pin_check.py --gk target/release/gk` 12/12 SAME (3 intentional lib rows after 88547fe).

### Script-path pin (oracle, 2026-12-12): `tests/lang_pin_check.py`

The amc pin (`tests/l2_pin_check.py`) covers the amc path only. The L2 refactor must also keep the
script path (`gk -e 'SCRIPT' SOURCE OUT.wav`) byte-identical, so `tests/lang_pin_check.py` records the
sha256 of 11 fixed scripts (seed 7, `tests/reference/hallucination/real_rhythm_100bpm.wav`) in
`tests/reference/lang_pin_golden.json`, recorded at bee8b62, and exits 2 on any change. Tolerances: none;
do not edit the golden to pass. `python3 -I tests/lang_pin_check.py --gk target/release/gk` is 11/11
SAME at bee8b62, and a deliberately wrong hash goes RED (negative control run 2026-12-12).
Re-check 2026-12-12 03:48Z (HEAD a8cd2d1, release gk rebuilt from it): 11/11 SAME, so the two lang
commits since the recording (a8cd2d1's caps, no pattern in the pin near either bound) kept every byte.
A RED at HEAD came from the REPO-LOCAL `target/release/gk` (06:35Z, one day old), not from the
source: the default `--gk` path points there, so rebuild it before believing a RED. Bisected in a
scratch worktree at 0ec3e19 and at a8cd2d1 (with and without the uncommitted q_plan edit): all GREEN.
Not covered: `c` bands and `m lib sim|con lk` have no script analogue (no band operator, lib not in v1).

Re-pin 2026-12-13 (oracle): at HEAD the pin went RED on `rw_snap_sw_analogue` only. Bisected by
building the debug gk at each candidate commit: GREEN through f393bfa's parent (6005ad6) and at
3656ed3, e8dedc3, 9076da8, f43199f, 7b5986d; DIFF from f393bfa (gk-stretch: subtract the two float32
angles before phi_advance). That is the same commit and the same recipe family that moved the amc
pin's `rw_snap_sw`; it was re-pinned there (8a39dcd) only after measuring against the Python reference
(max 2 LSB, 0 samples over 4, same frames and RMS ratio; before 249 LSB). The lang pin golden was
never updated for it, so only that one hash was re-recorded from the HEAD binary; the other ten still
equal the bee8b62 recording (`python3 -I tests/lang_pin_check.py --gk ...` 11/11 GREEN after).

Same trap on the amc pin, 2026-12-12 18:25Z (porter): `checks/l2-pin.py` reported RED for
`rw_l_w_s_ss`, `rw_l_w_ss_long` and `rw_snap_sw` against a release gk built at 17:54Z, after e8dedc3
(16:55Z, the floor revert). A `cargo build -j2 --release -p gk-cli` (11 s, incremental) from e5a5698
gave 12/12 SAME again, so the 17:54Z binary was not built from a source tree at HEAD (all stale
worktrees are older: 3b849a3, f43199f, b8bc067, 3656ed3, 0eebdb4, 67af1f9). Nothing was wrong in
the source and no golden was re-pinned. The binary carries no commit stamp, so the only guard is
the mtime check in `checks/l2-pin.py`: rebuild the release before reading a RED.

Re-pin 2026-12-17 (oracle): HEAD's gk-lang commits through 6671272 moved the pin RED on `mirror`
only (10/11 SAME). 6671272 drops a mirror reflection that lands at or past the source end; on the
8 s fixture the partial last cycle's hit at 7852 ms reflected to 8381 ms, so `mirror` now gives
39 grains / 184800 frames / sha256 436dabbadd702912 instead of 40 / 198119 / 36137eb26e2efaa9.
The pre-change binary's dump matches HEAD's on all 39 kept lines (drops only `8381 7852 0`), which
matches docs/language.md's placement rule. Only `mirror` is re-pinned (TOLERANCES.md "lang pin
re-pin after 6671272 mirror past-end drop"); the other ten recipes are unchanged and the pin is
11/11 GREEN. The pin checker is manual (not in `gate.sh fast`), so behaviour-changing seams must
still be checked against it; report pin drift to oracle.

### gk-eval (porter, 2026-12-15): the script seam is a pure crate

`crates/gk-eval` holds what `gk -e`/`gk run`/`gk repl` and any wasm build share: `analyse` (the M1 beat
list, `gk_grid::grid_ms`, `gk_grains::beat_interval`), `evaluate` (parse + `evaluate_with_band`, onsets
detected only when a statement asks), `run_script` (the empty/no-grain refusals with their notes, then
`render`), `render`, `planned_frames` (the 2^29-frame limit), `fit_grain_to_slot`, `apply_taper` and
`grain_log` (the `place_ms source_ms reversed` columns). It does no file I/O and depends only on
gk-audio (without `mp3-encode`), gk-feedback, gk-filter, gk-grains, gk-grid, gk-lang, gk-mix,
gk-onset and gk-stretch, so it checks for `wasm32-unknown-unknown` (`cargo check --target
wasm32-unknown-unknown -p gk-eval`, 2026-12-15). `crates/gk-cli/src/lang.rs` keeps the file and
terminal side: reading the script and source, levelling and writing the WAV/MP3, the grain log file,
the REPL and its preview player. No behaviour change: `tests/lang_pin_check.py` 11/11 SAME after the
move (release gk from this commit).

### gk-web (porter, 2026-12-15): the browser instrument is the same bytes

`crates/gk-web` is the wasm32 side of `web/`: `Session::load(name, bytes)` decodes with
`gk_audio::read_audio_bytes` (the in-memory twin of `read_source`: same extension rule, WAV repair,
M4A edit-list trim, WebM padding) and analyses once with `gk_eval::analyse`; `Session::eval(script)`
runs `gk_eval::run_script` and returns JSON `{ok, wav (base64), grains, notes, edits}` or
`{ok: false, code, error, notes}`. `WebGk` is the wasm-bindgen surface. The WAV is the CLI's exact
path (clamp and 16-bit quantise, `normalize_loudness`, `encode_wav_i16`), and the equality is
measured, not assumed: `seed 7 | grid 1 | pat tresillo` on `/mnt/mishe-scratch/wp/webs/src2s.wav`
gives sha256 `3df1e616…` from the wasm and from the release gk (oracle's pin), and a 3-minute
stereo 44.1 kHz source gives `678f5b55…` from both.

Measured 2026-12-15 in node 20 (wasm-bindgen 0.2.130 glue, release wasm 2.0 MB after wasm-bindgen):
2 s source load+render 6 ms; 30 s stereo load 2.6 s, render 0.3 s, peak RSS 140 MB; 3 min stereo
load 14.5 s, render 1.3 s, peak RSS 532 MB. The CLI on the same 3-minute source: 9.2 s, 171 MB.
Wasm is slower because wasm32-unknown-unknown has no threads and the module is single-threaded;
memory is the browser budget risk, so the page warns on long sources.

Update 2026-12-16 (7c7b9a8): the page decodes non-WAV audio (MP3/OGG/FLAC/M4A/opus) and a video file's audio
track in-page (`decodeAudioData` -> WAV16, then the same wasm WAV path); a video source also gets a picture
preview synced to the edit list and a grain timeline (playback only, no muxed export). "An example" generates
a fresh script each click (`web/examples.js`) and `web/explain.js` explains each script segment. Chromium-
verified: real mp3/ogg/flac/m4a load, generated example renders, video regression clean, zero console errors.

Update 2026-12-16 (snippet auto-preview, owner feedback via #2594): auto-preview no longer renders the
whole track per keystroke pause. `gk_eval::run_script_window` / `render_window` evaluate the script over
the whole source exactly as `run_script` (same grid, seed and draws), then render only edits placed before
the window into a window-length buffer, clipping a crossing grain; later grains are skipped before any
sample copy or `change_tempo`. Snippet samples equal the full render's prefix before loudness levelling
(tests in `gk-eval`, incl. reversed/tapered grains); `run_script_window(.., None)` and a window past the
last grain are byte-identical to `run_script`. `gk-web` `eval_preview` uses about 16 beats clamped to
8-20 s (12 s fallback with no beat), returns `preview`/`preview_ms` and window-filtered edits. The page
labels previews "Preview · first Ns", plays them, but disables WAV/grain downloads and saves no take;
Run (Ctrl+Enter) still renders the full take byte-identical to the CLI (pin test unchanged).
Browser proof (180 s wav, beat 511 ms): preview 12 ms / 8 s / 24 grains, downloads off, takes 0; full Run
141 ms / 180 s, downloads on, takes 1; 0 page errors.

Media grabbing in the web page (owner #2596, updated 2026-12-16): the page now has a link input.
Decision: (b) direct `http(s)` media URLs that permit CORS (e.g. archive.org) are fetched in-page;
(a) YouTube and non-CORS hosts go through an optional self-hosted grabber endpoint configured with
`?grabber=https://host/grab` (saved in `localStorage`): the page POSTs JSON `{"url"}` and receives
media bytes (`Content-Type` decides video/audio; `X-Gk-Filename` optional; CORS headers required).
The repo carries only the client protocol — a grabber using yt-dlp/ffmpeg stays outside the CC0
repo. (c) if neither path can fetch a link, the page shows a plain note naming the link and reason
and points at gk CLI / file drop; no silent fallback. Chromium proof (real page served locally,
2026-12-16): archive.org mp3 loaded directly as `mpthreetest.mp3` (12.4 s, beat 576 ms), 33 grains
rendered, downloads enabled; YouTube `jNQXAC9IVRw` via a local test grabber loaded as video
(19.1 s, beat 256 ms), 112 grains, 112 timeline bars, preview `currentTime` advanced 0.33 -> 1.83 s
with a live grain highlighted; a refused YouTube grab and a no-grabber YouTube/HTML link each showed
a plain note; dropped mp4 file still loaded with picture preview and timeline. Remaining deployment
step: the public GitHub Pages build has no grabber URL configured by default, so a public YouTube
paste needs the owner/operator to host a grabber and open/deploy the page with `?grabber=...`.

Update 2026-12-16 (owner feedback via operator, web mix-as-source): after a full Run, the page's
"Use mix as source" button sends the rendered WAV bytes through the worker's `load` again, so
`gk_eval::analyse` performs fresh beat detection on the mix as a new audio-only source named
`mix-<takeId>.wav`. Previews stay source-ineligible (they are not full takes and have no download).
The original source's analysis is never reused; the source line shows the mix's own duration and
beat ms. Chromium check: a 12 s click source (beat 499 ms) rendered with `seed 7 | grid 1 | stretch 0.5`
became `mix-aa3a9593.wav` at 24.5 s and beat 998 ms; a full Run over the mix rendered, and a preview
disabled the control. A 4 s video source became `mix-2300491e.wav` and turned the picture preview off.
