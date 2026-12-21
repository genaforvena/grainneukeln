#!/bin/sh
# Detector: the Rust workspace builds for every delivery target with no C or system dependency.
#
# Runs `cargo check --workspace --target T` for each target in TARGETS (Linux musl, Windows, macOS on
# x86_64 and aarch64), and reads each target's build graph (`cargo tree --target T`) for C-backed
# crates (`*-sys` other than the pure-Rust windows-sys / linux-raw-sys, and `cc` / `cmake` /
# `pkg-config`). `cargo check` type-checks without linking, so it proves the code compiles for the
# target, not that a binary links; the producer says so in its output.
#
# Exit status:
#   0  GREEN: every target type-checks and no C dependency in the delivery graphs
#   2  RED: a target fails to check or a C-backed crate is in a delivery target's graph
#   3  UNKNOWN: cargo/rustup or a target's std is missing, or the build graph/lock is unreadable
#
# Build output goes to CARGO_TARGET_DIR (default: /mnt/mishe-scratch/grainneukeln/target), never the repo.
set -u

script_dir=$(cd "$(dirname "$0")" && pwd -P) || {
  echo "UNKNOWN: cannot resolve the checks directory"
  exit 3
}
ROOT=$(cd "$script_dir/.." && pwd -P) || {
  echo "UNKNOWN: cannot resolve the repository root"
  exit 3
}

TARGETS='x86_64-unknown-linux-musl
aarch64-unknown-linux-musl
x86_64-pc-windows-msvc
x86_64-apple-darwin
aarch64-apple-darwin'
TIMEOUT_S=900

tmpdir=$(mktemp -d "${TMPDIR:-/tmp}/gk-cross-target.XXXXXX" 2>/dev/null) || {
  echo "UNKNOWN: cannot create a temporary directory"
  exit 3
}
trap 'rm -rf "$tmpdir"' 0

home=${HOME:-}
if [ -z "$home" ]; then
  home=$(getent passwd "$(id -u)" 2>/dev/null | cut -d: -f6)
fi

tool() {
  found=$(command -v "$1" 2>/dev/null) && [ -n "$found" ] && { printf '%s' "$found"; return; }
  if [ -n "$home" ] && [ -f "$home/.cargo/bin/$1" ]; then
    printf '%s' "$home/.cargo/bin/$1"
    return
  fi
  return 1
}

cargo=$(tool cargo) || cargo=
rustup=$(tool rustup) || rustup=
if [ -z "$cargo" ] || [ -z "$rustup" ]; then
  echo "UNKNOWN: cargo or rustup not on PATH or in ~/.cargo/bin"
  exit 3
fi

# installed_targets: one target per line, stripped, non-empty.
if command -v timeout >/dev/null 2>&1; then
  timeout 60 "$rustup" target list --installed >"$tmpdir/have.raw" 2>/dev/null
else
  "$rustup" target list --installed >"$tmpdir/have.raw" 2>/dev/null
fi
if [ $? -ne 0 ]; then
  echo "UNKNOWN: rustup target list unreadable"
  exit 3
fi
strip_ws_line() {
  printf '%s' "$1" | awk '{ sub(/^[ \t\r\n\f\v]+/, ""); sub(/[ \t\r\n\f\v]+$/, ""); printf "%s", $0 }'
}
: > "$tmpdir/have"
while IFS= read -r line || [ -n "$line" ]; do
  line=$(strip_ws_line "$line")
  [ -n "$line" ] && printf '%s\n' "$line" >> "$tmpdir/have"
done < "$tmpdir/have.raw"

# built_crates: union over the delivery targets' graphs.
: > "$tmpdir/built"
graph_failed=0
while IFS= read -r target; do
  [ -n "$target" ] || continue
  if command -v timeout >/dev/null 2>&1; then
    (cd "$ROOT" && timeout 120 "$cargo" tree --workspace --target "$target" -e normal,build \
      --prefix none --format '{p}') >"$tmpdir/graph.raw" 2>"$tmpdir/graph.err"
  else
    (cd "$ROOT" && "$cargo" tree --workspace --target "$target" -e normal,build \
      --prefix none --format '{p}') >"$tmpdir/graph.raw" 2>"$tmpdir/graph.err"
  fi
  if [ $? -ne 0 ]; then
    graph_failed=1
    break
  fi
  awk 'NF { print $1 }' "$tmpdir/graph.raw" >> "$tmpdir/built"
done <<EOF
$TARGETS
EOF
if [ "$graph_failed" -eq 1 ]; then
  echo "UNKNOWN: cargo tree over the build graph failed"
  exit 3
fi
LC_ALL=C sort -u "$tmpdir/built" > "$tmpdir/built.sorted"
if [ ! -s "$tmpdir/built.sorted" ]; then
  echo "UNKNOWN: cargo tree over the build graph failed"
  exit 3
fi

# c_backed: names from stdin, filtered and sorted uniquely.
c_backed() {
  awk '
    BEGIN {
      pure["windows-sys"] = 1
      pure["linux-raw-sys"] = 1
      exc["mp3lame-sys"] = 1
      exc["cc"] = 1
      backed["cc"] = 1
      backed["cmake"] = 1
      backed["pkg-config"] = 1
    }
    {
      n = $0
      sub(/^[ \t\r\n\f\v]+/, "", n)
      sub(/[ \t\r\n\f\v]+$/, "", n)
      if (n == "") next
      hit = 0
      if (length(n) >= 4 && substr(n, length(n) - 3) == "-sys" && !(n in pure)) hit = 1
      if (n in backed) hit = 1
      if (hit && !(n in exc)) print n
    }' | LC_ALL=C sort -u
}

