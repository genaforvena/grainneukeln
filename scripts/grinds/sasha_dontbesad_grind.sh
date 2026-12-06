#!/usr/bin/env bash
# sasha_dontbesad_grind.sh — 25 diverse grinds of "Саша - Dont be sad_Master.wav" for the author.
# Params: mesh-grind-params.py sasha-dontbesad 25, c-band stripped (operator: no c) (all knobs spun, decorrelated salts, seeded).
# Slices: 25 windows spread evenly over the 282s master — the 26th diversity knob.
# Each render is verified (mesh-song-verify), trimmed if dead-gapped, sidecar carries its recipe.
set -uo pipefail
cd "$(dirname "$0")/../.."
PY=.venv/bin/python
SRC="$HOME/.mesh/tg-inbox/1842929-_____-_Dont_be_sad__Master.wav"
OUT=output/sasha-dontbesad
SLICES="$OUT/slices"
mkdir -p "$OUT" "$SLICES"
LOG="$OUT/grind.log"
DUR=372
SLEN=95
N=25

PARAMS=(
'q	m q pat khandachapu rot 11 l 232 ss 0.73 s 0.78 w 4 sw 66 d 59 seed 39281'
'lib	m lib lib con lk 10 l 370 ss 1.73 s 1.26 w 4 sw 33 rv 0.15 d 41 seed 79225'
'lib	m lib lib con lk 6 l 225 ss 1.32 s 0.8 w 2 sw 66 d 59 seed 143'
'q	m q pat jajinmori rot 10 l 325 ss 0.68 s 0.85 w 8 d 43 seed 60861'
'lib	m lib lib con lk 4 l 101 ss 1.04 s 1.1 w 4 rv 0.3 d 46 seed 2216'
'lib	m lib lib sim lk 8 l 342 ss 0.77 s 1.1 w 8 rv 0.15 d 44 seed 12670'
'lib	m lib lib sim lk 10 l 390 ss 1.32 s 0.8 w 4 sw 66 rv 0.15 d 53 seed 89279'
'lib	m lib lib sim lk 8 l 265 ss 0.61 s 1.12 w 4 sw 66 d 52 seed 30416'
'lib	m lib lib sim lk 4 l 416 ss 0.79 s 0.82 w 2 d 50 seed 4204'
'lib	m lib lib sim lk 4 l 498 ss 0.93 s 0.94 w 8 d 57 seed 72008'
'q	m q ek 7 en 12 l 412 ss 1.2 s 0.99 w 8 sw 66 d 51 seed 87025'
'lib	m lib lib sim lk 10 l 91 ss 1.02 s 1.25 w 4 sw 33 rv 0.15 d 52 seed 62795'
'lib	m lib lib sim lk 6 l 96 ss 0.89 s 0.84 w 4 d 56 seed 71040'
'q	m q pat jajinmori rot 10 l 483 ss 1.23 s 1.14 w 2 sw 50 d 56 seed 29570'
'lib	m lib lib sim lk 6 l 359 ss 1.31 s 0.87 w 2 sw 50 d 56 seed 53924'
'lib	m lib lib sim lk 10 l 358 ss 0.75 s 1.11 w 8 sw 33 rv 0.3 d 52 seed 49829'
'lib	m lib lib con lk 8 l 346 ss 1.38 s 1.07 w 8 d 44 seed 87638'
'lib	m lib lib sim lk 8 l 179 ss 1.62 s 0.92 w 2 rv 0.3 d 57 seed 49198'
'q	m q pat bell6 rot 8 l 432 ss 1.45 s 0.82 w 4 sw 33 d 41 seed 36327'
'q	m q pat rumba32 rot 1 l 408 ss 0.95 s 1.27 w 4 sw 66 d 54 seed 56560'
'lib	m lib lib con lk 4 l 291 ss 1.28 s 0.97 w 2 sw 66 rv 0.15 d 56 seed 23300'
'lib	m lib lib sim lk 6 l 221 ss 1.46 s 0.9 w 8 rv 0.3 d 56 seed 69544'
'poly	m poly pr 3;2 l 544 ss 1.26 s 1.28 w 8 rv 0.15 d 57 seed 35603'
'lib	m lib lib sim lk 6 l 242 ss 1.02 s 1.32 w 8 sw 33 d 57 seed 50027'
'lib	m lib lib con lk 6 l 153 ss 0.93 s 0.92 w 8 d 53 seed 49757'
)
echo "=== sasha-dontbesad grind batch $(date -u +%FT%TZ) — $N renders ===" | tee -a "$LOG"

