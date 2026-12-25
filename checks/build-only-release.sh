#!/bin/sh
# Build-only release checklist for the Rust CLI (owner request #668).
#
# Runs the release binary in an EMPTY environment (no PATH, so no ffmpeg, no
# shell tools) on short generated inputs: white noise, silence, and MP3 in and
# out (the MP3 is the one the noise render wrote). Each run must exit 0 and
# write a non-empty output. Silence must not crash the grid and must render.
#
# Targets: the Windows import and macOS floor checks cannot run on this host
# (no cross toolchain). They are printed as UNKNOWN, never green; the cross-target
# duty (checks/cross-target.sh) is the authority for them. So this checklist can
# never report GREEN on this host while those targets remain unchecked.
#
# Exit codes: 2 RED (a local run failed, or the checkout's release build
# failed), 3 UNKNOWN (cargo/binary missing, or a local check could not run, or
# a target is unchecked). Exit 0 is reserved for a run where every local check
# passed AND every target was checked; that does not happen on this host today.
#
# Generated files go to SCRATCH (outside the repo). Binary: GK_CLI env var,
# else the script builds the current checkout's release `gk` with cargo
# (`--release -p gk-cli --bin gk --locked`, jobs=2, shared target dir) and
# copies it to SCRATCH/gk so the checklist always exercises HEAD, not a stale
# scratch binary.
set -u

REPO=$(cd "$(dirname "$0")/.." && pwd -P) || {
  echo "UNKNOWN release-checklist: cannot resolve the repository root"
  exit 3
}
SCRATCH=/mnt/mishe-scratch/grainneukeln/release-checklist
TARGET_DIR=${CARGO_TARGET_DIR-/mnt/mishe-scratch/grainneukeln/target}
BUILD_TIMEOUT=600
RATE=44100
RUN_TIMEOUT=240
RENDER_SCRIPT='slice 250 env 12 | seed 1 | grid 1 | pat gnawa | snap | speed 0.95'

tmpdir=$(mktemp -d "${TMPDIR:-/tmp}/gk-release-checklist.XXXXXX" 2>/dev/null) || {
  echo "UNKNOWN release-checklist: cannot create a temporary directory"
  exit 3
}
trap 'rm -rf "$tmpdir"' 0

# Exact Python random.Random(1143) noise + stereo tone + silence WAV generator.
cat > "$tmpdir/wav.awk" <<'AWK'
function mul32(a,b, a0,a1,b0,b1,p0,p1) {
  a0 = and(a, 65535); a1 = rshift(a, 16)
  b0 = and(b, 65535); b1 = rshift(b, 16)
  p0 = a0 * b0
  p1 = a0 * b1 + a1 * b0 + int(p0 / 65536)
  return and(p0, 65535) + and(p1, 65535) * 65536
}
function mt_init(seed,   i,j,k) {
  mt[0] = 19650218
  for (i = 1; i < 624; i++)
    mt[i] = (mul32(1812433253, xor(mt[i-1], rshift(mt[i-1], 30))) + i) % 4294967296
  key[0] = seed; keylen = 1
  i = 1; j = 0
  for (k = 624; k > 0; k--) {
    mt[i] = (xor(mt[i], mul32(1664525, xor(mt[i-1], rshift(mt[i-1], 30)))) + key[j] + j) % 4294967296
    i++; j++
    if (i >= 624) { mt[0] = mt[623]; i = 1 }
    if (j >= keylen) j = 0
  }
  for (k = 623; k > 0; k--) {
    mt[i] = (xor(mt[i], mul32(1566083941, xor(mt[i-1], rshift(mt[i-1], 30)))) - i + 4294967296) % 4294967296
    i++
    if (i >= 624) { mt[0] = mt[623]; i = 1 }
  }
  mt[0] = 2147483648
  idx = 624
}
function gen_u32(  kk,y) {
  if (idx >= 624) {
    for (kk = 0; kk < 624; kk++) {
      y = or(and(mt[kk], 2147483648), and(mt[(kk+1) % 624], 2147483647))
      mt[kk] = xor(mt[(kk+397) % 624], rshift(y, 1))
      if (y % 2 == 1) mt[kk] = xor(mt[kk], 2567483615)
    }
    idx = 0
  }
  y = mt[idx++]
  y = xor(y, rshift(y, 11))
  y = xor(y, and(lshift(y, 7), 2636928640))
  y = xor(y, and(lshift(y, 15), 4022730752))
  y = xor(y, rshift(y, 18))
  return y
}
function pyrand(  a,b) {
  a = rshift(gen_u32(), 5)
  b = rshift(gen_u32(), 6)
  return (a * 67108864.0 + b) * (1.0 / 9007199254740992.0)
}
function w32(v) { printf "%c%c%c%c", and(v,255), and(rshift(v,8),255), and(rshift(v,16),255), and(rshift(v,24),255) }
function w16(v) { printf "%c%c", and(v,255), and(rshift(v,8),255) }
function header(data_bytes, ch) {
  printf "RIFF"; w32(36 + data_bytes)
  printf "WAVEfmt "; w32(16); w16(1); w16(ch)
  w32(44100); w32(44100 * ch * 2); w16(ch * 2); w16(16)
  printf "data"; w32(data_bytes)
}
function sample(s,  v, vv) {
  if (s < -1.0) s = -1.0; else if (s > 1.0) s = 1.0
  v = int(s * 32767)
  vv = v < 0 ? v + 65536 : v
  printf "%c%c", vv % 256, int(vv / 256)
}
BEGIN {
  rate = 44100; n = rate * 3; PI = 3.141592653589793
  if (kind == "noise") {
    mt_init(1143)
    header(n * 2, 1)
    for (i = 0; i < n; i++) sample(pyrand() - 0.5)
  } else if (kind == "silence") {
    header(n * 2, 2)
    for (i = 0; i < n; i++) printf "%c%c", 0, 0
  } else {
    header(n * 4, 2)
    for (i = 0; i < n; i++) {
      s = 0.4 * sin(2 * PI * 110 * i / rate)
      sample(s); sample(s)
    }
  }
}
AWK

