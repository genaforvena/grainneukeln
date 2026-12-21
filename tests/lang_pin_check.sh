#!/bin/sh
# Script-path pin: sha256 of the WAV each fixed gk script renders.
#
# The amc pin covers the amc path. This covers the script path
# (`gk -e 'SCRIPT' SOURCE OUT.wav`) of the L2 refactor: the same source and seed,
# recipes that every script operator reaches. The golden
# (tests/reference/lang_pin_golden.json) was recorded at the build of bee8b62,
# before the L2 edit-list refactor. Tolerances: none. A differing recipe is a
# behaviour change; do not edit the golden to pass.
#
# One re-pin (oracle 2026-12-13, after bisecting the RED): `rw_snap_sw_analogue`
# moved at f393bfa (gk-stretch: subtract the two float32 angles before
# phi_advance, matching librosa's np.angle of complex64). The amc pin's
# `rw_snap_sw` moved at the same commit and was re-pinned in 8a39dcd only after
# measuring against the Python reference: max 2 LSB, 0 samples over 4, same
# frames and RMS ratio (before: 249 LSB). This golden now holds the HEAD bytes
# for that one recipe; the other ten still equal the bee8b62 recording.
#
# One re-pin (oracle, 2026-12-16): fa646a7 (vocoder phase wrap) moved
# `rw_snap_sw_analogue` again (cur-vs-pre max 1 LSB family; vs Python 67af1f9
# max 2, 0 over 4, exact frames/RMS). See TOLERANCES.md "l2-pin / lang pin
# re-pin after fa646a7 phase wrap". The other ten recipes still equal the
# bee8b62 recording.
#
# One re-pin (oracle, 2026-12-17): 6671272 (mirror drops reflections at/past the
# source end) moved `mirror` from 40 to 39 grains on the 8 s fixture (the
# partial last cycle's hit at 7852 ms reflected to 8381 ms past the source;
# frames 198119 -> 184800). Verified against the documented placement rule and
# the pre-change binary (old hash = golden, all 39 other grains byte-identical
# with the same source times). See TOLERANCES.md "lang pin re-pin after 6671272
# mirror past-end drop". The other ten recipes are unchanged.
#
# No script analogue exists for the amc pin's band recipes (`c` bands) or
# `m lib sim|con lk`: the language has no band operator and lib is not in v1
# (docs/language.md).
#
# Usage:
#   sh tests/lang_pin_check.sh --gk PATH            # compare; exit 0 all equal, 2 any differ, 1 error
#   sh tests/lang_pin_check.sh --gk PATH --record   # rewrite the golden (only from the pinned gk)
set -u

HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO=$(dirname -- "$HERE")
SOURCE="$REPO/tests/reference/hallucination/real_rhythm_100bpm.wav"
GOLDEN="$REPO/tests/reference/lang_pin_golden.json"

# name|script. Every row is a placement or transform the language has; each
# starts with `seed 7` so the take is fixed, as the amc pin passes --seed 7.
RECIPES='rw_default|seed 7 | slice *1 | grid 2 | pick random
rw_l_w_s_ss|seed 7 | slice 150 | grid 4 | pick random | speed 1.0 | stretch 0.8
rw_l_w_ss_long|seed 7 | slice 600 | grid 9 | pick random | speed 2.4
q_pat_tresillo|seed 7 | grid 1 | pat tresillo
q_ek_en|seed 7 | grid 1 | euclid 3 8
poly_pr_4_3|seed 7 | grid 1 | poly 4 against 3
lib_rv_analogue|seed 7 | grid 1 | pick random | backwards 0.5
rw_snap_sw_analogue|seed 7 | grid 1 | euclid 7 16 | snap
mirror|seed 7 | grid 1 | euclid 3 8 | mirror
mute|seed 7 | grid 4 | pat tresillo | mute 1
mix_nested|seed 7 | mix "grid 2 | euclid 3 8 | backwards 0.5"'

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    openssl dgst -sha256 "$1" | awk '{print $NF}'
  fi
}

GK="$REPO/target/release/gk"
RECORD=0
while [ $# -gt 0 ]; do
  case $1 in
    --gk)
      [ $# -ge 2 ] || { echo "UNKNOWN: --gk needs a path" >&2; exit 1; }
      GK=$2
      shift 2
      ;;
    --gk=*) GK=${1#--gk=}; shift ;;
    --record) RECORD=1; shift ;;
    -h|--help)
      echo "usage: sh tests/lang_pin_check.sh --gk PATH [--record]"
      exit 0
      ;;
    *)
      echo "UNKNOWN: unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

