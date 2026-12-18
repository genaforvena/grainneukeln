#!/bin/sh
# Quality gate for the Rust port. Usage: tools/gate.sh [fast|full]
#   fast: cargo fmt --check, clippy -D warnings, cargo test (workspace), oracle comparison harness
#   full: fast + cargo check for every delivery target (Linux musl, Windows, macOS x86_64/aarch64)
# Exit 0 GREEN, 2 RED (a step failed), 3 UNKNOWN (cargo or a target is missing: never reported green).
set -u
mode=${1:-fast}
repo=$(cd "$(dirname "$0")/.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/mnt/mishe-scratch/grainneukeln/target}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
# Serialize gate runs: the pre-commit hook and the signal probe can start together on the same
# shared target dir, and overlapping cargo builds can replace a test binary between build and exec
# (observed 2026-12-18 20:21Z: gk_query "could not execute process ... No such file or directory").
mkdir -p "$CARGO_TARGET_DIR" || exit 3
if command -v flock >/dev/null 2>&1; then
  exec 9>"$CARGO_TARGET_DIR/.gk-gate.lock" || exit 3
  flock 9 || exit 3
fi
# The automatic gate probe runs every 30 min and leaves a ~1.8 GiB debug tree on the spare
# drive, whose free floor is 60 GiB; clean it on exit while still holding the gate lock (same
# cleanup the porter did by hand after every build).
# Direct cargo runs from wakes do not take the gate lock, so cleanup must not pull the debug
# tree out from under them: take cargo's own profile locks (flock), and skip while any process
# with this target/debug/ in its cmdline is active (cargo holds the locks, and its rustc/clippy
# children and test binaries fall under the cmdline check; do not pgrep host-wide cargo/rustc,
# or another plant's build would keep this tree from ever being cleaned). Keep the two lock
# files so a waiting cargo shares the same lock identity and rebuilds into the same directory.
cleanup_debug() {
  d="$CARGO_TARGET_DIR/debug"
  [ -d "$d" ] || return 0
  locked=0
  if command -v flock >/dev/null 2>&1; then
    exec 8>"$d/.cargo-lock" || return 0
    if ! flock -n 8; then exec 8>&-; return 0; fi
    exec 7>"$d/.cargo-build-lock" || { exec 8>&-; return 0; }
    if ! flock -n 7; then exec 8>&- 7>&-; return 0; fi
    locked=1
  fi
  if command -v pgrep >/dev/null 2>&1; then
    if pgrep -f -- "$CARGO_TARGET_DIR/debug/" >/dev/null 2>&1; then
      [ "$locked" = 1 ] && exec 8>&- 7>&-
      return 0
    fi
  fi
  find "$d" -mindepth 1 -maxdepth 1 ! -name .cargo-lock ! -name .cargo-build-lock \
    -exec rm -rf {} +
  [ "$locked" = 1 ] && exec 8>&- 7>&-
  return 0
}
trap cleanup_debug 0
cd "$repo" || exit 3
command -v cargo >/dev/null 2>&1 || { echo "UNKNOWN: cargo not found"; exit 3; }
[ -f Cargo.toml ] || { echo "UNKNOWN: no Cargo.toml at $repo"; exit 3; }
red=0
step() { name=$1; shift; if "$@" >"${TMPDIR:-/tmp}/gk-gate.$$.out" 2>&1; then echo "ok   $name"; else echo "FAIL $name"; tail -25 "${TMPDIR:-/tmp}/gk-gate.$$.out"; red=2; fi; rm -f "${TMPDIR:-/tmp}/gk-gate.$$.out"; }
step fmt cargo fmt --all --check
step clippy cargo clippy --workspace --all-targets -- -D warnings
step test cargo test --workspace
if [ -f tests/reference/rust-oracle/Cargo.toml ]; then
  step oracle-fmt cargo fmt --manifest-path tests/reference/rust-oracle/Cargo.toml --check
  step oracle-compare cargo run -q --manifest-path tests/reference/rust-oracle/Cargo.toml
fi
if [ "$mode" = full ]; then
  unk=0
  # M1 rhythm-hallucination gates H1-H3, H5, H6 (TOLERANCES.md) on the 25 fixtures; dump is produced fresh.
  hd=${GK_HALLU_DIR:-/mnt/mishe-scratch/grainneukeln/gate-hallu}
  mkdir -p "$hd"
  step oracle-hallucination sh -c "GK_HALLU_OUT=$hd/hallu.tsv cargo test -q -p gk-onset --test hallucination_dump -- --ignored && cargo run -q --manifest-path tests/reference/rust-oracle/Cargo.toml --bin oracle-hallucination -- $hd/hallu.tsv"
  # M1 distributional gate (owner amendment, TOLERANCES.md): KS on tempo and beats, exact frame count, median.
  # Needs the Python reference venv and the 40-seed Rust renders; either missing is UNKNOWN, never green.
  gpy=${GK_ORACLE_PY:-/mnt/mishe-scratch/grainneukeln/ci-pinned-venv/bin/python}
  gren=${GK_M1_RENDER_ROOT:-/mnt/mishe-scratch/grainneukeln/m1-oracle/dist40-rust-r3}
  if [ -x "$gpy" ] && [ -d "$gren" ]; then
    for f in F1 F2 F3; do step "m1-dist40:$f" "$gpy" tests/reference/compare_m1_dist40.py "$gren" "$f"; done
  else
    echo "UNKNOWN m1-dist40: python ($gpy) or renders ($gren) missing"; unk=3
  fi
  for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-pc-windows-gnu x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin; do
    if ! rustup target list --installed 2>/dev/null | grep -qx "$t"; then echo "UNKNOWN target $t not installed"; unk=3; continue; fi
    step "check:$t" cargo check --workspace --target "$t"
  done
  [ "$red" = 0 ] && [ "$unk" != 0 ] && red=3
fi
[ "$red" = 0 ] && echo "GATE GREEN ($mode)" || echo "GATE exit=$red ($mode)"
exit $red