make_inputs() {
  LC_ALL=C awk -v kind=noise -f "$tmpdir/wav.awk" > "$tmpdir/noise.wav" &&
  LC_ALL=C awk -v kind=silence -f "$tmpdir/wav.awk" > "$tmpdir/silence.wav" &&
  LC_ALL=C awk -v kind=tone -f "$tmpdir/wav.awk" > "$tmpdir/tone_stereo.wav" &&
  mv "$tmpdir/noise.wav" "$tmpdir/silence.wav" "$tmpdir/tone_stereo.wav" "$SCRATCH/"
}

# Run the CLI in an empty environment on one input. Sets run_rc ("timeout" or exit)
# and leaves the stderr tail (last 300 bytes) in $tmpdir/stderr.tail.
run_cli() {
  cli=$1; out_dir=$2; shift 2
  rm -rf "$out_dir"
  mkdir -p "$out_dir"
  : > "$tmpdir/stderr.tail"
  if command -v timeout >/dev/null 2>&1; then
    timeout "$RUN_TIMEOUT" env -i "$cli" "$@" >/dev/null 2>"$tmpdir/stderr.full"
    rc=$?
  else
    env -i "$cli" "$@" >/dev/null 2>"$tmpdir/stderr.full"
    rc=$?
  fi
  if [ "$rc" -eq 124 ] && command -v timeout >/dev/null 2>&1; then
    run_rc=timeout
    return
  fi
  run_rc=$rc
  tail -c 300 "$tmpdir/stderr.full" > "$tmpdir/stderr.tail"
}

# Python repr of the bytes in a file, for `stderr tail: ...` lines.
file_pyrepr() {
  od -An -v -tu1 "$1" | awk '
    { for (i = 1; i <= NF; i++) b[++n] = $i }
    END {
      hs = 0; hd = 0
      for (i = 1; i <= n; i++) {
        if (b[i] == 39) hs = 1
        if (b[i] == 34) hd = 1
      }
      q = (hs && !hd) ? 34 : 39
      printf "%c", q
      for (i = 1; i <= n; i++) {
        c = b[i]
        if (c == 92) printf "\\\\"
        else if (c == q) printf "\\%c", q
        else if (c == 10) printf "\\n"
        else if (c == 13) printf "\\r"
        else if (c == 9) printf "\\t"
        else if (c < 32 || c >= 127) printf "\\x%02x", c
        else printf "%c", c
      }
      printf "%c", q
    }'
}

outputs_list() { # dir, ext -> writes matching file paths to $tmpdir/outputs, sets out_count
  find "$1" -type f -iname "*$2" 2>/dev/null | sort > "$tmpdir/outputs"
  out_count=$(wc -l < "$tmpdir/outputs" | tr -d ' ')
}

check() { # name rc err_file out_dir ext
  name=$1; rc=$2; err_file=$3; out_dir=$4; ext=$5
  outputs_list "$out_dir" "$ext"
  size=0
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    s=$(wc -c < "$f" 2>/dev/null | tr -d ' ') || s=0
    if [ "$s" -gt "$size" ]; then size=$s; fi
  done < "$tmpdir/outputs"
  ok=0
  if [ "$rc" = "0" ] && [ "$size" -gt 0 ]; then ok=1; fi
  if [ "$ok" -eq 1 ]; then verdict=PASS; else verdict=FAIL; fi
  printf '%s %s: exit=%s %s files=%s bytes=%s\n' "$verdict" "$name" "$rc" "$ext" "$out_count" "$size"
  if [ "$ok" -eq 0 ] && [ -s "$err_file" ]; then
    printf '  stderr tail: %s\n' "$(file_pyrepr "$err_file")"
  fi
  if [ "$ok" -eq 0 ]; then CHECK_FAILED=1; fi
}