if [ ! -f "$GK" ] || [ ! -x "$GK" ]; then
  printf 'UNKNOWN: gk binary not found at %s\n' "$GK"
  exit 1
fi
if [ ! -f "$SOURCE" ]; then
  printf 'UNKNOWN: source missing %s\n' "$SOURCE"
  exit 1
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/langpin.XXXXXX") || exit 1
trap 'rm -rf "$WORK"' 0 1 2 15
OUT="$WORK/x.wav"

render() { # name script -> sets HASH
  _name=$1; _script=$2
  rm -f "$OUT"
  "$GK" -e "$_script" "$SOURCE" "$OUT" </dev/null >"$WORK/stdout" 2>"$WORK/stderr"
  _rc=$?
  if [ "$_rc" -ne 0 ]; then
    _msg=$(tail -c 400 "$WORK/stderr" | tr -d '\000')
    printf 'UNKNOWN: %s: gk exit %s: %s\n' "$_script" "$_rc" "$_msg"
    return 1
  fi
  if [ ! -f "$OUT" ]; then
    printf 'UNKNOWN: %s: gk wrote no output %s\n' "$_script" "$OUT"
    return 1
  fi
  HASH=$(sha256_file "$OUT")
}

HASHES=""
NAMES=""
OLDIFS=$IFS
IFS='
'
for row in $RECIPES; do
  name=${row%%|*}
  script=${row#*|}
  if ! render "$name" "$script"; then
    exit 1
  fi
  HASHES="$HASHES$name|$HASH
"
  NAMES="$NAMES$name
"
done
IFS=$OLDIFS

if [ "$RECORD" -eq 1 ]; then
  tmp="$GOLDEN.tmp.$$"
  {
    printf '{\n'
    printf '  "source": "tests/reference/hallucination/real_rhythm_100bpm.wav",\n'
    printf '  "recorded_from": "bee8b62",\n'
    printf '  "recipes": [\n'
    first=1
    IFS='
'
    for row in $RECIPES; do
      name=${row%%|*}
      script=${row#*|}
      hash=$(printf '%s\n' "$HASHES" | awk -F'|' -v n="$name" '$1 == n { print $2; exit }')
      [ "$first" -eq 1 ] || printf '    },\n'
      first=0
      printf '    {\n'
      js=$(printf '%s' "$script" | awk '{ gsub(/\\/, "\\\\"); gsub(/"/, "\\\""); printf "%s", $0 }')
      printf '      "name": "%s",\n' "$name"
      printf '      "script": "%s",\n' "$js"
      printf '      "sha256": "%s"\n' "$hash"
    done
    IFS=$OLDIFS
    printf '    }\n'
    printf '  ]\n'
    printf '}\n'
  } >"$tmp" || { rm -f "$tmp"; echo "UNKNOWN: cannot write $GOLDEN"; exit 1; }
  mv "$tmp" "$GOLDEN"
  n=$(printf '%s\n' "$NAMES" | awk 'NF { c++ } END { print c + 0 }')
  printf 'recorded %s recipes to %s\n' "$n" "$GOLDEN"
  exit 0
fi

if [ ! -f "$GOLDEN" ]; then
  printf 'UNKNOWN: golden missing %s\n' "$GOLDEN"
  exit 1
fi

GOLD=$(awk -F'"' '
  /"name":/ { name = $4 }
  /"sha256":/ { print name "|" $4 }
' "$GOLDEN")
total=0
diff=""
SEP=""
IFS='
'
for row in $RECIPES; do
  name=${row%%|*}
  script=${row#*|}
  total=$((total + 1))
  got=$(printf '%s\n' "$HASHES" | awk -F'|' -v n="$name" '$1 == n { print $2; exit }')
  want=$(printf '%s\n' "$GOLD" | awk -F'|' -v n="$name" '$1 == n { print $2; exit }')
  if [ "$got" = "$want" ] && [ -n "$want" ]; then
    mark=SAME
  else
    mark=DIFF
    diff="$diff$SEP$name"
    SEP=", "
  fi
  [ -n "$want" ] || want=missing
  printf '%s %s: %s vs %s  [%s]\n' "$mark" "$name" \
    "$(printf '%s' "$got" | cut -c1-16)" "$(printf '%s' "$want" | cut -c1-16)" "$script"
done
IFS=$OLDIFS
if [ -n "$diff" ]; then
  ndiff=$(printf '%s\n' "$diff" | awk -F', ' '{ print NF }')
  printf 'RED: %s of %s recipes changed: %s\n' "$ndiff" "$total" "$diff"
  exit 2
fi
printf 'GREEN: %s of %s recipes identical to the golden\n' "$total" "$total"
exit 0