# 1) slices: start_i spread over the master, 95s each
for i in $(seq 0 $((N-1))); do
  s=$(( i * (DUR - SLEN) / (N - 1) ))
  sl="$SLICES/slice_$(printf %02d $i).wav"
  if [ ! -s "$sl" ]; then
    ffmpeg -v error -y -ss "$s" -t "$SLEN" -i "$SRC" "$sl" || { echo "SLICE-FAIL $i" | tee -a "$LOG"; continue; }
  fi
done
echo "slices: $(ls "$SLICES"/*.wav 2>/dev/null | wc -l)/$N" | tee -a "$LOG"

# 2) one render worker: slice -> grind -> verify -> (trim) -> Sad_XX
export PY SRC OUT SLICES LOG
worker() {
  local i="$1" margs="$2"
  local nn; nn=$(printf %02d "$i")
  local sl="$SLICES/slice_$nn.wav" final="$OUT/Sad_$nn.mp3"
  [ -s "$sl" ] || { echo "SKIP $nn (no slice)"; return; }
  [ -s "$final" ] && { echo "DONE $nn (already)"; return; }
  local before newest rc
  before=$(ls -t "$OUT"/*.mp3 2>/dev/null | head -1)
  timeout 900 $PY main.py "$sl" "$OUT/" amc $margs >"$OUT/.$nn.render.log" 2>&1
  rc=$?
  [ $rc -ne 0 ] && { echo "RENDER-FAIL $nn rc=$rc" | tee -a "$LOG"; return; }
  newest=$(ls -t "$OUT"/*.mp3 2>/dev/null | head -1)
  if [ -z "$newest" ] || [ "$newest" = "$before" ]; then
    echo "NO-OUTPUT $nn" | tee -a "$LOG"; return
  fi
  mv -f "$newest" "$final"
  # bloom check: a real granular grind is >1MB
  if [ "$(stat -c%s "$final")" -lt 1000000 ]; then
    echo "TINY $nn ($(stat -c%s "$final")B) — dropped" | tee -a "$LOG"; rm -f "$final"; return
  fi
  # verify vs its own slice; trim near-silent if asked, re-verify
  local tag verdict tv_out
  verdict=$(mesh-song-verify "$sl" "$final" 2>&1 | tail -1); rc=$?
  tag=SONG
  if [ $rc -eq 1 ] && printf %s "$verdict" | grep -q 'rework=trim-near-silent'; then
    local trimmed="${final%.mp3}.trim.mp3"
    if mesh-sound-reflex --trim "$final" "$trimmed" >/dev/null 2>&1; then
      tv_out=$(mesh-song-verify "$sl" "$trimmed" 2>&1 | tail -1)
      if [ $? -eq 0 ]; then mv -f "$trimmed" "$final"; verdict="$tv_out (trimmed)"; else rm -f "$trimmed"; tag=DROP; fi
    else tag=DROP; fi
  elif [ $rc -ne 0 ]; then tag=DROP; fi
  printf '%s\n' "amc $margs | verdict: $verdict" > "${final%.mp3}.txt"
  echo "$tag $nn $(du -h "$final" | cut -f1)  amc $margs" | tee -a "$LOG"
}
export -f worker

# 3) run, 4 in parallel (16 cores, but the node is already loaded)
for i in $(seq 0 $((N-1))); do
  margs="${PARAMS[$i]#*$'\t'}"
  printf '%s\t%s\n' "$i" "$margs"
done | xargs -0 -d'\n' -P4 -I{} bash -c 'line="{}"; i="${line%%$'"'"'\t'"'"'*}"; m="${line#*$'"'"'\t'"'"'}"; worker "$i" "$m"'

echo "=== batch complete $(date -u +%FT%TZ): $(ls "$OUT"/Sad_*.mp3 2>/dev/null | wc -l)/$N shipped ===" | tee -a "$LOG"
