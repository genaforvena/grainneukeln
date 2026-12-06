# Rust port

Goal: grainneukeln as one Rust codebase, with no Python left: beat detection, grain slicing,
mixing, TUI, mic capture and the `pult` server. It ships as **self-contained binaries** for
Linux, Windows and old Macs, which is a main reason for the port.

## Scope: full functionality, both interfaces

The port keeps **both the TUI and the CLI**, and **every capability the Python program has**:
every command-line flag and parameter, every TUI screen and key binding, config loading, source
selection and capture, the mixers and pattern iterators, `automixer` series, `cutter`, `pult`
server, `youtube` search and download, and the grind scripts' workflows. Nothing is dropped or
simplified without the owner's explicit decision.

`docs/parity-matrix.md` is the checklist, owned by `oracle`: one row per capability (entry
point in the Python code, the CLI flag or TUI screen, its Rust location, the oracle check that
covers it, status `todo | ported | verified | owner decision pending`). It is built first, from the
code, `README.md`, `docs/TUI_GUIDE.md`, `docs/PARAMETERS.md` and the scripts. A seam is done only when
its rows are `verified`; the Python is deleted only when every row is `verified` or owner-decided.

## Delivery targets (hard requirements)

- Linux x86_64 and aarch64 (static, musl), Windows x86_64 (MSVC or gnu), macOS x86_64 with a
  deployment target as old as the toolchain allows (`MACOSX_DEPLOYMENT_TARGET`, 10.12 or
  older if rustc still supports it) and macOS aarch64.
- **Pure Rust, no C or system library dependencies** (no ffmpeg, no libsndfile, no OpenSSL).
  Decode with `symphonia`, resample with `rubato`, FFT with `realfft`, WAV with `hound`, mic
  and playback with `cpal`, TUI with `ratatui` + `crossterm`, CLI with `clap`, server with a
  small pure-Rust HTTP stack. A new dependency that needs a C toolchain or a system library
  needs a written reason and a cross-target check.
- `yt-dlp` stays an **optional external tool**, found on PATH at run time; the binary works
  without it. No Python anywhere in the shipped program.
- The PySide6 GUI (`main_window.py`, `ui/`) is the one open scope question: it is ported last,
  as `egui`, or dropped, and only the owner decides which. Until then it stays in the parity
  matrix as `owner decision pending`, not as dropped.

## What "same" means (the oracle)

Two runs already differ (grain picks are random), so output is judged by distributions, not
samples. The Python code stays in the repo as the reference until parity and is then deleted
(tag `python-final` before deletion).

1. **Feature oracle.** A script runs librosa on `tests/fixtures` and stores tempo, beat times
   and onset envelope as golden JSON. The Rust beat tracker must match within tolerance (tempo
   ratio, beat F-measure), tolerances fixed before the code is compared.
2. **Statistical oracle on output.** For a fixed seed set, Rust and Python outputs are
   compared on grain-length histogram, RMS envelope correlation, spectral-centroid spread and
   onset alignment to the source grid.
3. **Deterministic parts stay exact:** the beat grid, slice boundaries and config handling
   have bit-level tests ported from `tests/test_bit_identity.py` and friends.
4. **Cross-target check.** Every slice must build for the delivery targets above.

## Milestone M1: "single line" end to end (target: tonight, 2026-12-06)

The first thing that must work is one vertical slice, not a wide horizontal layer. **One source
file in, one rendered WAV out, through the default mixer, no filters:**

    grainneukeln-cli SOURCE DEST_DIR amc [seed N]      # the Rust binary, same positional grammar as main.py

- **In scope:** decode one audio file (WAV/mp3/flac/ogg, seam 1, done), onset envelope, tempo and beat
  tracking (seam 2), beat grid and snapping (seam 3), grain slicing and shapes (seam 4), the
  **default mixer** (`rw`) with the **band-pass off** (`rw_nobpf`), `--seed`, and WAV output.
- **Out of scope until M2+:** band-pass, tempo change, groove and every other effect; `poly`,
  `quantized` and `library` mixers; patterns and series; `--low-memory`; TUI, capture, pult, YouTube.
  None of these is dropped: they stay `todo` in `docs/parity-matrix.md`.
- **Reference:** the Python `rw_nobpf` mode, which `tests/test_bit_identity.py` already pins on fixtures.
- **Acceptance (all by the oracle, tolerances fixed before the Rust is compared):** on at least three
  fixtures and a fixed seed set, the Rust output matches the Python one on tempo ratio and beat
  F-measure, output frame count (`fc`), grain-length histogram and RMS-envelope correlation;
  `cargo build --release` produces one self-contained binary that `tools/gate.sh full` accepts for all
  six delivery targets; the Rust CI is green on the commit that lands it.
- M1 is an **expansion base**: every later seam extends this binary, nothing is rewritten.

After M1 the order is: M2 effects (band-pass, tempo, groove, grain shape), M3 the other mixers,
patterns and series, M4 the full CLI surface (every flag), M5 the TUI, M6 capture, pult, YouTube,
M7 release CI and retiring the Python. The GUI stays `owner decision pending`.

## Seams, in port order

1. audio I/O (decode, resample, write) 2. onset envelope and tempo/beat tracking 3. beat grid
and snapping 4. grains and shapes 5. mixers (default, poly, quantized, library, patterns)
6. config and CLI 7. TUI 8. mic capture 9. `pult` server and `cutter` 10. release CI and
retiring the Python.

Each seam is a crate (or module) with its golden test, landed as its own commit.

## Current state

- Seam 1 (audio I/O) started: `crates/gk-audio` (workspace `Cargo.toml`). WAV decode and encode
  via `hound`, f32 scaling as `soundfile` (value / 2^(bits-1)). WAV PCM16/24 is bit-identical to
  the oracle's soundfile golden (`tests/reference/rust-oracle`, GREEN). mp3 decode via `symphonia`
  (pure Rust, mp3 feature only) is in, with a deterministic error-path test; no mp3 golden yet.
  Still to port: ogg, flac, m4a, webm (symphonia features), resampling (rubato), float/8-bit/
  multichannel goldens.
