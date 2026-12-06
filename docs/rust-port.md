# Rust port

Goal: grainneukeln as one Rust codebase, with no Python left: beat detection, grain slicing,
mixing, TUI, mic capture and the `pult` server. It ships as **self-contained binaries** for
Linux, Windows and old Macs, which is a main reason for the port.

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
- The PySide6 GUI is dropped; the TUI is the interface. A GUI later would be `egui`.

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

## Seams, in port order

1. audio I/O (decode, resample, write) 2. onset envelope and tempo/beat tracking 3. beat grid
and snapping 4. grains and shapes 5. mixers (default, poly, quantized, library, patterns)
6. config and CLI 7. TUI 8. mic capture 9. `pult` server and `cutter` 10. release CI and
retiring the Python.

Each seam is a crate (or module) with its golden test, landed as its own commit.