# build_cli: sets BUILD_CLI, BUILD_MSG_FILE, BUILD_RED.
build_cli() {
  BUILD_CLI=
  BUILD_RED=0
  BUILD_MSG_FILE="$tmpdir/build.msg"
  PATH="${HOME:-/}/.cargo/bin:$PATH"
  if [ -z "${CARGO_TARGET_DIR+x}" ]; then
    CARGO_TARGET_DIR=$TARGET_DIR
  fi
  if [ -z "${CARGO_BUILD_JOBS+x}" ]; then
    CARGO_BUILD_JOBS=2
  fi
  export PATH CARGO_TARGET_DIR CARGO_BUILD_JOBS
  if ! command -v cargo >/dev/null 2>&1; then
    printf 'cargo not found (set GK_CLI to test an existing binary)' > "$BUILD_MSG_FILE"
    return
  fi
  if command -v timeout >/dev/null 2>&1; then
    (cd "$REPO" && timeout "$BUILD_TIMEOUT" cargo build --release -p gk-cli --bin gk --locked) \
      >"$tmpdir/build.out" 2>"$tmpdir/build.err"
    rc=$?
  else
    (cd "$REPO" && cargo build --release -p gk-cli --bin gk --locked) \
      >"$tmpdir/build.out" 2>"$tmpdir/build.err"
    rc=$?
  fi
  if [ "$rc" -eq 124 ] && command -v timeout >/dev/null 2>&1; then
    printf 'cargo build timed out after %ss' "$BUILD_TIMEOUT" > "$BUILD_MSG_FILE"
    return
  fi
  if [ "$rc" -ne 0 ]; then
    BUILD_RED=1
    { printf 'cargo build failed (exit %s): ' "$rc"; tail -c 600 "$tmpdir/build.err"; } > "$BUILD_MSG_FILE"
    return
  fi
  built="$CARGO_TARGET_DIR/release/gk"
  if [ ! -f "$built" ]; then
    BUILD_RED=1
    printf 'cargo build succeeded but no binary at %s' "$built" > "$BUILD_MSG_FILE"
    return
  fi
  mkdir -p "$SCRATCH" 2>/dev/null || true
  copy="$SCRATCH/gk"
  cp -p "$built" "$copy"
  # No commit sha here: the producer deduplicates UNKNOWN causes across runs, and a
  # moving sha made every commit look like a new cause and woke both subscribers
  # even when the local PASS results were identical. The build above is always
  # from the checkout's HEAD.
  printf 'built %s from HEAD\n' "$copy"
  BUILD_CLI=$copy
}

cli=${GK_CLI:-}
if [ -z "$cli" ]; then
  build_cli
  if [ -z "$BUILD_CLI" ]; then
    if [ "$BUILD_RED" -eq 1 ]; then tag=RED; else tag=UNKNOWN; fi
    printf '%s release-checklist: ' "$tag"
    cat "$BUILD_MSG_FILE"
    printf '\n'
    if [ "$BUILD_RED" -eq 1 ]; then exit 2; else exit 3; fi
  fi
  cli=$BUILD_CLI
fi
if [ ! -f "$cli" ] || [ ! -x "$cli" ]; then
  printf 'UNKNOWN release-checklist: no CLI binary at %s (set GK_CLI)\n' "$cli"
  exit 3
fi

mkdir -p "$SCRATCH" 2>/dev/null || true
make_inputs
CHECK_FAILED=0
unknown=0

# Noise, silence and stereo tone WAV in, WAV and MP3 out.
for src in noise.wav silence.wav tone_stereo.wav; do
  d="$SCRATCH/out_$(printf '%s' "$src" | tr '.' '_')"
  run_cli "$cli" "$d" -e "$RENDER_SCRIPT" "$SCRATCH/$src" "$d/out.wav"
  check "wav-in $src" "$run_rc" "$tmpdir/stderr.tail" "$d" ".wav"
  if [ "$run_rc" = "timeout" ]; then unknown=1; fi
done

noise_out="$SCRATCH/out_noise_wav"
outputs_list "$noise_out" ".mp3"
if [ "$out_count" -eq 0 ]; then
  echo "FAIL mp3-out: no MP3 next to the noise render"
  CHECK_FAILED=1
else
  mp3=$(head -n 1 "$tmpdir/outputs")
  echo "PASS mp3-out: $(basename "$mp3")"
  d="$SCRATCH/out_mp3_in"
  run_cli "$cli" "$d" -e "$RENDER_SCRIPT" "$mp3" "$d/out.wav"
  check "mp3-in" "$run_rc" "$tmpdir/stderr.tail" "$d" ".wav"
  if [ "$run_rc" = "timeout" ]; then unknown=1; fi
fi

echo "UNKNOWN windows import (x86_64-pc-windows-msvc): not checked on this host (cross-target duty is the authority)"
echo "UNKNOWN macOS floor (x86_64-apple-darwin, aarch64-apple-darwin): not checked on this host (cross-target duty is the authority)"
unknown=1

if [ "$CHECK_FAILED" -eq 1 ]; then
  echo "RED release-checklist: a local build-only run failed"
  exit 2
fi
if [ "$unknown" -eq 1 ]; then
  echo "UNKNOWN release-checklist: local runs pass; targets or a run are unchecked"
  exit 3
fi
echo "GREEN release-checklist"
exit 0
