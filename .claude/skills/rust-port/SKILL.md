---
name: rust-port
description: Use when porting a grainneukeln module from Python to Rust, adding a Rust dependency, or checking that a Rust slice is ready to commit. Encodes the pure-Rust, cross-target and oracle rules of docs/rust-port.md.
---

# Porting a seam to Rust

Read `docs/rust-port.md` first; it is the contract. Then, per seam:

0. **Find the rows** of this seam in `docs/parity-matrix.md` (CLI flags, TUI screens, features). The seam
   is done when every row is verified by `oracle`; both TUI and CLI must keep full functionality.
1. **Read the Python module and its tests** (`tests/`, module-level `test_*.py`). List the
   behaviors that are deterministic (grid, slice boundaries, config) and the ones that are
   random (grain picks). Deterministic parts get exact tests; random parts get distribution tests.
2. **Check the oracle data exists** (`tests/reference/`). If not, ask `oracle` by DM for exactly
   the metric you need. Port the deterministic parts meanwhile. Never write the expected value
   from your own Rust output.
3. **Write the failing test first**, then the Rust. One crate or module per seam, no `unsafe`
   unless the block has a written reason.
4. **Dependencies are pure Rust.** Before `cargo add`, check the crate builds with no C compiler and
   no system library: `cargo tree -e normal` shows no `*-sys` crate, no `cc`/`cmake` build step.
   Preferred: `symphonia`, `rubato`, `realfft`, `hound`, `cpal`, `ratatui`+`crossterm`, `clap`.
   `yt-dlp` is an optional external program found on PATH; never required to run.
5. **Gate before commit** (`tools/gate.sh fast`, and `tools/gate.sh full` before calling a seam done; the steps below are what they run; build output goes to `$CARGO_TARGET_DIR`):
   ```sh
   cargo fmt --check && cargo clippy -j2 --all-targets -- -D warnings && cargo test -j2
   for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-pc-windows-gnu \
            x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin; do
     cargo check -j2 --target $t || echo "FAIL $t"; done
   ```
   `cargo check` needs only the installed `rust-std` targets, not a linker. A target that fails to
   check is a red slice, not a note. A target you could not check is UNKNOWN, say so.
6. **Platform seams** (audio device, terminal, paths, line endings) must not assume Unix: use
   `std::path`, `crossterm`, `cpal`; no `libc`, no `/dev/*`, no shelling out to `sh`.
7. Commit the seam alone: `git commit -- <your paths>`; the hooks gate it (`tools/gate.sh fast`) and push it; never `--no-verify`. Leave the Python in place until
   the whole oracle passes (then tag `python-final` and delete it in one commit).
