#!/usr/bin/env bash
# sasha_vnov_grind.sh — 25 diverse grinds of "Саша - Вновь и вновь_Master.wav" for the author.
# Params: mesh-grind-params.py sasha-vnov-b 25 (all knobs spun, decorrelated salts, seeded).
# Slices: 25 windows spread evenly over the 282s master — the 26th diversity knob.
# Each render is verified (mesh-song-verify), trimmed if dead-gapped, sidecar carries its recipe.
set -uo pipefail
cd "$(dirname "$0")/../.."
PY=.venv/bin/python
SRC="$HOME/.mesh/inbox/Саша - Вновь и вновь_Master.wav"
OUT=output/sasha-vnov
SLICES="$OUT/slices"
mkdir -p "$OUT" "$SLICES"
LOG="$OUT/grind.log"
DUR=282
SLEN=95
N=25

# label TAB amc tokens (from mesh-grind-params.py sasha-vnov-b 25)
PARAMS=(
'lib	m lib lib sim lk 8 l 541 ss 1.62 s 1.0 w 4 c 500,15000 sw 50 d 54 seed 12650'
'lib	m lib lib sim lk 4 l 120 ss 1.04 s 1.04 w 8 c 100,8000 rv 0.15 d 58 seed 75411'
'q	m q pat aksak9 rot 11 l 157 ss 1.45 s 1.2 w 2 c 500,15000 sw 33 rv 0.3 d 41 seed 95853'
'poly	m poly pr 5;4 l 182 ss 1.72 s 1.16 w 2 sw 50 d 46 seed 90495'
'q	m q pat bell6 rot 0 l 383 ss 1.53 s 1.18 w 4 c 1,250 sw 66 rv 0.15 d 47 seed 13919'
'poly	m poly pr 2;4 l 420 ss 1.12 s 1.19 w 2 c 300,12000 rv 0.15 d 59 seed 17465'
'lib	m lib lib con lk 8 l 186 ss 0.62 s 0.75 w 2 c 40,2000 sw 66 rv 0.3 d 55 seed 31619'
'lib	m lib lib sim lk 8 l 170 ss 0.65 s 1.3 w 2 c 80,4000 rv 0.15 d 41 seed 75156'
'lib	m lib lib con lk 6 l 273 ss 0.9 s 0.94 w 4 c 200,6000 sw 50 rv 0.15 d 48 seed 77551'
'lib	m lib lib sim lk 4 l 427 ss 0.93 s 1.27 w 2 c 500,15000 rv 0.3 d 59 seed 47508'
'q	m q pat clave32 rot 4 l 240 ss 0.79 s 1.33 w 4 c 100,8000 d 49 seed 24204'
'q	m q pat rumba32 rot 6 l 205 ss 1.49 s 1.13 w 8 c 80,4000 rv 0.15 d 57 seed 42777'
'q	m q pat clave32 rot 6 l 260 ss 1.61 s 0.9 w 8 c 500,15000 d 56 seed 45483'
'poly	m poly pr 3;4 l 545 ss 1.13 s 0.84 w 2 c 80,4000 sw 66 rv 0.3 d 54 seed 40479'
'lib	m lib lib sim lk 10 l 551 ss 1.41 s 0.98 w 8 c 500,15000 rv 0.3 d 42 seed 78497'
'lib	m lib lib con lk 4 l 476 ss 1.59 s 0.82 w 2 c 300,12000 sw 66 rv 0.3 d 59 seed 49817'
'q	m q pat gnawa rot 3 l 179 ss 1.27 s 1.04 w 2 c 1,250 sw 66 d 42 seed 2314'
'lib	m lib lib sim lk 10 l 107 ss 0.93 s 1.26 w 4 rv 0.3 d 51 seed 22393'
'lib	m lib lib con lk 6 l 523 ss 0.93 s 1.22 w 4 c 200,6000 sw 50 rv 0.15 d 42 seed 86062'
'q	m q pat clave32 rot 11 l 272 ss 1.29 s 0.76 w 2 c 500,15000 d 44 seed 21740'
'q	m q pat aksak9 rot 4 l 377 ss 0.85 s 1.0 w 8 c 300,12000 d 41 seed 29977'
'q	m q pat teental rot 1 l 508 ss 0.76 s 0.88 w 4 sw 66 d 56 seed 39766'
'lib	m lib lib sim lk 4 l 270 ss 1.52 s 0.8 w 2 c 40,2000 sw 50 d 47 seed 3271'
'lib	m lib lib sim lk 8 l 244 ss 1.18 s 1.15 w 8 sw 50 d 56 seed 23262'
'q	m q pat rumba32 rot 0 l 131 ss 1.5 s 0.84 w 8 c 200,6000 sw 33 d 48 seed 98562'
)

echo "=== sasha-vnov grind batch $(date -u +%FT%TZ) — $N renders ===" | tee -a "$LOG"

# 1) slices: start_i spread over the master, 95s each
for i in $(seq 0 $((N-1))); do
  s=$(( i * (DUR - SLEN) / (N - 1) ))
  sl="$SLICES/slice_$(printf %02d $i).wav"
  if [ ! -s "$sl" ]; then
    ffmpeg -v error -y -ss "$s" -t "$SLEN" -i "$SRC" "$sl" || { echo "SLICE-FAIL $i" | tee -a "$LOG"; continue; }
  fi
done
echo "slices: $(ls "$SLICES"/*.wav 2>/dev/null | wc -l)/$N" | tee -a "$LOG"

# 2) one render worker: slice -> grind -> verify -> (trim) -> Slusha_XX
export PY SRC OUT SLICES LOG
worker() {
  local i="$1" margs="$2"
  local nn; nn=$(printf %02d "$i")
  local sl="$SLICES/slice_$nn.wav" final="$OUT/Slusha_$nn.mp3"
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

echo "=== batch complete $(date -u +%FT%TZ): $(ls "$OUT"/Slusha_*.mp3 2>/dev/null | wc -l)/$N shipped ===" | tee -a "$LOG"
