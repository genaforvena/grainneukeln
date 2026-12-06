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
  for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-pc-windows-gnu x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin; do
    if ! rustup target list --installed 2>/dev/null | grep -qx "$t"; then echo "UNKNOWN target $t not installed"; unk=3; continue; fi
    step "check:$t" cargo check --workspace --target "$t"
  done
  [ "$red" = 0 ] && [ "$unk" != 0 ] && red=3
fi
[ "$red" = 0 ] && echo "GATE GREEN ($mode)" || echo "GATE exit=$red ($mode)"
exit $red
