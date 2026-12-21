#!/bin/sh
# Release smoke check (oracle). Run on each built gk before a release is accepted.
#
# Checks, one verdict line each:
#   --help                        exit 0 and the usage text names -e
#   render `seed 7 | slice *1 | grid 2 | pick random`
#                                 exact WAV sha256 vs the lang_mode_pins golden pin
#
# The script pin is the platform-independent row from docs/language.md's mode table
# (`crates/gk-cli/tests/lang_mode_pins.rs`, `tests/reference/lang_pin_golden.json`): no phase
# vocoder, so exact bytes on every target. A missing pin or a failed render is RED, never GREEN.
#
# Usage (from the repository root):
#
#     sh tests/reference/release_smoke.sh <path/to/gk> [work_dir]
#
# Exit: 0 every check GREEN, 2 any check RED, 3 any check UNKNOWN (and none RED).
set -u

HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
SOURCE="$HERE/seam2_click_120bpm_22050.wav"
SCRIPT='seed 7 | slice *1 | grid 2 | pick random'
WANT_SHA256="b88b2a522059c2f15266bac9fdbb2478b3a99896821b58b7a00acd52caad754e"

GREEN=GREEN
RED=RED
UNKNOWN=UNKNOWN

report() { # name verdict detail
  printf '%s %s: %s\n' "$2" "$1" "$3"
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    openssl dgst -sha256 "$1" | awk '{print $NF}'
  fi
}

# Run "$@" with stdout+stderr to files and a timeout (portable, no coreutils timeout).
# Returns the command's exit code, or 124 when the watchdog killed it.
run_limited() { # outfile errfile seconds command...
  rl_out=$1; rl_err=$2; rl_secs=$3; shift 3
  rm -f "$rl_out.killed"
  "$@" >"$rl_out" 2>"$rl_err" &
  rl_pid=$!
  (
    sleep "$rl_secs"
    : >"$rl_out.killed"
    kill -TERM "$rl_pid" 2>/dev/null
    sleep 1
    kill -KILL "$rl_pid" 2>/dev/null
  ) >/dev/null 2>&1 &
  rl_watch=$!
  wait "$rl_pid"
  rl_status=$?
  kill "$rl_watch" 2>/dev/null
  wait "$rl_watch" 2>/dev/null
  if [ -f "$rl_out.killed" ]; then
    return 124
  fi
  return "$rl_status"
}

first_bytes() { # file bytes
  LC_ALL=C dd if="$1" bs=1 count="$2" 2>/dev/null
}

abs_path() { # path
  case $1 in
    /*) printf '%s' "$1" ;;
    *) printf '%s/%s' "$(pwd)" "$1" ;;
  esac
}

check_render() { # binary work -> prints verdict, echoes verdict on stdout last line? no: sets VERDICT
  _binary=$1; _work=$2
  _name='render `seed 7 | slice *1 | grid 2 | pick random`'
  if [ ! -f "$SOURCE" ]; then
    report "$_name" "$RED" "fixture missing: $SOURCE"
    VERDICT=$RED
    return
  fi
  _out="$_work/o.wav"
  rm -f "$_out" "$_work/o.err"
  run_limited "$_work/r.out" "$_work/r.err" 600 \
    "$_binary" -e "$SCRIPT" "$SOURCE" "$_out"
  _rc=$?
  if [ "$_rc" -eq 124 ]; then
    report "$_name" "$RED" "render failed: timed out after 600 seconds"
    VERDICT=$RED
    return
  fi
  if [ "$_rc" -ge 126 ] && [ "$_rc" -le 127 ]; then
    report "$_name" "$RED" "render failed: cannot execute $_binary"
    VERDICT=$RED
    return
  fi
  if [ "$_rc" -ne 0 ]; then
    _msg=$(sed 's/^[[:space:]]*//' "$_work/r.err" | cut -c1-300)
    report "$_name" "$RED" "exit $_rc: $_msg"
    VERDICT=$RED
    return
  fi
  if [ ! -f "$_out" ]; then
    report "$_name" "$RED" "no output: [Errno 2] No such file or directory: '$_out'"
    VERDICT=$RED
    return
  fi
  _got=$(sha256_file "$_out")
  if [ "$_got" = "$WANT_SHA256" ]; then
    report "$_name" "$GREEN" "sha256 $_got equals the golden pin"
    VERDICT=$GREEN
  else
    report "$_name" "$RED" "sha256 $_got != golden $WANT_SHA256"
    VERDICT=$RED
  fi
}

check_help() { # binary work
  _binary=$1; _work=$2
  _name="--help"
  run_limited "$_work/h.out" "$_work/h.err" 30 "$_binary" --help
  _rc=$?
  if [ "$_rc" -eq 124 ]; then
    report "$_name" "$RED" "did not run: timed out after 30 seconds"
    VERDICT=$RED
    return
  fi
  if [ "$_rc" -ge 126 ] && [ "$_rc" -le 127 ]; then
    report "$_name" "$RED" "did not run: cannot execute $_binary"
    VERDICT=$RED
    return
  fi
  if [ "$_rc" -ne 0 ]; then
    report "$_name" "$RED" "exit $_rc"
    VERDICT=$RED
    return
  fi
  cat "$_work/h.out" "$_work/h.err" >"$_work/h.all"
  if ! grep -q -- "-e" "$_work/h.all"; then
    report "$_name" "$RED" "exit 0 but usage does not name -e"
    VERDICT=$RED
    return
  fi
  _bytes=$(wc -c <"$_work/h.all" | tr -d ' ')
  report "$_name" "$GREEN" "exit 0, usage names -e ($_bytes bytes)"
  VERDICT=$GREEN
}

main() {
  if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    echo "usage: release_smoke.sh <gk> [work_dir]"
    return 3
  fi
  _binary=$(abs_path "$1")
  if [ ! -x "$_binary" ]; then
    printf 'RED binary: %s is not executable\n' "$_binary"
    return 2
  fi
  if [ "$#" -eq 2 ]; then
    _work=$(abs_path "$2")
    mkdir -p "$_work" || return 3
  else
    _work=$(mktemp -d "${TMPDIR:-/tmp}/release_smoke_XXXXXX") || return 3
  fi

  # Precheck: can this host execute the binary at all? Never turns an exec failure into GREEN.
  run_limited "$_work/pre.out" "$_work/pre.err" 30 "$_binary" --help
  _rc=$?
  if [ "$_rc" -eq 126 ] || [ "$_rc" -eq 127 ]; then
    printf 'UNKNOWN binary: this host cannot execute it, nothing was run: cannot execute %s\n' "$_binary"
    return 3
  fi

  check_render "$_binary" "$_work"
  _v_render=$VERDICT
  check_help "$_binary" "$_work"
  _v_help=$VERDICT

  if [ "$_v_render" = "$RED" ] || [ "$_v_help" = "$RED" ]; then
    return 2
  fi
  if [ "$_v_render" = "$UNKNOWN" ] || [ "$_v_help" = "$UNKNOWN" ]; then
    return 3
  fi
  return 0
}

main "$@"
exit $?