c_backed < "$tmpdir/built.sorted" > "$tmpdir/c_bad"
has_c_bad=0
[ -s "$tmpdir/c_bad" ] && has_c_bad=1

# lock_crates: all name = "..." entries in Cargo.lock.
if [ ! -r "$ROOT/Cargo.lock" ]; then
  echo "UNKNOWN: Cargo.lock unreadable"
  exit 3
fi
sed -n 's/^name = "\([^"]*\)"/\1/p' "$ROOT/Cargo.lock" > "$tmpdir/lock.raw" || {
  echo "UNKNOWN: Cargo.lock unreadable"
  exit 3
}
# unbuilt = c_backed(set(lock) - built)
if [ -s "$tmpdir/built.sorted" ]; then
  LC_ALL=C sort -u "$tmpdir/lock.raw" | grep -vxF -f "$tmpdir/built.sorted" > "$tmpdir/lock_only" || true
else
  LC_ALL=C sort -u "$tmpdir/lock.raw" > "$tmpdir/lock_only"
fi
c_backed < "$tmpdir/lock_only" > "$tmpdir/unbuilt"
if [ -s "$tmpdir/unbuilt" ]; then
  note=$(paste -sd, - < "$tmpdir/unbuilt" | sed 's/,/, /g')
  echo "note: C-backed names in Cargo.lock but not in any target build graph: $note"
fi

if [ -z "${CARGO_TARGET_DIR:-}" ]; then
  CARGO_TARGET_DIR=/mnt/mishe-scratch/grainneukeln/target
  export CARGO_TARGET_DIR
fi

: > "$tmpdir/failed"
: > "$tmpdir/missing"
: > "$tmpdir/host_gap"

# Print the last six lines of output.strip() (Python str.strip + splitlines).
print_tail() {
  awk '
    { buf = (NR == 1 ? $0 : buf "\n" $0) }
    END {
      gsub(/^[ \t\r\n\f\v]+/, "", buf)
      gsub(/[ \t\r\n\f\v]+$/, "", buf)
      if (buf == "") exit
      n = split(buf, lines, "\n")
      from = n - 5
      if (from < 1) from = 1
      for (i = from; i <= n; i++) print "    " lines[i]
    }' "$1"
}

while IFS= read -r t; do
  [ -n "$t" ] || continue
  if ! grep -Fxq "$t" "$tmpdir/have"; then
    printf '%s\n' "$t" >> "$tmpdir/missing"
    echo "UNKNOWN target $t: std not installed (rustup target add $t)"
    continue
  fi
  if command -v timeout >/dev/null 2>&1; then
    (cd "$ROOT" && timeout "$TIMEOUT_S" "$cargo" check -q -j2 --workspace --target "$t") \
      >"$tmpdir/check.out" 2>"$tmpdir/check.err"
    rc=$?
  else
    (cd "$ROOT" && "$cargo" check -q -j2 --workspace --target "$t") \
      >"$tmpdir/check.out" 2>"$tmpdir/check.err"
    rc=$?
  fi
  if [ "$rc" -eq 124 ] && command -v timeout >/dev/null 2>&1; then
    printf '%s\n' "$t" >> "$tmpdir/missing"
    echo "UNKNOWN target $t: cargo check timed out after ${TIMEOUT_S}s"
    continue
  fi
  if [ "$rc" -eq 0 ]; then
    echo "ok target $t: cargo check --workspace (type-check, no link)"
    continue
  fi
  cat "$tmpdir/check.err" "$tmpdir/check.out" > "$tmpdir/check.all"
  if grep -q -e 'failed to find tool' -e 'error occurred in cc-rs' "$tmpdir/check.all"; then
    printf '%s\n' "$t" >> "$tmpdir/host_gap"
    echo "UNKNOWN target $t: host C cross toolchain missing (CI cross-check is the authority)"
    print_tail "$tmpdir/check.all"
    continue
  fi
  printf '%s\n' "$t" >> "$tmpdir/failed"
  echo "FAIL target $t: exit $rc"
  print_tail "$tmpdir/check.all"
done <<EOF
$TARGETS
EOF

py_list_of_file() {
  if [ ! -s "$1" ]; then
    printf 'none'
    return
  fi
  first=1
  printf '['
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    if [ "$first" -eq 1 ]; then first=0; else printf ', '; fi
    printf "'%s'" "$line"
  done < "$1"
  printf ']'
}

if [ -s "$tmpdir/c_bad" ]; then
  echo "RED C-backed crates in the build graph: $(paste -sd, - < "$tmpdir/c_bad" | sed 's/,/, /g')"
else
  echo "ok no C-backed crate beyond the owner LAME exception (mp3lame-sys, cc); no other *-sys except windows-sys, linux-raw-sys; no cmake/pkg-config"
fi

if [ -s "$tmpdir/failed" ] || [ "$has_c_bad" -eq 1 ]; then
  failed_list=$(py_list_of_file "$tmpdir/failed")
  c_list=$(py_list_of_file "$tmpdir/c_bad")
  echo "RED: failed targets $failed_list; C dependencies $c_list"
  exit 2
fi
if [ -s "$tmpdir/missing" ] || [ -s "$tmpdir/host_gap" ]; then
  cat "$tmpdir/missing" "$tmpdir/host_gap" > "$tmpdir/unchecked"
  count=$(wc -l < "$tmpdir/unchecked" | tr -d ' ')
  names=$(paste -sd, - < "$tmpdir/unchecked" | sed 's/,/, /g')
  echo "UNKNOWN: $count of 5 targets not checked here: $names"
  exit 3
fi
echo "GREEN: all 5 targets type-check with no C dependency"
exit 0
